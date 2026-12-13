//! CO-05 (GPU): Paradox on the adapter against its CPU twins — the gravity
//! frame (`portals::hall_distance` + the portal crossing) on every lap,
//! every face as the floor, and the recursive megastructure
//! (`portals::rec_distance`) at several levels: the same hits and depths
//! (and doorway crossings) from the frame's own camera. The floating
//! clusters are excluded (rays toward them are skipped). Needs a GPU
//! adapter.

#[path = "../../../test-support/probes.rs"]
mod common;

use sg_core::params::ParamId;
use sg_core::scenes::SceneId;
use sg_core::state::Quality;
use sg_geometry::engines::QualityLimits;
use sg_geometry::math::{add3, dot3, norm3, scale3, V3};
use sg_geometry::portals::{cluster_centres, hall_distance, portals, rec_distance, CLUSTER_RADIUS, MAX_TRAVERSALS};
use sg_render::Renderer;

/// Whether a ray from `eye` passes near a floating cluster (in the chart
/// it starts in): those structures have no CPU twin here.
fn near_cluster(eye: V3, d: V3, variant: usize) -> bool {
    cluster_centres(variant).iter().any(|c| {
        let rel = sg_geometry::math::sub3(*c, eye);
        let along = dot3(rel, d).max(0.0);
        let closest = sg_geometry::math::sub3(rel, scale3(d, along));
        dot3(closest, closest).sqrt() < CLUSTER_RADIUS + 1.0
    })
}

/// The kernel's march, on the CPU: (distance, crossings) or None.
fn march(eye: V3, mut d: V3, spacing: f64, rec: Option<(f64, f64)>) -> (Option<f64>, u32) {
    let ps = portals(if rec.is_some() { 3 } else { 2 }, 0.0);
    let mut p = eye;
    let mut t = 0.0;
    let mut crossings = 0u32;
    for _ in 0..192 {
        let sd = match rec {
            Some((lambda, depth)) => rec_distance(p, lambda, depth),
            None => hall_distance(p, spacing),
        };
        if sd < 0.0015 * (1.0 + t) {
            return (Some(t), crossings);
        }
        let step = sd.max(0.01);
        let mut crossed = false;
        if crossings < MAX_TRAVERSALS && !ps.is_empty() {
            for k in [1usize, 0] {
                if let Some(c) = ps[k].crossing(p, d, step) {
                    p = ps[k].to.point(add3(p, scale3(d, c + 1e-3)));
                    d = ps[k].to.dir(d);
                    t += c + 1e-3;
                    crossings += 1;
                    crossed = true;
                    break;
                }
            }
        }
        if !crossed {
            p = add3(p, scale3(d, step));
            t += step;
        }
        if t > 160.0 {
            break;
        }
    }
    (None, crossings)
}

#[test]
fn the_cross_halls_kernel_hits_what_the_cpu_twin_hits_on_every_lap() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (64u32, 36u32);
    // Walk the halls for real (the engine advances only as frames render)
    // and probe once on each lap: every face is the floor once.
    let mut p = sg_core::params::ParamValues::default();
    p.select_scene(SceneId::Paradox);
    p.set(ParamId::Variant, 2.0);
    p.set(ParamId::Travel, 1.0);
    let prefs = sg_core::state::Prefs { comfort: false, ..Default::default() };
    let mut sim = sg_core::sim::Simulation::with_params(&p);
    let mut seen = Vec::new();
    let mut step = 0;
    while seen.len() < 4 && step < 2000 {
        step += 1;
        let vs = sim.step(&sg_core::sim::StepInput { params: &p, routes: &[], prefs: &prefs, features: None, dt: 0.25, view: [0.0, 0.0] });
        r.render(&vs, &limits, 8, 8).unwrap();
        let lap =
            [r.last_uniforms().extra[13][1], r.last_uniforms().extra[13][2], r.last_uniforms().extra[13][3]].map(|x| x.round() as i32);
        let x = r.last_uniforms().cam_pos[0];
        if seen.contains(&lap) || !(10.0..18.0).contains(&x) {
            continue;
        }
        seen.push(lap);
        let mut still = vs;
        still.dt = 0.0;
        r.render(&still, &limits, w, h).unwrap();
        let (seed, secs) = (lap, step as f64 * 0.25);
        let (_, _, hdr) = r.read_hdr().unwrap();
        let u = *r.last_uniforms();
        let eye = [u.cam_pos[0] as f64, u.cam_pos[1] as f64, u.cam_pos[2] as f64];
        let col = |i: usize| [u.cam[i][0] as f64, u.cam[i][1] as f64, u.cam[i][2] as f64];
        let (right, up, fwd) = (col(0), col(1), col(2));
        let focal = 1.6 * u.ctrl2[0] as f64;
        let spacing = u.extra[12][1] as f64;
        let (mut agree, mut total, mut cross_agree, mut errors) = (0, 0, 0, Vec::new());
        for py in 0..h {
            for px in 0..w {
                let sx = (2.0 * (px as f64 + 0.5) - w as f64) / h as f64;
                let sy = -(2.0 * (py as f64 + 0.5) - h as f64) / h as f64;
                let d = norm3(add3(add3(scale3(right, sx), scale3(up, sy)), scale3(fwd, focal)));
                if near_cluster(eye, d, 2) {
                    continue;
                }
                let (cpu, n) = march(eye, d, spacing, None);
                let i = ((py * w + px) * 4) as usize;
                let (gt, gn) = (hdr[i] as f64, hdr[i + 1] as f64);
                total += 1;
                if (gt > 0.0) == cpu.is_some() {
                    agree += 1;
                    if let Some(ct) = cpu {
                        errors.push((gt - ct).abs() / ct.max(0.05));
                    }
                }
                cross_agree += (gn as u32 == n) as usize;
            }
        }
        errors.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = errors.get(errors.len() * 95 / 100).copied().unwrap_or(0.0);
        let up_face = [u.extra[13][1], u.extra[13][2], u.extra[13][3]];
        println!(
            "cross halls, up {seed:?} after {secs} s (kernel up {up_face:?}): hit agreement {:.1}%, crossings agreement {:.1}%, depth p95 {p95:.4}",
            100.0 * agree as f64 / total as f64,
            100.0 * cross_agree as f64 / total as f64
        );
        assert!(dot3(up, up) > 0.99);
        assert!(agree as f64 / total as f64 > 0.97, "GPU and CPU disagree on hits");
        assert!(cross_agree as f64 / total as f64 > 0.97, "GPU and CPU disagree on doorway crossings");
        assert!(p95 < 0.02, "depth error p95 {p95}");
    }
    assert_eq!(seen.len(), 4, "the walk did not reach every face: {seen:?}");
}

#[test]
fn the_recursive_kernel_hits_what_the_cpu_twin_hits_at_several_levels() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (64u32, 36u32);
    let mut p = sg_core::params::ParamValues::default();
    p.select_scene(SceneId::Paradox);
    p.set(ParamId::Variant, 3.0);
    p.set(ParamId::Travel, 1.0);
    let prefs = sg_core::state::Prefs { comfort: false, ..Default::default() };
    let mut sim = sg_core::sim::Simulation::with_params(&p);
    let mut checked = 0;
    for step in 0..400 {
        let vs = sim.step(&sg_core::sim::StepInput { params: &p, routes: &[], prefs: &prefs, features: None, dt: 0.25, view: [0.0, 0.0] });
        r.render(&vs, &limits, 8, 8).unwrap();
        if step % 37 != 0 {
            continue;
        }
        let mut still = vs;
        still.dt = 0.0;
        r.render(&still, &limits, w, h).unwrap();
        let (_, _, hdr) = r.read_hdr().unwrap();
        let u = *r.last_uniforms();
        let eye = [u.cam_pos[0] as f64, u.cam_pos[1] as f64, u.cam_pos[2] as f64];
        let col = |i: usize| [u.cam[i][0] as f64, u.cam[i][1] as f64, u.cam[i][2] as f64];
        let (right, up, fwd) = (col(0), col(1), col(2));
        let focal = 1.6 * u.ctrl2[0] as f64;
        let (lambda, depth) = (u.extra[14][1] as f64, u.extra[14][3] as f64);
        let (mut agree, mut total, mut errors) = (0, 0, Vec::new());
        for py in 0..h {
            for px in 0..w {
                let sx = (2.0 * (px as f64 + 0.5) - w as f64) / h as f64;
                let sy = -(2.0 * (py as f64 + 0.5) - h as f64) / h as f64;
                let d = norm3(add3(add3(scale3(right, sx), scale3(up, sy)), scale3(fwd, focal)));
                let (cpu, _) = march(eye, d, 1.0, Some((lambda, depth)));
                let i = ((py * w + px) * 4) as usize;
                let gt = hdr[i] as f64;
                total += 1;
                if (gt > 0.0) == cpu.is_some() {
                    agree += 1;
                    if let Some(ct) = cpu {
                        errors.push((gt - ct).abs() / ct.max(0.05));
                    }
                }
            }
        }
        errors.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = errors.get(errors.len() * 95 / 100).copied().unwrap_or(0.0);
        let hits = errors.len();
        println!("recursion λ {lambda:.3}: {hits} hits, agreement {:.1}%, depth p95 {p95:.4}", 100.0 * agree as f64 / total as f64);
        assert!(agree as f64 / total as f64 > 0.97, "GPU and CPU disagree on the recursion at λ {lambda}");
        assert!(p95 < 0.02);
        checked += 1;
    }
    assert!(checked >= 8);
}
