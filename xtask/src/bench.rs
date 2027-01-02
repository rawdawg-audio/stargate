//! `cargo xtask bench` and `cargo xtask soak`: measured costs (audio path,
//! analysis, GPU frame time per engine) and a long scene-switch/resize run
//! watching resident memory. Numbers are measurements on the machine they
//! run on, written with the adapter and build so they are not mistaken for
//! targets.

use serde_json::json;
use sg_core::analysis::Analyzer;
use sg_core::audio::{copy_exact, AudioTap};
use sg_core::capture::CaptureRing;
use sg_core::params::{ParamId, ParamValues};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput};
use sg_core::state::{Prefs, Quality};
use sg_geometry::engines::QualityLimits;
use sg_render::{GpuContext, Renderer};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn noise(n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            ((s >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.5
        })
        .collect()
}

fn percentile(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// GPU frame time: renders `frames` frames and waits for each to finish.
fn gpu_frame_ms(
    r: &mut Renderer,
    gpu: &GpuContext,
    scene: SceneId,
    tier: Quality,
    w: u32,
    h: u32,
    frames: usize,
) -> Result<(f64, f64), String> {
    let limits = QualityLimits::for_tier(tier);
    let mut p = ParamValues::default();
    p.select_scene(scene);
    let mut sim = Simulation::with_params(&p);
    let routes = sg_core::presets::default_routes();
    let prefs = Prefs::default();
    let mut times = Vec::new();
    for i in 0..frames + 5 {
        let vs = sim.step(&StepInput { params: &p, routes: &routes, prefs: &prefs, features: None, dt: 1.0 / 60.0, view: [0.0, 0.0] });
        let t = Instant::now();
        r.render(&vs, &limits, w, h).map_err(|e| e.to_string())?;
        let _ = gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(Duration::from_secs(10)) });
        if i >= 5 {
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    let median = percentile(&mut times.clone(), 0.5);
    Ok((median, percentile(&mut times, 0.95)))
}

pub fn bench(args: &crate::Args) -> Result<(), String> {
    let out = PathBuf::from(args.get("out").unwrap_or("artifacts/bench".into()));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let (w, h): (u32, u32) = (args.num("width", 1280)?, args.num("height", 720)?);
    let frames: usize = args.num("frames", 30)?;
    // Audio path: what `process` does per block (exact copy + capture tap),
    // with the tap off (no editor) and on (editor open, ring drained).
    let mut audio_rows = Vec::new();
    for block in [32usize, 256, 1024] {
        for tap_on in [false, true] {
            let (l, r) = (noise(block, 1), noise(block, 2));
            let (mut ol, mut or) = (vec![0.0f32; block], vec![0.0f32; block]);
            let ring = CaptureRing::new();
            ring.set_active(tap_on);
            let mut tap = AudioTap::new(&ring, 1);
            let mut scratch = (vec![0.0f32; 64], vec![0.0f32; 64]);
            let mut ns = Vec::with_capacity(50_000);
            for _ in 0..50_000 {
                let t = Instant::now();
                copy_exact(&l, &mut ol);
                copy_exact(&r, &mut or);
                tap.after_block(&ring, &ol, &or, false);
                ns.push(t.elapsed().as_nanos() as f64);
                while ring.pop(&mut scratch.0, &mut scratch.1).is_some() {}
            }
            let deadline_ns = block as f64 / 48_000.0 * 1e9;
            let (p50, p95, p99, max) = (
                percentile(&mut ns.clone(), 0.5),
                percentile(&mut ns.clone(), 0.95),
                percentile(&mut ns.clone(), 0.99),
                percentile(&mut ns, 1.0),
            );
            println!(
                "audio path, {block:4}-frame block, tap {}: p50 {p50:6.0} ns, p95 {p95:6.0}, p99 {p99:6.0}, max {max:8.0} ns (48 kHz deadline {:.0} µs)",
                if tap_on { "on " } else { "off" },
                deadline_ns / 1e3
            );
            audio_rows.push(json!({ "block": block, "tap": tap_on, "p50_ns": p50, "p95_ns": p95, "p99_ns": p99, "max_ns": max, "deadline_ns": deadline_ns }));
        }
    }
    // Analysis (worker thread): seconds of audio analysed per second.
    let seconds = 20.0;
    let n = (seconds * 48_000.0) as usize;
    let (al, ar) = (noise(n, 3), noise(n, 4));
    let mut an = Analyzer::new(48_000);
    let t = Instant::now();
    let mut frames_out = 0;
    for (i, (cl, cr)) in al.chunks(64).zip(ar.chunks(64)).enumerate() {
        an.push(cl, cr, (i * 64) as u64, 1, |_| frames_out += 1);
    }
    let realtime = seconds / t.elapsed().as_secs_f64();
    println!("analysis: {realtime:.1}× real time ({frames_out} feature frames)");
    // GPU per engine.
    let gpu = Arc::new(GpuContext::headless().map_err(|e| e.to_string())?);
    let adapter = gpu.summary.line();
    println!("adapter: {adapter}");
    let mut r = Renderer::new(gpu.clone()).map_err(|e| e.to_string())?;
    let tiers: Vec<Quality> = match args.get("tier").as_deref() {
        Some(t) => vec![Quality::from_key(t).ok_or("--tier low|medium|high")?],
        None => vec![Quality::Low, Quality::Medium, Quality::High],
    };
    let mut rows = Vec::new();
    for scene in SceneId::ALL {
        for &tier in &tiers {
            let (median, p95) = gpu_frame_ms(&mut r, &gpu, scene, tier, w, h, frames)?;
            println!(
                "{:<24} {:<6} {w}×{h}: median {median:7.2} ms, p95 {p95:7.2} ms ({:5.1} fps)",
                scene.name(),
                tier.key(),
                1000.0 / median
            );
            rows.push(json!({ "scene": scene.name(), "tier": tier.key(), "median_ms": median, "p95_ms": p95 }));
        }
    }
    let report = json!({
        "tool": "cargo xtask bench", "stargate_version": sg_core::VERSION, "adapter": adapter,
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "audio_path": audio_rows,
        "audio_note": "copy_exact + AudioTap::after_block, the work of both adapters' process(), timed in this process (not through a host)",
        "analysis_x_realtime": realtime, "gpu_width": w, "gpu_height": h, "gpu_frames": frames, "gpu": rows,
        "note": "Measured on this machine and adapter; the TDD's frame-rate targets are for benchmarked discrete GPUs.",
    });
    std::fs::write(out.join("bench.json"), serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    println!("wrote {}", out.join("bench.json").display());
    Ok(())
}

fn rss_bytes() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = s.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

const SOAK_GROWTH_LIMIT_MIB_PER_HOUR: f64 = 32.0;

/// Least-squares growth rate of resident memory in MiB per hour after the
/// warm-up (the first fifth of the samples). `None` means there are not
/// enough samples to judge the trend.
fn growth_mib_per_hour(samples: &[(f64, u64)]) -> Option<f64> {
    if samples.len() < 8 {
        return None;
    }
    let after = &samples[samples.len() / 5..];
    if after.len() < 2 {
        return None;
    }
    let n = after.len() as f64;
    let mean_t = after.iter().map(|s| s.0).sum::<f64>() / n;
    let mean_rss = after.iter().map(|s| s.1 as f64 / 1048576.0).sum::<f64>() / n;
    let var_t = after.iter().map(|s| (s.0 - mean_t).powi(2)).sum::<f64>();
    if var_t <= 0.0 {
        return None;
    }
    let cov = after.iter().map(|s| (s.0 - mean_t) * (s.1 as f64 / 1048576.0 - mean_rss)).sum::<f64>();
    Some(cov / var_t * 3600.0)
}

/// Switches scenes every few seconds and resizes continuously for
/// `--minutes`, sampling resident memory; fails if memory keeps growing
/// after the warm-up.
pub fn soak(args: &crate::Args) -> Result<(), String> {
    let minutes: f64 = args.num("minutes", 30.0)?;
    let out = PathBuf::from(args.get("out").unwrap_or("artifacts/soak".into()));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let gpu = Arc::new(GpuContext::headless().map_err(|e| e.to_string())?);
    let adapter = gpu.summary.line();
    let mut r = Renderer::new(gpu.clone()).map_err(|e| e.to_string())?;
    let limits = QualityLimits::for_tier(Quality::Low);
    let sizes = [(320, 180), (640, 360), (200, 500), (800, 450), (1, 1), (480, 270)];
    let routes = sg_core::presets::default_routes();
    let prefs = Prefs::default();
    let start = Instant::now();
    let end = Duration::from_secs_f64(minutes * 60.0);
    let mut samples: Vec<(f64, u64)> = Vec::new();
    let (mut frames, mut switches, mut last_sample) = (0u64, 0u64, Instant::now() - Duration::from_secs(3600));
    let mut scene_i = 0usize;
    let (mut palette_i, mut palette_changes) = (0usize, 0u64);
    while start.elapsed() < end {
        let scene = SceneId::ALL[scene_i % SceneId::ALL.len()];
        let variant = (scene_i / SceneId::ALL.len()) % scene.variant_count();
        let mut p = ParamValues::default();
        p.select_scene(scene);
        p.set(ParamId::Variant, variant as f64);
        p.set(ParamId::Seed, (scene_i % 65_536) as f64);
        let mut sim = Simulation::with_params(&p);
        for k in 0..60 {
            // A palette and colour-mapping change every 10 frames: every
            // palette table (classic and transfer maps) is uploaded again
            // and again while the scenes switch.
            if k % 10 == 0 {
                let i = palette_i;
                p.select_palette(i % sg_core::params::PALETTE_COUNT);
                p.set(ParamId::ColorMapping, (i % 6) as f64);
                p.set(ParamId::SpectralColor, if i % 2 == 0 { 0.0 } else { 60.0 });
                palette_i += 1;
                palette_changes += 1;
            }
            let vs = sim.step(&StepInput { params: &p, routes: &routes, prefs: &prefs, features: None, dt: 1.0 / 30.0, view: [0.0, 0.0] });
            let (w, h) = sizes[(k / 10 + scene_i) % sizes.len()];
            r.render(&vs, &limits, w, h).map_err(|e| format!("{} at frame {frames}: {e}", scene.name()))?;
            frames += 1;
        }
        let _ = gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(Duration::from_secs(10)) });
        scene_i += 1;
        switches += 1;
        if last_sample.elapsed() >= Duration::from_secs(20) {
            last_sample = Instant::now();
            if let Some(b) = rss_bytes() {
                let t = start.elapsed().as_secs_f64();
                println!(
                    "{:7.1} s  {frames:8} frames  {switches:6} scene switches  {palette_changes:6} palette changes  RSS {:.1} MiB",
                    t,
                    b as f64 / 1048576.0
                );
                samples.push((t, b));
            }
        }
    }
    // After a warm-up (the first fifth), memory must not keep growing faster
    // than 32 MiB per hour, fitted over the remaining samples.
    let verdict = growth_mib_per_hour(&samples);
    if let Some(growth) = verdict {
        println!("memory growth after warm-up: {growth:.1} MiB/h");
    }
    let report = json!({
        "tool": "cargo xtask soak", "stargate_version": sg_core::VERSION, "adapter": adapter, "minutes": minutes,
        "frames": frames, "scene_switches": switches, "palette_changes": palette_changes, "rss_samples": samples.iter().map(|s| json!({"t": s.0, "rss": s.1})).collect::<Vec<_>>(),
        "growth_mib_per_hour_after_warmup": verdict,
    });
    std::fs::write(out.join("soak.json"), serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    match verdict {
        Some(g) if g > SOAK_GROWTH_LIMIT_MIB_PER_HOUR => Err(format!("resident memory grew {g:.1} MiB/h after warm-up")),
        Some(_) => {
            println!("soak passed: {frames} frames, {switches} scene switches in {minutes} min");
            Ok(())
        }
        None => Err("too short to judge memory (needs at least 8 samples, one every 20 s)".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn linear(minutes: u64, rate_mib_per_min: f64) -> Vec<(f64, u64)> {
        let count = minutes * 3;
        (1..=count)
            .map(|i| {
                let t = i as f64 * 20.0;
                let rss = 100 * MIB + (t / 60.0 * rate_mib_per_min * MIB as f64) as u64;
                (t, rss)
            })
            .collect()
    }

    #[test]
    fn steady_leak_is_judged_per_hour_not_over_the_whole_run() {
        let samples = linear(30, 1.9);
        let growth = growth_mib_per_hour(&samples).expect("30-minute soak has enough samples");
        assert!((growth - 114.0).abs() < 1.0, "a 1.9 MiB/min leak must read as about 114 MiB/h, got {growth:.1} MiB");
        assert!(growth > SOAK_GROWTH_LIMIT_MIB_PER_HOUR);
    }

    #[test]
    fn short_run_catches_a_fast_leak() {
        let samples = linear(3, 10.0);
        let growth = growth_mib_per_hour(&samples).expect("3-minute soak has enough samples");
        assert!((growth - 600.0).abs() < 5.0, "a 10 MiB/min leak must read as about 600 MiB/h, got {growth:.1} MiB");
        assert!(growth > SOAK_GROWTH_LIMIT_MIB_PER_HOUR);
    }

    #[test]
    fn flat_memory_and_a_warmup_spike_pass() {
        let flat: Vec<_> = (1..=90).map(|i| (i as f64 * 20.0, 100 * MIB)).collect();
        assert!(growth_mib_per_hour(&flat).unwrap().abs() < 1e-6);

        let mut warmed = flat;
        let warm_count = warmed.len() / 5;
        for sample in &mut warmed[..warm_count] {
            sample.1 += 40 * MIB;
        }
        let growth = growth_mib_per_hour(&warmed).expect("30-minute soak has enough samples");
        assert!(growth.abs() < 1.0, "warm-up growth must not fail the soak, got {growth:.1} MiB/h");
    }

    #[test]
    fn too_few_samples_have_no_verdict() {
        assert!(growth_mib_per_hour(&[]).is_none());
        let short: Vec<_> = (1..=7).map(|i| (i as f64 * 20.0, 100 * MIB)).collect();
        assert!(growth_mib_per_hour(&short).is_none());
    }
}
