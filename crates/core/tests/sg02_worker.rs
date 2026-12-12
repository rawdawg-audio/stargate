//! SG-02: the capture ring and the analysis worker under saturation,
//! stalls, restarts and concurrent use, through the production types.

use sg_core::audio::AudioTap;
use sg_core::capture::{CaptureRing, RING_FRAMES};
use sg_core::instance::InstanceShared;
use sg_core::worker::AnalysisWorker;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn sine_block(start: u64, n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.5 * (std::f64::consts::TAU * 440.0 * (start + i as u64) as f64 / 48_000.0).sin()) as f32).collect()
}

/// The worker tests count threads and pace audio in real time: they run
/// one at a time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|p| p.into_inner())
}

/// Live analysis worker threads of this process (Linux: thread names in
/// /proc, truncated to 15 bytes). Counting only them keeps the check
/// independent of the test harness's own threads coming and going.
fn worker_threads() -> Option<usize> {
    let tasks = std::fs::read_dir("/proc/self/task").ok()?;
    Some(
        tasks
            .filter_map(|t| std::fs::read_to_string(t.ok()?.path().join("comm")).ok())
            .filter(|name| name.trim_end().starts_with("stargate-analys"))
            .count(),
    )
}

#[test]
fn a_saturated_ring_drops_new_frames_counts_them_and_stays_bounded_in_time() {
    let _serial = serial();
    let ring = CaptureRing::new();
    ring.set_active(true);
    let mut tap = AudioTap::new(&ring, 1);
    let block = vec![0.25f32; 4096];
    let mut worst = Duration::ZERO;
    for _ in 0..200 {
        let t = Instant::now();
        tap.after_block(&ring, &block, &block, false);
        worst = worst.max(t.elapsed());
    }
    assert_eq!(ring.captured_frames(), RING_FRAMES as u64);
    assert_eq!(ring.dropped_frames(), 200 * 4096 - RING_FRAMES as u64);
    // A full ring costs one atomic load per block: far below any deadline.
    assert!(worst < Duration::from_millis(2), "a capture push took {worst:?}");
}

#[test]
fn the_worker_analyses_live_audio_and_recovers_from_a_stall_with_a_gap() {
    let _serial = serial();
    let inst = InstanceShared::new();
    inst.ring.set_sample_rate(48_000);
    let worker = AnalysisWorker::start(inst.clone()).expect("worker");
    assert!(inst.ring.is_active());
    let mut tap = AudioTap::new(&inst.ring, 7);
    let mut pos = 0u64;
    // Real-time-ish feed: 64-frame blocks.
    let feed = |tap: &mut AudioTap, pos: &mut u64, frames: usize| {
        let mut done = 0;
        while done < frames {
            let b = sine_block(*pos, 64);
            tap.after_block(&inst.ring, &b, &b, false);
            *pos += 64;
            done += 64;
            if done % 4096 == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    };
    feed(&mut tap, &mut pos, 48_000);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut latest = None;
    while Instant::now() < deadline {
        if let Some((f, _)) = inst.mailbox.latest() {
            if f.sample_index + 4096 >= pos {
                latest = Some(f);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let f = latest.expect("features of the newest audio were published");
    assert!(f.valid && (f.rms_db + 9.03).abs() < 0.3, "features are real: {} dBFS", f.rms_db);
    assert!((f.pitch_hz - 440.0).abs() < 3.0);
    // Saturate: far more audio than the ring holds, faster than real time.
    let dropped_before = inst.ring.dropped_frames();
    for _ in 0..2000 {
        let b = sine_block(pos, 1024);
        tap.after_block(&inst.ring, &b, &b, false);
        pos += 1024;
    }
    std::thread::sleep(Duration::from_millis(300));
    let dropped = inst.ring.dropped_frames() - dropped_before;
    let skipped = inst.telemetry.analysis_skipped_chunks.load(Ordering::Relaxed);
    assert!(dropped > 0 || skipped > 0, "overload was neither dropped nor skipped (dropped {dropped}, skipped {skipped})");
    assert!(inst.telemetry.analysis_gaps.load(Ordering::Relaxed) > 0, "the discontinuity was recorded as a gap");
    // After the overload the worker catches up with fresh audio.
    feed(&mut tap, &mut pos, 24_000);
    std::thread::sleep(Duration::from_millis(300));
    let (g, _) = inst.mailbox.latest().unwrap();
    assert!(g.sample_index + 30_000 >= pos, "the worker fell behind permanently ({} vs {pos})", g.sample_index);
    assert_eq!(g.onsets, f.onsets, "neither the gap nor the overload produced a fake onset");
    worker.stop(&inst.ring);
    assert!(!inst.ring.is_active());
}

#[test]
fn starting_and_stopping_the_worker_leaves_no_thread_behind() {
    let _serial = serial();
    let inst = InstanceShared::new();
    assert_eq!(worker_threads().unwrap_or(0), 0);
    for _ in 0..20 {
        let w = AnalysisWorker::start(inst.clone()).unwrap();
        assert!(w.is_running());
        // The counter sees the running worker (so a zero below means
        // something). The thread names itself as it starts: allow it a moment.
        if worker_threads().is_some() {
            let t = Instant::now();
            while worker_threads() != Some(1) && t.elapsed() < Duration::from_secs(2) {
                std::thread::yield_now();
            }
            assert_eq!(worker_threads(), Some(1));
        }
        w.stop(&inst.ring);
        if let Some(n) = worker_threads() {
            assert_eq!(n, 0, "a stopped worker's thread is still alive");
        }
    }
    // Dropping a running worker joins it too.
    drop(AnalysisWorker::start(inst.clone()).unwrap());
    if let Some(n) = worker_threads() {
        assert_eq!(n, 0, "worker threads were left behind");
    }
}

#[test]
fn snapshots_are_published_at_most_60_times_per_second_of_audio() {
    let _serial = serial();
    let inst = InstanceShared::new();
    inst.ring.set_sample_rate(48_000);
    let w = AnalysisWorker::start(inst.clone()).unwrap();
    let mut tap = AudioTap::new(&inst.ring, 1);
    let mut pos = 0;
    let mut seqs = std::collections::BTreeSet::new();
    for _ in 0..(48_000 * 2 / 512) {
        let b = sine_block(pos, 512);
        tap.after_block(&inst.ring, &b, &b, false);
        pos += 512;
        // Real-time pacing: 512 frames at 48 kHz.
        std::thread::sleep(Duration::from_micros(10_667));
        if let Some((_, s)) = inst.mailbox.latest() {
            seqs.insert(s);
        }
    }
    std::thread::sleep(Duration::from_millis(100));
    let (_, last) = inst.mailbox.latest().unwrap();
    assert!(last <= 2 * 60 + 2, "{last} publications for 2 s of audio");
    assert!(last >= 30, "too few publications ({last})");
    w.stop(&inst.ring);
}
