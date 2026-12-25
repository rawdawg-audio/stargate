//! Lock-free transport between threads.
//!
//! * [`SharedParams`]: the current plain parameter values, readable and
//!   writable from any thread with atomics. The audio thread writes host
//!   automation here; the editor and the simulation read it every frame.
//! * [`EditQueue`]: bounded single-producer single-consumer queue of editor
//!   gestures (begin / value / end) on their way to the host's event
//!   queues. Values never reach audio (nothing Stargate does changes audio);
//!   the queue exists so hosts record automation and gestures.
//! * [`Mailbox`]: a sequence-locked "latest complete snapshot" cell of
//!   `u64` words, used for feature snapshots (worker → editor). The writer
//!   never waits; the reader retries a bounded number of times and never
//!   sees a torn snapshot.

use crate::params::{ParamId, ParamValues, PARAM_COUNT};
use std::sync::atomic::{fence, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Current plain parameter values.
#[derive(Debug)]
pub struct SharedParams {
    values: [AtomicU64; PARAM_COUNT],
    /// Bumped by every write, so readers can tell something changed.
    revision: AtomicU64,
}

impl Default for SharedParams {
    fn default() -> Self {
        Self::new(&ParamValues::default())
    }
}

impl SharedParams {
    pub fn new(values: &ParamValues) -> Self {
        SharedParams { values: std::array::from_fn(|i| AtomicU64::new(values.0[i].to_bits())), revision: AtomicU64::new(0) }
    }

    #[inline]
    pub fn get(&self, id: ParamId) -> f64 {
        f64::from_bits(self.values[id.index()].load(Ordering::Relaxed))
    }

    /// Stores a plain value; the caller has sanitized it. Real-time safe.
    #[inline]
    pub fn set(&self, id: ParamId, plain: f64) {
        self.values[id.index()].store(plain.to_bits(), Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// Replaces every value (state restore, preset load).
    pub fn set_all(&self, values: &ParamValues) {
        for (slot, v) in self.values.iter().zip(values.0.iter()) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn snapshot(&self) -> ParamValues {
        ParamValues(std::array::from_fn(|i| f64::from_bits(self.values[i].load(Ordering::Relaxed))))
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
}

/// Kind of an editor gesture event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EditKind {
    Value = 0,
    Begin = 1,
    End = 2,
}

/// One editor gesture on its way to the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditEvent {
    pub kind: EditKind,
    pub id: ParamId,
    /// Plain value (for [`EditKind::Value`]).
    pub value: f64,
    /// State-restore generation the edit was made in (see [`edit_epoch`]).
    pub epoch: u8,
}

/// Number of distinct restore generations.
pub const EDIT_EPOCHS: u32 = 64;

/// The generation tag of restore number `restores`.
#[inline]
pub fn edit_epoch(restores: u32) -> u8 {
    (restores % EDIT_EPOCHS) as u8
}

impl EditEvent {
    fn meta(&self) -> u64 {
        1 << 32 | (self.epoch as u64 % EDIT_EPOCHS as u64) << 16 | (self.kind as u64) << 8 | self.id.index() as u64
    }

    fn from_parts(meta: u64, value_bits: u64) -> Option<EditEvent> {
        if meta >> 32 != 1 {
            return None;
        }
        let kind = match (meta >> 8) & 0xff {
            0 => EditKind::Value,
            1 => EditKind::Begin,
            2 => EditKind::End,
            _ => return None,
        };
        let id = *ParamId::ALL.get((meta & 0xff) as usize)?;
        Some(EditEvent { kind, id, value: f64::from_bits(value_bits), epoch: ((meta >> 16) & 0xff) as u8 })
    }
}

/// Bounded SPSC queue of [`EditEvent`]s. `push` fails when full (the
/// producer keeps the event in its non-real-time backlog); the consumer side
/// is wait-free.
#[derive(Debug)]
pub struct EditQueue {
    meta: Box<[AtomicU64]>,
    value: Box<[AtomicU64]>,
    mask: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
}

impl EditQueue {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(2).next_power_of_two();
        EditQueue {
            meta: (0..cap).map(|_| AtomicU64::new(0)).collect(),
            value: (0..cap).map(|_| AtomicU64::new(0)).collect(),
            mask: cap - 1,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    pub fn push(&self, event: EditEvent) -> bool {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) > self.mask {
            return false;
        }
        self.value[tail & self.mask].store(event.value.to_bits(), Ordering::Relaxed);
        self.meta[tail & self.mask].store(event.meta(), Ordering::Relaxed);
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    pub fn pop(&self) -> Option<EditEvent> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        let e = EditEvent::from_parts(
            self.meta[head & self.mask].load(Ordering::Relaxed),
            self.value[head & self.mask].load(Ordering::Relaxed),
        );
        self.head.store(head.wrapping_add(1), Ordering::Release);
        e
    }

    pub fn is_empty(&self) -> bool {
        self.head.load(Ordering::Acquire) == self.tail.load(Ordering::Acquire)
    }
}

/// Sequence-locked latest-snapshot cell of `W` words.
#[derive(Debug)]
pub struct Mailbox<const W: usize> {
    seq: AtomicU64,
    words: [AtomicU64; W],
}

impl<const W: usize> Default for Mailbox<W> {
    fn default() -> Self {
        Mailbox { seq: AtomicU64::new(0), words: std::array::from_fn(|_| AtomicU64::new(0)) }
    }
}

impl<const W: usize> Mailbox<W> {
    /// Single writer only. Never waits.
    pub fn write(&self, words: &[u64; W]) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (slot, w) in self.words.iter().zip(words) {
            slot.store(*w, Ordering::Relaxed);
        }
        self.seq.store(s.wrapping_add(2), Ordering::Release);
    }

    /// Returns the latest complete snapshot and its sequence number, or
    /// `None` if nothing was written yet or a writer kept interfering for a
    /// bounded number of attempts.
    pub fn read(&self) -> Option<([u64; W], u64)> {
        for _ in 0..64 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == 0 {
                return None;
            }
            if s1 & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let out: [u64; W] = std::array::from_fn(|i| self.words[i].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                return Some((out, s1 / 2));
            }
        }
        None
    }
}

/// Counters every thread can update and the editor displays (real values
/// only; never simulated).
#[derive(Debug, Default)]
pub struct Telemetry {
    /// Audio blocks processed.
    pub blocks: AtomicU64,
    /// Frames processed.
    pub frames: AtomicU64,
    /// Analysis frames computed by the worker.
    pub analysis_frames: AtomicU64,
    /// Discontinuities the worker detected (drops, pauses, resets).
    pub analysis_gaps: AtomicU64,
    /// Chunks the worker skipped to catch up.
    pub analysis_skipped_chunks: AtomicU64,
    /// Worker lag behind the newest captured sample, in frames.
    pub analysis_lag_frames: AtomicU64,
    /// Rendered frames and the last GPU frame time in microseconds.
    pub render_frames: AtomicU64,
    pub render_us: AtomicU32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_queue_round_trip_and_full() {
        let q = EditQueue::new(4);
        for i in 0..4 {
            assert!(q.push(EditEvent { kind: EditKind::Value, id: ParamId::Hue, value: i as f64, epoch: 3 }));
        }
        assert!(!q.push(EditEvent { kind: EditKind::Begin, id: ParamId::Hue, value: 0.0, epoch: 0 }));
        for i in 0..4 {
            let e = q.pop().unwrap();
            assert_eq!((e.kind, e.id, e.value, e.epoch), (EditKind::Value, ParamId::Hue, i as f64, 3));
        }
        assert!(q.pop().is_none());
    }

    #[test]
    fn mailbox_never_tears_under_concurrent_writes() {
        let m = std::sync::Arc::new(Mailbox::<8>::default());
        assert!(m.read().is_none());
        // The writer goes on until the reader has seen enough: on a busy machine a fixed number
        // of writes can be over before the reader gets a turn.
        let enough = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (w, stop) = (m.clone(), enough.clone());
        let writer = std::thread::spawn(move || {
            let mut k = 0u64;
            while k < 200_000 || !stop.load(Ordering::Relaxed) {
                k += 1;
                w.write(&[k; 8]);
            }
            k
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let (mut distinct, mut last, mut torn) = (0, 0, None);
        while !writer.is_finished() {
            match m.read() {
                Some((words, seq)) => {
                    if words.iter().any(|x| *x != seq) {
                        torn = torn.or(Some((words, seq)));
                    }
                    distinct += u32::from(seq != last);
                    last = seq;
                }
                None => std::thread::yield_now(),
            }
            if distinct >= 20 || torn.is_some() || std::time::Instant::now() > deadline {
                enough.store(true, Ordering::Relaxed);
            }
        }
        let written = writer.join().unwrap();
        assert_eq!(torn, None, "torn snapshot (words, sequence number)");
        assert!(distinct >= 20, "only {distinct} snapshots read during {written} writes");
        assert_eq!(m.read(), Some(([written; 8], written)), "the last write is the one that stays");
    }
}
