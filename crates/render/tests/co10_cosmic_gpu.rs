//! CO-10 (GPU): Cosmic Odyssey's kernel draws the world model's bodies and
//! asteroids where the CPU ray casts put them. In probe mode each pixel
//! holds the ray parameter of the nearest surface and what it is (body kind,
//! ring or disk, asteroid), so this checks the impostor quads' coverage,
//! the analytic intersections, the tumble of the asteroids and the depth
//! ordering between instances (frag_depth), against
//! `sg_geometry::cosmos::{ray_body, ray_rock}` with the throat rule (its
//! sphere opens onto the space beyond). Needs a GPU adapter.

#[path = "../../../test-support/probes.rs"]
mod common;

use sg_core::params::{ParamId, ParamValues};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput};
use sg_core::state::{Prefs, Quality};
use sg_geometry::cosmos::{ray_body, ray_rock, Body, Kind, Rock};
use sg_geometry::driver::SceneDriver;
use sg_geometry::engines::cosmic::{BODY_FLOATS, ROCK_FLOATS};
use sg_geometry::engines::QualityLimits;
use sg_render::Renderer;

fn kind_of(x: f32) -> Kind {
    match x as u32 {
        0 => Kind::Planet,
        1 => Kind::Moon,
        2 => Kind::GasGiant,
        3 => Kind::Star,
        _ => Kind::DarkBody,
    }
}

/// The probe's (t, code) for one body: the sphere (code kind + 1) or the
/// ring/disk (kind + 11), nearest first; a throat's sphere shows nothing.
fn probe_body(ro: [f64; 3], rd: [f64; 3], b: &Body, s: f64) -> Option<(f64, f64)> {
    let sphere = ray_body(ro, rd, &Body { ring: 1.0, ..*b }, s);
    let any = ray_body(ro, rd, b, s)?;
    let on_ring = sphere != Some(any);
    if b.throat && !on_ring {
        return None;
    }
    Some((any, b.kind as u32 as f64 + if on_ring { 11.0 } else { 1.0 }))
}

#[test]
fn the_kernel_draws_bodies_and_asteroids_where_the_twin_finds_them() {
    let Some(g) = common::gpu() else { return };
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (128u32, 72u32);
    let mut total_hits = 0usize;
    for variant in 0..4 {
        let mut p = ParamValues::default();
        p.select_scene(SceneId::CosmicOdyssey);
        p.set(ParamId::Variant, variant as f64);
        p.set(ParamId::Travel, 0.45);
        // The view turns toward the bodies; larger bodies.
        p.set(ParamId::Symmetry, 100.0);
        p.set(ParamId::Scale, 1.5);
        let prefs = Prefs::default();
        let (mut agree, mut compared, mut hits) = (0usize, 0usize, 0usize);
        // The renderer and a twin driver see the same history (a render
        // every frame); compared every second.
        let mut r = Renderer::new(g.clone()).unwrap();
        r.set_probe(true);
        let mut sim = Simulation::with_params(&p);
        let mut twin = SceneDriver::new();
        for f in 0..450 {
            let vs = sim.step(&StepInput { params: &p, routes: &[], prefs: &prefs, features: None, dt: 1.0 / 30.0, view: [0.0; 2] });
            r.render(&vs, &limits, w, h).unwrap();
            let (engine, u) = twin.update(&vs, &limits, w, h).unwrap();
            if f % 30 != 29 {
                continue;
            }
            assert_eq!(u.cam_pos, r.last_uniforms().cam_pos, "the twin drifted from the renderer");
            let (_, _, px) = r.read_hdr().unwrap();
            let bodies: Vec<Body> = engine
                .slot(0)
                .unwrap()
                .instances
                .chunks(BODY_FLOATS)
                .map(|x| Body {
                    centre: [x[0] as f64, x[1] as f64, x[2] as f64],
                    radius: x[3] as f64,
                    normal: [x[4] as f64, x[5] as f64, x[6] as f64],
                    ring: x[7] as f64,
                    kind: kind_of(x[8]),
                    tone: x[9] as f64,
                    throat: x[10] > 0.5,
                })
                .collect();
            let rocks: Vec<Rock> = engine
                .slot(1)
                .unwrap()
                .instances
                .chunks(ROCK_FLOATS)
                .map(|x| Rock {
                    centre: [x[0] as f64, x[1] as f64, x[2] as f64],
                    radius: x[3] as f64,
                    quat: [x[4] as f64, x[5] as f64, x[6] as f64, x[7] as f64],
                    axes: [x[8] as f64, x[9] as f64, x[10] as f64],
                    spin: x[11] as f64,
                })
                .collect();
            let scale = u.extra[4][0] as f64;
            let phase = u.extra[4][1] as f64;
            let ro = [u.cam_pos[0] as f64, u.cam_pos[1] as f64, u.cam_pos[2] as f64];
            let col = |i: usize| [u.cam[i][0] as f64, u.cam[i][1] as f64, u.cam[i][2] as f64];
            let (cr, cu, cf) = (col(0), col(1), col(2));
            let focal = 1.6 * (u.ctrl2[0] as f64).max(0.05);
            for py in 0..h {
                for pxl in 0..w {
                    let x = (2.0 * (pxl as f64 + 0.5) - w as f64) / h as f64;
                    let y = -(2.0 * (py as f64 + 0.5) - h as f64) / h as f64;
                    let d: [f64; 3] = std::array::from_fn(|i| cr[i] * x + cu[i] * y + cf[i] * focal);
                    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    let rd = [d[0] / n, d[1] / n, d[2] / n];
                    let mut best: Option<(f64, f64)> = None;
                    for b in &bodies {
                        if let Some(hit) = probe_body(ro, rd, b, scale) {
                            if best.is_none_or(|bb| hit.0 < bb.0) {
                                best = Some(hit);
                            }
                        }
                    }
                    for k in &rocks {
                        if let Some(t) = ray_rock(ro, rd, k, phase) {
                            if best.is_none_or(|bb| t < bb.0) {
                                best = Some((t, 21.0));
                            }
                        }
                    }
                    let i = ((py * w + pxl) * 4) as usize;
                    let (gt, gc) = (px[i] as f64, px[i + 1] as f64);
                    compared += 1;
                    let ok = match best {
                        None => gc < 0.5,
                        // Half-float storage of t: relative tolerance.
                        Some((t, c)) => (gc - c).abs() < 0.5 && (gt - t).abs() <= 0.01 * t + 0.05,
                    };
                    if best.is_some() {
                        hits += 1;
                    }
                    agree += ok as usize;
                }
            }
        }
        let frac = agree as f64 / compared as f64;
        println!(
            "variant {variant}: {hits} surface pixels of {compared} ({:.1}%), {:.2}% agree with the twin",
            100.0 * hits as f64 / compared as f64,
            100.0 * frac
        );
        // Silhouette pixels may round differently between f32 and f64.
        assert!(frac > 0.995, "variant {variant}: GPU differs from the twin on {:.2}% of pixels", 100.0 * (1.0 - frac));
        total_hits += hits;
    }
    assert!(total_hits > 2000, "too few surface pixels to compare ({total_hits})");
}
