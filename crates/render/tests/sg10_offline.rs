//! SG-10: the headless renderer is repeatable, sees no future audio, has
//! exact frame timing, and refuses impossible requests safely. Needs a GPU
//! adapter (hardware or software); without one: NOT RUN, or a failure with
//! `SG_REQUIRE_GPU` set.

use sg_core::offline::{FrameClock, TimedEvent};
use sg_core::params::{ParamId, ParamValues};
use sg_core::state::Prefs;
use sg_render::offline::{render, OfflineAudio, OfflineOptions};
use sg_render::{GpuContext, Renderer};
use std::sync::Arc;

fn gpu() -> Option<Arc<GpuContext>> {
    match GpuContext::headless() {
        Ok(g) => Some(Arc::new(g)),
        Err(e) => {
            assert!(std::env::var_os("SG_REQUIRE_GPU").is_none(), "SG_REQUIRE_GPU is set but no adapter works: {e}");
            println!("NOT RUN: no GPU adapter ({e})");
            None
        }
    }
}

fn audio(seconds: f64) -> OfflineAudio {
    let rate = 48_000;
    let n = (seconds * rate as f64) as usize;
    let l: Vec<f32> = (0..n)
        .map(|i| (0.3 * (std::f64::consts::TAU * 110.0 * i as f64 / rate as f64).sin() * if i > n / 3 { 1.0 } else { 0.1 }) as f32)
        .collect();
    OfflineAudio { rate, right: l.iter().map(|v| -v * 0.5).collect(), left: l }
}

fn opts(seconds: f64) -> OfflineOptions {
    OfflineOptions {
        width: 160,
        height: 90,
        fps: 24,
        seconds,
        params: ParamValues::default(),
        routes: sg_core::presets::default_routes(),
        prefs: Prefs::default(),
        events: vec![
            TimedEvent { sample: 24_000, id: ParamId::Hue, value: 40.0 },
            TimedEvent { sample: 24_000, id: ParamId::Hue, value: 300.0 },
        ],
    }
}

struct Run {
    features: Vec<Option<sg_core::analysis::FeatureFrame>>,
    uniforms: Vec<Vec<u8>>,
    images: Vec<Vec<u8>>,
    samples: Vec<u64>,
    hues: Vec<f64>,
}

fn run(r: &mut Renderer, a: &OfflineAudio, o: &OfflineOptions) -> Run {
    let mut out = Run { features: vec![], uniforms: vec![], images: vec![], samples: vec![], hues: vec![] };
    render(r, a, o, |rec, px| {
        if let Some(f) = rec.features {
            assert!(
                f.sample_index <= rec.sample,
                "frame {} saw audio up to {} beyond its boundary {}",
                rec.index,
                f.sample_index,
                rec.sample
            );
        }
        out.features.push(rec.features);
        out.uniforms.push(sg_geometry::bytemuck::bytes_of(&rec.uniforms).to_vec());
        out.images.push(px.to_vec());
        out.samples.push(rec.sample);
        out.hues.push(rec.visual.controls.hue_deg);
        Ok(())
    })
    .expect("render");
    out
}

#[test]
fn same_input_gives_the_same_features_uniforms_and_images() {
    let Some(g) = gpu() else { return };
    println!("adapter: {}", g.summary.line());
    let a = audio(2.0);
    let o = opts(2.0);
    let mut r = Renderer::new(g.clone()).unwrap();
    let first = run(&mut r, &a, &o);
    let mut r2 = Renderer::new(g).unwrap();
    let second = run(&mut r2, &a, &o);
    assert_eq!(first.features, second.features, "features differ between runs");
    assert_eq!(first.uniforms, second.uniforms, "uniforms differ between runs");
    // Same backend and build: images agree within a small tolerance (no
    // promise of bit identity across GPUs or drivers).
    for (k, (x, y)) in first.images.iter().zip(&second.images).enumerate() {
        let worst = x.iter().zip(y).map(|(p, q)| (*p as i32 - *q as i32).abs()).max().unwrap_or(0);
        assert!(worst <= 2, "frame {k}: images differ by up to {worst}/255");
    }
    // Frame count and exact boundaries.
    let clock = FrameClock::new(48_000, 24);
    assert_eq!(first.samples.len(), 48);
    for (n, s) in first.samples.iter().enumerate() {
        assert_eq!(*s, clock.sample_of(n as u64));
    }
    // Events at sample 24000 (frame 12 at 24 fps) apply in order: the last wins.
    assert_eq!(first.hues[11], ParamValues::default().get(ParamId::Hue));
    assert_eq!(first.hues[12], 300.0, "both events at sample 24000 apply at frame 12; the last one wins");
}

#[test]
fn audio_changes_the_picture_and_silence_keeps_structure() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let o = opts(2.0);
    let loud = run(&mut r, &audio(2.0), &o);
    let silent = run(&mut r, &OfflineAudio { rate: 48_000, left: vec![0.0; 96_000], right: vec![0.0; 96_000] }, &o);
    let luma = |px: &[u8]| px.chunks(4).map(|c| c[0] as f64 + c[1] as f64 + c[2] as f64).sum::<f64>() / (px.len() / 4) as f64;
    let (l, s) = (luma(loud.images.last().unwrap()), luma(silent.images.last().unwrap()));
    assert!(l > s * 1.2, "real audio brightens the scene (loud {l:.1}, silent {s:.1})");
    assert!(s > 1.0, "silence keeps a visible structure ({s:.2})");
    assert_ne!(loud.uniforms.last(), silent.uniforms.last());
}

#[test]
fn impossible_requests_fail_cleanly() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let a = audio(0.5);
    for bad in [
        OfflineOptions { width: 0, ..opts(0.5) },
        OfflineOptions { width: 100_000, ..opts(0.5) },
        OfflineOptions { fps: 0, ..opts(0.5) },
        OfflineOptions { seconds: f64::NAN, ..opts(0.5) },
        OfflineOptions { seconds: 1.0e9, ..opts(0.5) },
    ] {
        assert!(render(&mut r, &a, &bad, |_, _| Ok(())).is_err());
    }
    let mismatched = OfflineAudio { rate: 48_000, left: vec![0.0; 10], right: vec![0.0; 9] };
    assert!(render(&mut r, &mismatched, &opts(0.5), |_, _| Ok(())).is_err());
    // A sink failure (disk full, existing file) stops the run with an error.
    let mut calls = 0;
    let e = render(&mut r, &a, &opts(0.5), |_, _| {
        calls += 1;
        if calls == 3 {
            Err("disk full".into())
        } else {
            Ok(())
        }
    });
    assert!(e.is_err() && calls == 3);
}
