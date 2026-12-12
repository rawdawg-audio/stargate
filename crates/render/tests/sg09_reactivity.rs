//! SG-09 (GPU): every engine and variant, through the production renderer,
//! responds causally to two independent audio inputs (low bands vs high
//! bands, at equal level), differently; does not strobe in silence; and
//! stays finite with every control at its limits. Needs a GPU adapter.
//!
//! Strobing, as photosensitivity guidance defines a flash: a pair of
//! opposing changes of at least 10 % of full-scale luminance over a sizeable
//! area. Here: no 1/16 of the frame (a 4×4 grid cell) swings by ≥ 25.5/255
//! up then down (or down then up) within three frames. Stricter, for subtle
//! pulsing: the whole frame's mean may not oscillate by more than 0.5/255.
//! Regional sparkle (moving fine detail, edge crawl) is reported per scene
//! for the visual review, not gated.

#[path = "../../../test-support/probes.rs"]
mod probes;

use probes::{frame, gpu, state};
use sg_core::params::ParamId;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use sg_core::state::Quality;
use sg_geometry::engines::QualityLimits;
use sg_render::Renderer;

fn luma(px: &[u8]) -> Vec<f64> {
    px.chunks(4).map(|c| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64).collect()
}

/// Means of a 160×90 luma image over a grid of `n`×`n` cells.
fn cells(x: &[f64], n: usize) -> Vec<f64> {
    let (w, h) = (160, 90);
    let (cw, ch) = (w / n, h / n);
    let mut out = Vec::new();
    for cy in 0..n {
        for cx in 0..n {
            let mut s = 0.0;
            for y in 0..ch {
                for xx in 0..cw {
                    s += x[(cy * ch + y) * w + cx * cw + xx];
                }
            }
            out.push(s / (cw * ch) as f64);
        }
    }
    out
}

fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

fn diff(x: &[f64], y: &[f64]) -> f64 {
    x.iter().zip(y).map(|(a, c)| (a - c).abs()).sum::<f64>() / x.len() as f64
}

#[test]
fn every_engine_answers_two_independent_inputs_is_steady_in_silence_and_finite_at_extremes() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let limits = QualityLimits::for_tier(Quality::Low);
    let audio = [(ParamId::AudioAmount, 100.0)];
    let silent = frame([-90.0; 7], -90.0);
    let low = frame([-6.0, -6.0, -90.0, -90.0, -90.0, -90.0, -90.0], -12.0);
    let high = frame([-90.0, -90.0, -90.0, -90.0, -6.0, -6.0, -6.0], -12.0);
    let mut weakest = (f64::MAX, String::new());
    let mut jumpiest = (0.0f64, String::new());
    let mut failures: Vec<String> = Vec::new();
    for scene in SceneId::ALL {
        // PENDING(0.2 engines): remove once engines 13 and 14 exist.
        if sg_geometry::kernel(scene).is_none() {
            continue;
        }
        for v in 0..scene.variant_count() {
            let label = format!("{} / {}", scene.name(), scene.info().variants[v]);
            let mut img = |vs: &VisualState| {
                r.reset_feedback();
                r.render(vs, &limits, 96, 54).unwrap();
                luma(&r.read_output().unwrap().2)
            };
            let q = img(&state(scene, v, Some(silent), 2.0, &audio));
            let b = img(&state(scene, v, Some(low), 2.0, &audio));
            let t = img(&state(scene, v, Some(high), 2.0, &audio));
            let (qb, qt, bt) = (diff(&q, &b), diff(&q, &t), diff(&b, &t));
            println!("{label:<44} quiet–low {qb:6.2}  quiet–high {qt:6.2}  low–high {bt:6.2}");
            let m = qb.min(qt).min(bt);
            if m < weakest.0 {
                weakest = (m, label.clone());
            }
            if !(qb > 0.3 && qt > 0.3 && bt > 0.3) {
                failures.push(format!("{label}: the two inputs barely change the image ({qb:.2} {qt:.2} {bt:.2})"));
            }
            // Silence: no strobing. Four consecutive frames; smooth motion
            // changes brightness steadily, a flash or pulse oscillates, so
            // the check is on the temporal second difference — of the mean
            // (flash) and of 8×8 block means (regional pulse). Fine detail
            // moving with the camera averages out in the blocks.
            // Measured as used: Medium tier at 160×90, after a second of
            // silence so the engine has settled (trails grown, patches built).
            let medium = QualityLimits::for_tier(Quality::Medium);
            let mut frames = Vec::new();
            for i in 0..34 {
                let vs = state(scene, v, Some(silent), 2.0 + i as f64 / 30.0, &audio);
                r.render(&vs, &medium, 160, 90).unwrap();
                if i >= 30 {
                    frames.push(luma(&r.read_output().unwrap().2));
                }
            }
            let f = frames;
            let (mut pulsing, mut flash, mut sparkle) = (0.0f64, 0.0f64, 0.0f64);
            for i in 1..3 {
                pulsing = pulsing.max((mean(&f[i - 1]) - 2.0 * mean(&f[i]) + mean(&f[i + 1])).abs());
                let (c0, c1, c2) = (cells(&f[i - 1], 4), cells(&f[i], 4), cells(&f[i + 1], 4));
                for k in 0..c0.len() {
                    let (d1, d2) = (c1[k] - c0[k], c2[k] - c1[k]);
                    if d1 * d2 < 0.0 {
                        flash = flash.max(d1.abs().min(d2.abs()));
                    }
                }
                let (b0, b1, b2) = (cells(&f[i - 1], 10), cells(&f[i], 10), cells(&f[i + 1], 10));
                sparkle =
                    sparkle.max(b0.iter().zip(&b1).zip(&b2).map(|((x, y), z)| (x - 2.0 * y + z).abs()).sum::<f64>() / b0.len() as f64);
            }
            if sparkle > jumpiest.0 {
                jumpiest = (sparkle, label.clone());
            }
            println!(
                "{label:<44} silence: mean pulsing {pulsing:.3}, largest opposing swing of a 1/16 area {flash:.2}, sparkle {sparkle:.2}"
            );
            if !(pulsing < 0.5 && flash < 25.5) {
                failures.push(format!("{label}: strobing in silence (mean pulsing {pulsing:.3}, regional swing {flash:.2} of 255)"));
            }
        }
        // Every control at its limits: finite and drawn.
        for x in [0.0, 1.0] {
            let set: Vec<(ParamId, f64)> = [
                ParamId::Scale,
                ParamId::Detail,
                ParamId::Symmetry,
                ParamId::Deformation,
                ParamId::Density,
                ParamId::Zoom,
                ParamId::Travel,
                ParamId::DimensionRotation,
            ]
            .iter()
            .map(|id| (*id, id.desc().min + (id.desc().max - id.desc().min) * x))
            .collect();
            for v in 0..scene.variant_count() {
                let vs = state(scene, v, Some(frame([0.0; 7], 0.0)), 1.0, &set);
                let info = r.render(&vs, &QualityLimits::for_tier(Quality::High), 96, 54).unwrap();
                assert!(info.drawn, "{}: nothing drawn at extremes", scene.name());
                let (_, _, hdr) = r.read_hdr().unwrap();
                assert!(hdr.iter().all(|v| v.is_finite()), "{} v{v}: non-finite output at extremes", scene.name());
            }
        }
    }
    println!("weakest response: {:.2} ({}); most sparkle (reported, not gated): {:.2} ({})", weakest.0, weakest.1, jumpiest.0, jumpiest.1);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
