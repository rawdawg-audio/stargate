//! The bounded, timestamped stereo capture ring between the audio thread
//! (single producer) and the analysis worker (single consumer).
//!
//! Design (TDD §2.2, ADR 0002):
//!
//! * Memory is allocated once, in [`CaptureRing::new`], on a non-real-time
//!   thread: [`RING_CHUNKS`] slots of up to [`CHUNK_FRAMES`] stereo frames
//!   (16384 frames in total).
//! * Every chunk carries the absolute sample index of its first frame and
//!   the producer's generation. The consumer detects a discontinuity (a drop,
//!   a capture pause, a reset, a reactivation) from those two numbers; no
//!   silence is ever inserted into a gap.
//! * A full ring drops the **new** samples and counts them; it never
//!   overwrites data the consumer may be reading. The producer never waits.
//! * Samples are stored as `f32` bit patterns in atomics, so the ring needs
//!   no `unsafe` and a stalled or killed thread can never leave the other
//!   side with a torn chunk header: a slot is published by one release store
//!   of `head` after it is complete.
//! * Capture is off by default ([`CaptureRing::set_active`]); while it is
//!   off the producer does nothing but count frames.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Frames per chunk.
pub const CHUNK_FRAMES: usize = 64;
/// Total capacity in frames (TDD: e.g. 16384 stereo frames).
pub const RING_FRAMES: usize = 16384;
/// Number of chunk slots.
pub const RING_CHUNKS: usize = RING_FRAMES / CHUNK_FRAMES;

struct Slot {
    /// Absolute index (since activation) of the first frame.
    start: AtomicU64,
    /// `generation << 32 | frames`.
    meta: AtomicU64,
    /// Interleaved L, R bit patterns.
    samples: Box<[AtomicU32]>,
}

/// Header of a consumed chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkInfo {
    pub start: u64,
    pub frames: usize,
    pub generation: u32,
}

/// The shared ring. One instance per plugin instance.
pub struct CaptureRing {
    slots: Box<[Slot]>,
    /// Chunks published by the producer.
    head: AtomicU64,
    /// Chunks consumed.
    tail: AtomicU64,
    active: AtomicBool,
    sample_rate: AtomicU32,
    dropped_frames: AtomicU64,
    captured_frames: AtomicU64,
}

impl std::fmt::Debug for CaptureRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureRing")
            .field("head", &self.head.load(Ordering::Relaxed))
            .field("tail", &self.tail.load(Ordering::Relaxed))
            .field("active", &self.active.load(Ordering::Relaxed))
            .finish()
    }
}

impl Default for CaptureRing {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureRing {
    /// Allocates the whole ring. Call on a non-real-time thread.
    pub fn new() -> Self {
        CaptureRing {
            slots: (0..RING_CHUNKS)
                .map(|_| Slot {
                    start: AtomicU64::new(0),
                    meta: AtomicU64::new(0),
                    samples: (0..2 * CHUNK_FRAMES).map(|_| AtomicU32::new(0)).collect(),
                })
                .collect(),
            head: AtomicU64::new(0),
            tail: AtomicU64::new(0),
            active: AtomicBool::new(false),
            sample_rate: AtomicU32::new(48_000),
            dropped_frames: AtomicU64::new(0),
            captured_frames: AtomicU64::new(0),
        }
    }

    /// Turns the capture on or off (the editor's lifecycle owner does this).
    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::Release);
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    /// The host sample rate, set on activation (non-real-time).
    pub fn set_sample_rate(&self, sr: u32) {
        self.sample_rate.store(sr, Ordering::Release);
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Acquire)
    }

    /// Frames the producer had to drop because the ring was full.
    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames.load(Ordering::Relaxed)
    }

    /// Frames written into the ring.
    pub fn captured_frames(&self) -> u64 {
        self.captured_frames.load(Ordering::Relaxed)
    }

    /// Chunks waiting for the consumer.
    pub fn pending_chunks(&self) -> u64 {
        self.head.load(Ordering::Acquire).saturating_sub(self.tail.load(Ordering::Acquire))
    }

    /// Consumer: takes the oldest chunk, writing its frames into `left` and
    /// `right` (each at least [`CHUNK_FRAMES`] long). Wait-free.
    pub fn pop(&self, left: &mut [f32], right: &mut [f32]) -> Option<ChunkInfo> {
        let tail = self.tail.load(Ordering::Relaxed);
        if tail >= self.head.load(Ordering::Acquire) {
            return None;
        }
        let slot = &self.slots[(tail % RING_CHUNKS as u64) as usize];
        let meta = slot.meta.load(Ordering::Relaxed);
        let frames = ((meta & 0xffff_ffff) as usize).min(CHUNK_FRAMES);
        let info = ChunkInfo { start: slot.start.load(Ordering::Relaxed), frames, generation: (meta >> 32) as u32 };
        for i in 0..frames.min(left.len()).min(right.len()) {
            left[i] = f32::from_bits(slot.samples[2 * i].load(Ordering::Relaxed));
            right[i] = f32::from_bits(slot.samples[2 * i + 1].load(Ordering::Relaxed));
        }
        // Releases the slot to the producer only after it has been read.
        self.tail.store(tail + 1, Ordering::Release);
        Some(info)
    }

    /// Consumer: discards everything published so far (stale backlog when a
    /// new editor session starts, or catching up after lag). Returns the
    /// number of chunks discarded.
    pub fn discard_pending(&self) -> u64 {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Relaxed);
        if head > tail {
            self.tail.store(head, Ordering::Release);
        }
        head.saturating_sub(tail)
    }
}

/// Audio-thread side of the capture: the chunk being filled lives here, not
/// in the shared ring, until it is published.
#[derive(Debug)]
pub struct CaptureProducer {
    /// Producer's copy of `head` (it is the only writer).
    head: u64,
    /// Frames in the open chunk (0 = none open).
    open_frames: usize,
    open_start: u64,
    open_generation: u32,
}

impl Default for CaptureProducer {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureProducer {
    pub fn new() -> Self {
        CaptureProducer { head: 0, open_frames: 0, open_start: 0, open_generation: 0 }
    }

    /// Re-synchronizes with a ring (when a producer is created for a ring
    /// that was used before, e.g. after reactivation).
    pub fn attach(&mut self, ring: &CaptureRing) {
        self.head = ring.head.load(Ordering::Relaxed);
        self.open_frames = 0;
    }

    fn publish(&mut self, ring: &CaptureRing) {
        if self.open_frames == 0 {
            return;
        }
        let slot = &ring.slots[(self.head % RING_CHUNKS as u64) as usize];
        slot.meta.store((self.open_generation as u64) << 32 | self.open_frames as u64, Ordering::Relaxed);
        self.head += 1;
        ring.head.store(self.head, Ordering::Release);
        self.open_frames = 0;
    }

    /// Publishes a partially filled chunk now (end of a capture period).
    pub fn flush(&mut self, ring: &CaptureRing) {
        self.publish(ring);
    }

    /// Discards the open chunk without publishing it (capture switched off:
    /// the consumer will see the gap).
    pub fn abandon(&mut self) {
        self.open_frames = 0;
    }

    /// Real-time safe: copies the analysis copy of one block into the ring.
    /// `start` is the absolute index of `left[0]`. Never blocks, never
    /// allocates; a full ring drops the remaining frames and counts them.
    pub fn push(&mut self, ring: &CaptureRing, left: &[f32], right: &[f32], start: u64, generation: u32) {
        let n = left.len().min(right.len());
        let mut i = 0;
        while i < n {
            let abs = start + i as u64;
            if self.open_frames > 0 && (self.open_start + self.open_frames as u64 != abs || self.open_generation != generation) {
                // Discontinuity: close the chunk where the contiguous run ends.
                self.publish(ring);
            }
            if self.open_frames == 0 {
                let tail = ring.tail.load(Ordering::Acquire);
                if self.head - tail >= RING_CHUNKS as u64 {
                    // Full: drop the new samples, never overwrite.
                    ring.dropped_frames.fetch_add((n - i) as u64, Ordering::Relaxed);
                    return;
                }
                self.open_start = abs;
                self.open_generation = generation;
                ring.slots[(self.head % RING_CHUNKS as u64) as usize].start.store(abs, Ordering::Relaxed);
            }
            let slot = &ring.slots[(self.head % RING_CHUNKS as u64) as usize];
            let take = (CHUNK_FRAMES - self.open_frames).min(n - i);
            for k in 0..take {
                let j = self.open_frames + k;
                slot.samples[2 * j].store(left[i + k].to_bits(), Ordering::Relaxed);
                slot.samples[2 * j + 1].store(right[i + k].to_bits(), Ordering::Relaxed);
            }
            self.open_frames += take;
            i += take;
            ring.captured_frames.fetch_add(take as u64, Ordering::Relaxed);
            if self.open_frames == CHUNK_FRAMES {
                self.publish(ring);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(ring: &CaptureRing) -> Vec<(ChunkInfo, Vec<f32>, Vec<f32>)> {
        let mut out = Vec::new();
        let (mut l, mut r) = ([0f32; CHUNK_FRAMES], [0f32; CHUNK_FRAMES]);
        while let Some(info) = ring.pop(&mut l, &mut r) {
            out.push((info, l[..info.frames].to_vec(), r[..info.frames].to_vec()));
        }
        out
    }

    #[test]
    fn contiguous_blocks_of_any_size_arrive_in_order_and_bit_exact() {
        let ring = CaptureRing::new();
        let mut p = CaptureProducer::new();
        let mut abs = 0u64;
        let mut expect_l = Vec::new();
        for (k, size) in [1usize, 17, 64, 128, 3, 200].iter().enumerate() {
            let l: Vec<f32> = (0..*size).map(|i| f32::from_bits(0x7fc0_0001 + (k * 1000 + i) as u32)).collect();
            let r: Vec<f32> = l.iter().map(|x| -x).collect();
            p.push(&ring, &l, &r, abs, 1);
            expect_l.extend(l.iter().map(|x| x.to_bits()));
            abs += *size as u64;
        }
        p.flush(&ring);
        let chunks = drain(&ring);
        let mut next = 0;
        let mut got = Vec::new();
        for (info, l, _) in &chunks {
            assert_eq!(info.start, next);
            assert_eq!(info.generation, 1);
            next += info.frames as u64;
            got.extend(l.iter().map(|x| x.to_bits()));
        }
        assert_eq!(got, expect_l);
    }

    #[test]
    fn full_ring_drops_new_samples_and_counts_them() {
        let ring = CaptureRing::new();
        let mut p = CaptureProducer::new();
        let block = vec![0.25f32; 1024];
        let mut abs = 0;
        for _ in 0..20 {
            p.push(&ring, &block, &block, abs, 0);
            abs += 1024;
        }
        assert_eq!(ring.pending_chunks(), RING_CHUNKS as u64);
        assert_eq!(ring.dropped_frames(), 20 * 1024 - RING_FRAMES as u64);
        // The oldest data is intact: the first chunk starts at 0.
        let mut l = [0f32; CHUNK_FRAMES];
        let mut r = [0f32; CHUNK_FRAMES];
        assert_eq!(ring.pop(&mut l, &mut r).unwrap().start, 0);
    }

    #[test]
    fn discontinuity_closes_the_open_chunk() {
        let ring = CaptureRing::new();
        let mut p = CaptureProducer::new();
        p.push(&ring, &[1.0; 10], &[1.0; 10], 0, 0);
        p.push(&ring, &[2.0; 10], &[2.0; 10], 50, 0);
        p.push(&ring, &[3.0; 10], &[3.0; 10], 60, 1);
        p.flush(&ring);
        let c = drain(&ring);
        assert_eq!(
            c.iter().map(|(i, _, _)| (i.start, i.frames, i.generation)).collect::<Vec<_>>(),
            vec![(0, 10, 0), (50, 10, 0), (60, 10, 1)]
        );
    }
}
