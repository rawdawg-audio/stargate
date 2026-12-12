//! SG-05 (GPU): the production kernels in probe mode against the CPU
//! references, and input responses of the first engines. Needs a GPU
//! adapter (hardware or software); NOT RUN without one unless
//! `SG_REQUIRE_GPU` is set.

use sg_core::analysis::FeatureFrame;
use sg_core::params::{ParamId, ParamValues};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput, VisualState};
use sg_core::state::{Prefs, Quality};
use sg_geometry::engines::bulb::step_factor;
use sg_geometry::engines::QualityLimits;
use sg_geometry::fractal;
use sg_geometry::math::{add3, norm3, scale3};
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

/// A visual state for `scene`/`variant` after `seconds` of the given input.
pub fn state(scene: SceneId, variant: usize, frame: Option<FeatureFrame>, seconds: f64, set: &[(ParamId, f64)]) -> VisualState {
    let mut p = ParamValues::default();
    p.set(ParamId::Scene, scene.index() as f64);
    p.set(ParamId::Variant, variant as f64);
    for (id, v) in set {
        p.set(*id, *v);
    }
    let routes = sg_core::presets::default_routes();
    let mut sim = Simulation::with_params(&p);
    let prefs = Prefs { comfort: false, ..Prefs::default() };
    let mut vs = sim.step(&StepInput { params: &p, routes: &routes, prefs: &prefs, features: frame.as_ref(), dt: 0.0, view: [0.0, 0.0] });
    let n = (seconds * 30.0) as usize;
    for _ in 0..n {
        vs =
            sim.step(&StepInput { params: &p, routes: &routes, prefs: &prefs, features: frame.as_ref(), dt: 1.0 / 30.0, view: [0.0, 0.0] });
    }
    vs
}

fn frame(bands_db: [f32; 7], rms_db: f32) -> FeatureFrame {
    FeatureFrame {
        valid: true,
        idle: false,
        rms_db,
        peak_db: rms_db + 3.0,
        band_db: bands_db,
        centroid: 0.5,
        sample_rate: 48_000,
        ..FeatureFrame::default()
    }
}

fn screen(px: u32, py: u32, w: u32, h: u32) -> [f64; 2] {
    let x = (2.0 * (px as f64 + 0.5) - w as f64) / h as f64;
    let y = -(2.0 * (py as f64 + 0.5) - h as f64) / h as f64;
    [x, y]
}

#[test]
fn julia_kernel_matches_the_cpu_recurrence() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let vs = state(SceneId::JuliaAbyss, 0, None, 1.0, &[]);
    let limits = QualityLimits::for_tier(Quality::Medium);
    let (w, h) = (128u32, 72u32);
    let lim1 = QualityLimits { render_scale: 1.0, ..limits };
    r.render(&vs, &lim1, w, h).unwrap();
    let (hw, hh, hdr) = r.read_hdr().unwrap();
    assert_eq!((hw, hh), (w, h));
    let u = *r.last_uniforms();
    let c = [u.extra[0][0] as f64, u.extra[0][1] as f64];
    let (zoom, rot) = (u.extra[0][2] as f64, u.extra[0][3] as f64);
    let center = [u.extra[1][0] as f64, u.extra[1][1] as f64];
    let limit = u.extra[1][2] as u32;
    let wtrap = u.extra[2][0] as f64;
    let (mut agree, mut total, mut worst_smooth) = (0, 0, 0.0f64);
    for py in 0..h {
        for px in 0..w {
            let p = screen(px, py, w, h);
            let (s, co) = rot.sin_cos();
            let q = [co * p[0] - s * p[1], s * p[0] + co * p[1]];
            let z0 = [center[0] + q[0] * 1.5 / zoom, center[1] + q[1] * 1.5 / zoom];
            let cpu = fractal::julia(z0, c, limit, wtrap);
            let i = ((py * w + px) * 4) as usize;
            let (gs, ge) = (hdr[i] as f64, hdr[i + 1] > 0.5);
            total += 1;
            if ge == cpu.escaped {
                agree += 1;
                if ge && cpu.n < limit / 2 {
                    worst_smooth = worst_smooth.max((gs - cpu.smooth).abs() / cpu.smooth.max(1.0));
                }
            }
        }
    }
    let frac = agree as f64 / total as f64;
    println!("Julia probe: escape agreement {:.2}%, worst relative smooth-count error {worst_smooth:.4}", 100.0 * frac);
    assert!(frac > 0.97, "GPU and CPU disagree on escape for {:.1}% of pixels", 100.0 * (1.0 - frac));
    // f16 storage of the probe (≈ 3 significant digits) bounds the comparison.
    assert!(worst_smooth < 0.02, "smooth iteration counts differ by up to {worst_smooth}");
}

#[test]
fn mandelbulb_kernel_hits_where_the_cpu_estimate_hits() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let vs = state(SceneId::Mandelbulb, 0, None, 1.0, &[]);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (96u32, 54u32);
    r.render(&vs, &limits, w, h).unwrap();
    let (_, _, hdr) = r.read_hdr().unwrap();
    let u = *r.last_uniforms();
    let eye = [u.cam_pos[0] as f64, u.cam_pos[1] as f64, u.cam_pos[2] as f64];
    let col = |k: usize| [u.cam[k][0] as f64, u.cam[k][1] as f64, u.cam[k][2] as f64];
    let (right, up, fwd) = (col(0), col(1), col(2));
    let focal = 1.6 * u.ctrl2[0] as f64;
    let (n, iters, twist, scale) = (u.extra[0][0] as f64, u.extra[0][1] as u32, u.extra[0][2] as f64, u.extra[0][3] as f64);
    let (eps, steps) = (u.extra[1][0] as f64, u.extra[1][1] as usize);
    let (mut agree, mut total, mut worst) = (0, 0, 0.0f64);
    for py in (0..h).step_by(2) {
        for px in (0..w).step_by(2) {
            let p = screen(px, py, w, h);
            let rd = norm3(add3(add3(scale3(right, p[0]), scale3(up, p[1])), scale3(fwd, focal)));
            let mut t = 0.5;
            let mut hit = None;
            for _ in 0..steps.min(160) {
                let q = add3(eye, scale3(rd, t));
                let d = fractal::mandelbulb_de(scale3(q, 1.0 / scale), n, iters, twist).0 * scale;
                if d < eps * t {
                    hit = Some(t);
                    break;
                }
                t += step_factor(n) * d;
                if t > 8.0 {
                    break;
                }
            }
            let i = ((py * w + px) * 4) as usize;
            let gt = hdr[i] as f64;
            let ghit = gt > 0.0;
            total += 1;
            if ghit == hit.is_some() {
                agree += 1;
                if let Some(ct) = hit {
                    worst = worst.max((gt - ct).abs() / ct);
                }
            }
        }
    }
    let frac = agree as f64 / total as f64;
    println!("Mandelbulb probe: hit agreement {:.2}%, worst relative hit-distance error {worst:.4}", 100.0 * frac);
    assert!(frac > 0.95, "hit/miss disagree on {:.1}% of rays", 100.0 * (1.0 - frac));
    assert!(worst < 0.03, "hit distances differ by up to {:.1}%", 100.0 * worst);
}

fn luma(px: &[u8]) -> Vec<f64> {
    px.chunks(4).map(|c| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64).collect()
}

#[test]
fn slit_gate_bands_light_their_own_ribbons_and_travel_moves_the_planes() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let limits = QualityLimits::for_tier(Quality::Medium);
    let (w, h) = (160u32, 90u32);
    let mut images = Vec::new();
    for band in 0..7 {
        let mut b = [-100.0f32; 7];
        b[band] = -6.0;
        let vs = state(
            SceneId::SlitGate,
            0,
            Some(frame(b, -20.0)),
            2.0,
            &[(ParamId::AudioAmount, 100.0), (ParamId::Travel, 0.0), (ParamId::Motion, 0.0)],
        );
        r.reset_feedback();
        r.render(&vs, &limits, w, h).unwrap();
        images.push(luma(&r.read_output().unwrap().2));
    }
    let silent = state(SceneId::SlitGate, 0, None, 2.0, &[(ParamId::Travel, 0.0), (ParamId::Motion, 0.0)]);
    r.reset_feedback();
    r.render(&silent, &limits, w, h).unwrap();
    let base = luma(&r.read_output().unwrap().2);
    // Each band brightens a different set of pixels.
    let diff: Vec<Vec<f64>> = images.iter().map(|im| im.iter().zip(&base).map(|(a, b)| (a - b).max(0.0)).collect()).collect();
    for (k, d) in diff.iter().enumerate() {
        assert!(d.iter().sum::<f64>() > 1000.0, "band {k} changed nothing");
    }
    for a in 0..7 {
        for b in a + 1..7 {
            let dot: f64 = diff[a].iter().zip(&diff[b]).map(|(x, y)| x * y).sum();
            let na: f64 = diff[a].iter().map(|x| x * x).sum::<f64>().sqrt();
            let nb: f64 = diff[b].iter().map(|x| x * x).sum::<f64>().sqrt();
            let corr = dot / (na * nb).max(1e-9);
            assert!(corr < 0.9, "bands {a} and {b} light the same pixels (overlap {corr:.2})");
        }
    }
    // Travel moves the planes: two frames 0.5 s apart differ.
    let lit = Some(frame([-12.0; 7], -12.0));
    let a = state(SceneId::SlitGate, 0, lit, 1.0, &[(ParamId::Travel, 0.8), (ParamId::AudioAmount, 100.0)]);
    let b = state(SceneId::SlitGate, 0, lit, 1.5, &[(ParamId::Travel, 0.8), (ParamId::AudioAmount, 100.0)]);
    r.reset_feedback();
    r.render(&a, &limits, w, h).unwrap();
    let ia = luma(&r.read_output().unwrap().2);
    r.reset_feedback();
    r.render(&b, &limits, w, h).unwrap();
    let ib = luma(&r.read_output().unwrap().2);
    let moved: f64 = ia.iter().zip(&ib).map(|(x, y)| (x - y).abs()).sum::<f64>() / ia.len() as f64;
    assert!(moved > 1.0, "travel did not move the planes ({moved})");
}

#[test]
fn every_fractal_responds_to_two_independent_inputs_and_stays_finite_at_extremes() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let limits = QualityLimits::for_tier(Quality::Low);
    for (scene, variants) in [(SceneId::JuliaAbyss, 2), (SceneId::Mandelbulb, 9), (SceneId::IfsCathedral, 3)] {
        for v in 0..variants {
            let quiet = state(scene, v, Some(frame([-90.0; 7], -90.0)), 2.0, &[(ParamId::AudioAmount, 100.0)]);
            let bass =
                state(scene, v, Some(frame([-6.0, -6.0, -90.0, -90.0, -90.0, -90.0, -90.0], -12.0)), 2.0, &[(ParamId::AudioAmount, 100.0)]);
            let treble =
                state(scene, v, Some(frame([-90.0, -90.0, -90.0, -90.0, -6.0, -6.0, -6.0], -12.0)), 2.0, &[(ParamId::AudioAmount, 100.0)]);
            let mut img = |vs: &VisualState| {
                r.reset_feedback();
                r.render(vs, &limits, 96, 54).unwrap();
                luma(&r.read_output().unwrap().2)
            };
            let (q, b, t) = (img(&quiet), img(&bass), img(&treble));
            let d = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(a, c)| (a - c).abs()).sum::<f64>() / x.len() as f64;
            assert!(
                d(&q, &b) > 0.3 && d(&q, &t) > 0.3 && d(&b, &t) > 0.3,
                "{} v{v}: inputs barely change the image ({:.2} {:.2} {:.2})",
                scene.name(),
                d(&q, &b),
                d(&q, &t),
                d(&b, &t)
            );
            // Extremes: every control at its limits, still finite and drawn.
            for &(lo, hi) in &[(0.0, 1.0)] {
                for x in [lo, hi] {
                    let set: Vec<(ParamId, f64)> = [
                        ParamId::Scale,
                        ParamId::Detail,
                        ParamId::Symmetry,
                        ParamId::Deformation,
                        ParamId::Density,
                        ParamId::Zoom,
                        ParamId::Travel,
                    ]
                    .iter()
                    .map(|id| (*id, id.desc().min + (id.desc().max - id.desc().min) * x))
                    .collect();
                    let vs = state(scene, v, Some(frame([0.0; 7], 0.0)), 1.0, &set);
                    let info = r.render(&vs, &QualityLimits::for_tier(Quality::High), 96, 54).unwrap();
                    assert!(info.drawn);
                    let (_, _, hdr) = r.read_hdr().unwrap();
                    assert!(hdr.iter().all(|v| v.is_finite()), "{} v{v}: non-finite output at extremes", scene.name());
                }
            }
        }
    }
}
