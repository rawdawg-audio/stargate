//! The analysis worker: a non-real-time thread that exists only while an
//! editor (or presentation) view of the instance is open.
//!
//! It drains the capture ring, runs the [`Analyzer`] and publishes the
//! latest complete [`FeatureFrame`] to a [`FeatureMailbox`] at most 60 times
//! per second of audio. It never blocks the audio thread (the ring is
//! lock-free) and is never blocked by the editor (the mailbox is a seqlock).
//! When it falls behind by more than [`LAG_BUDGET_S`] it discards the
//! backlog down to the most recent complete window and records a gap.
//!
//! Lifecycle: [`AnalysisWorker::start`] and [`AnalysisWorker::stop`] are
//! called by the editor session on a non-real-time thread; `stop` (and
//! `Drop`) signal the thread and join it, so no thread outlives the session.

use crate::analysis::{Analyzer, FeatureFrame, FRAME_WORDS};
use crate::capture::{CaptureRing, CHUNK_FRAMES};
use crate::instance::InstanceShared;
use crate::rt::Mailbox;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// The worker discards backlog beyond this much audio.
pub const LAG_BUDGET_S: f64 = 0.25;
/// Poll period of the worker.
pub const POLL: Duration = Duration::from_millis(5);
/// Empty polls after which input counts as stopped.
const STOPPED_POLLS: u32 = 4;

/// Latest feature snapshot, written by the worker, read by the editor.
#[derive(Debug, Default)]
pub struct FeatureMailbox(Mailbox<FRAME_WORDS>);

impl FeatureMailbox {
    pub fn publish(&self, f: &FeatureFrame) {
        self.0.write(&f.to_words());
    }

    /// The latest complete frame and its publication counter.
    pub fn latest(&self) -> Option<(FeatureFrame, u64)> {
        self.0.read().map(|(w, seq)| (FeatureFrame::from_words(&w), seq))
    }
}

/// Handle to a running worker thread.
#[derive(Debug)]
pub struct AnalysisWorker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl AnalysisWorker {
    /// Starts the worker and switches the capture on. Stale chunks from an
    /// earlier session are discarded first.
    pub fn start(inst: Arc<InstanceShared>) -> std::io::Result<AnalysisWorker> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        inst.ring.discard_pending();
        let thread_inst = inst.clone();
        let handle = std::thread::Builder::new().name("stargate-analysis".into()).spawn(move || run(&thread_inst, &flag))?;
        inst.ring.set_active(true);
        Ok(AnalysisWorker { stop, handle: Some(handle) })
    }

    /// Switches the capture off, stops the thread and joins it.
    pub fn stop(mut self, ring: &CaptureRing) {
        ring.set_active(false);
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }

    pub fn is_running(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }
}

impl Drop for AnalysisWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(inst: &InstanceShared, stop: &AtomicBool) {
    let ring: &CaptureRing = &inst.ring;
    let mailbox = &inst.mailbox;
    let telemetry = &inst.telemetry;
    let mut sr = ring.sample_rate();
    let mut analyzer = Analyzer::new(sr);
    let mut l = [0f32; CHUNK_FRAMES];
    let mut r = [0f32; CHUNK_FRAMES];
    let mut last_published: Option<u64> = None;
    let mut latest: Option<FeatureFrame> = None;
    let mut unpublished = false;
    let mut empty_polls = 0u32;
    let mut gaps_seen = 0;
    while !stop.load(Ordering::Acquire) {
        let rate = ring.sample_rate();
        if rate != sr {
            sr = rate;
            analyzer = Analyzer::new(sr);
            last_published = None;
        }
        // Too far behind: keep only the most recent window's worth.
        let window_chunks = (analyzer.config().window / CHUNK_FRAMES + 1) as u64;
        let budget_chunks = ((LAG_BUDGET_S * sr as f64) as u64 / CHUNK_FRAMES as u64).max(window_chunks + 1);
        let pending = ring.pending_chunks();
        if pending > budget_chunks {
            let mut skip = pending - window_chunks;
            while skip > 0 && ring.pop(&mut l, &mut r).is_some() {
                skip -= 1;
            }
            telemetry.analysis_skipped_chunks.fetch_add(pending - window_chunks - skip, Ordering::Relaxed);
            analyzer.discontinuity();
        }
        let mut newest_end = 0u64;
        while let Some(info) = ring.pop(&mut l, &mut r) {
            newest_end = info.start + info.frames as u64;
            analyzer.push(&l[..info.frames], &r[..info.frames], info.start, info.generation, |f| {
                latest = Some(*f);
                unpublished = true;
                telemetry.analysis_frames.fetch_add(1, Ordering::Relaxed);
            });
            if stop.load(Ordering::Acquire) {
                break;
            }
        }
        empty_polls = if newest_end == 0 { empty_polls.saturating_add(1) } else { 0 };
        if analyzer.gaps() != gaps_seen {
            telemetry.analysis_gaps.fetch_add((analyzer.gaps().wrapping_sub(gaps_seen)) as u64, Ordering::Relaxed);
            gaps_seen = analyzer.gaps();
        }
        if let (Some(f), true) = (latest, unpublished) {
            // At most 60 snapshots per second of audio; the newest frame is
            // also published once input has stopped arriving (no new audio
            // for STOPPED_POLLS polls, ~20 ms), not on every empty poll.
            let stopped = newest_end == 0 && empty_polls >= STOPPED_POLLS;
            let due =
                stopped || last_published.is_none_or(|p| f.sample_index.saturating_sub(p) as f64 >= sr as f64 / 60.0 || f.sample_index < p);
            if due {
                unpublished = false;
                mailbox.publish(&f);
                last_published = Some(f.sample_index);
            }
            if newest_end > 0 {
                telemetry.analysis_lag_frames.store(newest_end.saturating_sub(f.sample_index), Ordering::Relaxed);
            }
        }
        std::thread::park_timeout(POLL);
    }
}
