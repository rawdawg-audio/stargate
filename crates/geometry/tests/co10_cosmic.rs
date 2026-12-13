//! CO-10 (geometry): Cosmic Odyssey's world is deterministic, seeded and
//! bounded; every body clears the flight axis (the throats of Singularity
//! Passage are crossed by the explicit passage, never entered); the window
//! recentres over long travel with no large coordinate and no change of
//! content at the chunk seams; reverse travel revisits identical chunks;
//! the speed is smooth, signed and bounded; a short flight crosses several
//! distinct regions.

use sg_core::params::{ParamId, ParamValues};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput, VisualState};
use sg_core::state::{Prefs, Quality};
use sg_geometry::cosmos::*;
use sg_geometry::engines::cosmic::{max_accel, target_speed, Cosmic, BODY_FLOATS, STAR_FLOATS};
use sg_geometry::engines::{Engine, QualityLimits};
use sg_geometry::uniforms::FrameUniforms;
use std::collections::HashSet;

const TIERS: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

/// Visual states of `frames` steps of 1/30 s for Cosmic Odyssey with the
/// given parameters and no audio.
fn states(variant: usize, set: &[(ParamId, f64)], frames: usize, dt: f64) -> Vec<VisualState> {
    let mut p = ParamValues::default();
    p.select_scene(SceneId::CosmicOdyssey);
    p.set(ParamId::Variant, variant as f64);
    for (id, v) in set {
        p.set(*id, *v);
    }
    let mut sim = Simulation::with_params(&p);
    let prefs = Prefs::default();
    (0..frames).map(|_| sim.step(&StepInput { params: &p, routes: &[], prefs: &prefs, features: None, dt, view: [0.0; 2] })).collect()
}

#[test]
fn chunks_are_deterministic_seeded_and_bounded_per_tier() {
    for v in 0..4 {
        for tier in TIERS {
            let (sc, rc, vc) = caps(tier);
            for k in -60..60 {
                let a = chunk(v, 7, k, tier);
                assert_eq!(a, chunk(v, 7, k, tier), "v{v} k{k}: not deterministic");
                assert!(a.bodies.len() <= MAX_BODIES_PER_CHUNK && a.rocks.len() <= rc && a.stars.len() <= sc && a.veils.len() <= vc);
            }
        }
        // The seed and the chunk index change the content.
        let a = chunk(v, 7, 3, Quality::Medium);
        assert_ne!(a, chunk(v, 8, 3, Quality::Medium));
        assert_ne!(a, chunk(v, 7, 4, Quality::Medium));
    }
    // Every region of a variant's grammar appears along the axis, with no
    // region following itself.
    for v in 0..4 {
        let g = grammar(v);
        for w in 0..g.len() {
            assert_ne!(g[w], g[(w + 1) % g.len()], "v{v}: a region follows itself");
        }
    }
}

#[test]
fn every_body_clears_the_axis_and_throats_are_never_entered() {
    let (mut bodies, mut rocks, mut throats) = (0, 0, 0);
    for v in 0..4 {
        for seed in [1u32, 99, 31337] {
            for k in -300..300 {
                let c = chunk(v, seed, k, Quality::High);
                for b in &c.bodies {
                    if b.throat {
                        assert_eq!(v, 3, "a throat outside Singularity Passage");
                        assert!(b.centre[0] == 0.0 && b.centre[1] == 0.0);
                        throats += 1;
                    } else {
                        assert!(
                            b.axis_clearance() >= AXIS_MARGIN - 1e-9,
                            "v{v} seed {seed} k{k}: {b:?} clears the axis by {}",
                            b.axis_clearance()
                        );
                        bodies += 1;
                    }
                }
                for r in &c.rocks {
                    assert!(r.centre[0].hypot(r.centre[1]) - r.radius * ROCK_AXIS_MAX >= ASTEROID_MARGIN - 1e-9);
                    assert!(r.axes.iter().all(|a| *a > 0.0 && *a <= ROCK_AXIS_MAX));
                    rocks += 1;
                }
                for (p, _) in &c.stars {
                    assert!(p[0].hypot(p[1]) >= STAR_MARGIN);
                }
            }
        }
    }
    println!("{bodies} bodies, {rocks} asteroids and {throats} throats clear the flight axis");
    assert!(bodies > 500 && rocks > 5000 && throats > 20);
    // The passage: steps of every size, forward and back, never leave the
    // camera inside the excised ball of a throat, and do cross it.
    let seed = 5;
    let mut z = 0.0;
    let mut crossed = 0;
    let mut rng = 0x1234_5678u64;
    for i in 0..60_000 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let step = (rng >> 33) as f64 / (1u64 << 31) as f64 * 40.0;
        let dir = if (i / 7000) % 3 == 2 { -1.0 } else { 1.0 };
        let (nz, passed) = passage(3, seed, z, z + dir * step);
        crossed += passed as u32;
        z = nz;
        for k in chunk_of(z) - 1..=chunk_of(z) + 1 {
            if let Some(zt) = throat_of(3, seed, k) {
                assert!((z - zt).abs() >= PASSAGE_R - 1e-9, "the camera entered a throat at z {z} (throat {zt})");
            }
        }
    }
    assert!(crossed > 10, "only {crossed} passages");
    // Other variants never jump.
    assert_eq!(passage(0, seed, 0.0, 1e5), (1e5, false));
}

#[test]
fn the_window_recentres_over_long_travel_with_no_seam() {
    let tier = Quality::Medium;
    let lim = QualityLimits::for_tier(tier);
    let (mb, mr, ms, mv) = max_instances(tier);
    // Two hours of Relativistic Flight at full travel, in quarter-second
    // steps.
    let vs = states(1, &[(ParamId::Travel, 1.0)], 1, 0.25).pop().unwrap();
    let seed = 3;
    let mut e = Cosmic::new(1, seed);
    let (mut last_k, mut shifts, mut seams) = (None, 0, 0);
    for step in 0..28_800 {
        e.advance(&vs, &lim);
        let z = e.position().0;
        let k = chunk_of(z);
        if last_k == Some(k) && step % 10 != 0 {
            continue;
        }
        let mut u = FrameUniforms::default();
        e.uniforms(&vs, &lim, &mut u);
        // Uploaded coordinates stay small: the camera within its chunk,
        // every instance within the window.
        assert!(u.cam_pos[2] >= 0.0 && (u.cam_pos[2] as f64) < CHUNK_LEN, "camera z {} at step {step}", u.cam_pos[2]);
        for s in 0..4 {
            assert!(e.slot(s).unwrap().instances.iter().all(|x| x.is_finite() && x.abs() < 1500.0));
        }
        let n = |s: usize, f: usize| e.slot(s).unwrap().instances.len() / f;
        assert!(n(0, BODY_FLOATS) <= mb && n(1, 12) <= mr && n(3, STAR_FLOATS) <= ms && n(2, 8) <= mv);
        let window: Vec<i64> = e.chunks().iter().map(|(j, _)| *j).collect();
        assert_eq!(window, (k - BEHIND..=k + AHEAD).collect::<Vec<_>>());
        if last_k != Some(k) {
            shifts += 1;
            // Seam: every chunk of the shifted window is the chunk itself
            // (nothing appears, vanishes or changes at the seam), and the
            // uploaded stars are their world points relative to the new
            // origin (float32 rounding only).
            if shifts % 50 == 1 {
                let o = e.origin();
                let mut world = Vec::new();
                for (j, c) in e.chunks() {
                    assert_eq!(c, &chunk(1, seed, *j, tier), "chunk {j} changed in the window");
                    world.extend(c.stars.iter().map(|(p, _)| *p));
                }
                let up = &e.slot(3).unwrap().instances;
                assert_eq!(up.len() / STAR_FLOATS, world.len());
                for (x, p) in up.chunks(STAR_FLOATS).zip(&world) {
                    let d = [x[0] as f64 - p[0], x[1] as f64 - p[1], x[2] as f64 + o - p[2]];
                    assert!(d.iter().all(|v| v.abs() < 1e-3), "star off by {d:?} at k {k}");
                }
                seams += 1;
            }
            last_k = Some(k);
        }
    }
    let (z, speed, _) = e.position();
    println!("2 h of flight: z = {z:.0} units, {shifts} chunk changes ({seams} seams checked), speed {speed:.0}");
    assert!(z > 1.0e6 && shifts > 5000);
}

#[test]
fn reverse_travel_revisits_identical_chunks() {
    let lim = QualityLimits::for_tier(Quality::Medium);
    let fwd = states(0, &[(ParamId::Travel, 0.6)], 1, 1.0 / 30.0).pop().unwrap();
    let back = states(0, &[(ParamId::Travel, -0.6)], 1, 1.0 / 30.0).pop().unwrap();
    let mut e = Cosmic::new(0, 11);
    e.advance(&fwd, &lim);
    let k0 = chunk_of(e.position().0);
    let start: Vec<(i64, Chunk)> = e.chunks().to_vec();
    for _ in 0..600 {
        e.advance(&fwd, &lim);
    }
    assert!(chunk_of(e.position().0) >= k0 + 3, "did not move forward");
    let mut seen_back = false;
    for _ in 0..3000 {
        e.advance(&back, &lim);
        if chunk_of(e.position().0) == k0 {
            seen_back = true;
            break;
        }
    }
    assert!(seen_back, "did not come back");
    assert_eq!(e.chunks(), &start[..], "the chunks differ on the way back");
}

#[test]
fn speed_is_smooth_signed_and_bounded() {
    let lim = QualityLimits::for_tier(Quality::Medium);
    for v in 0..4 {
        for comfort in [false, true] {
            let mut e = Cosmic::new(v, 2);
            let mut prev = 0.0;
            for i in 0..900 {
                let travel = match i / 150 {
                    0 => 0.2,
                    1 => -0.6,
                    2 => 1.0,
                    3 => 0.0,
                    4 => -1.0,
                    _ => 0.4,
                };
                let mut vs = states(v, &[(ParamId::Travel, travel)], 1, 1.0 / 30.0).pop().unwrap();
                vs.comfort = comfort;
                // Loud bursts: a surge of every audio input.
                if i % 40 < 8 {
                    vs.direct.fast_rms = 1.0;
                    vs.direct.bands[0] = 1.0;
                    vs.direct.bass_attack = 1.0;
                    vs.direct.change = (i % 80 < 8) as u32 as f64;
                }
                e.advance(&vs, &lim);
                let s = e.position().1;
                assert!((s - prev).abs() <= max_accel(v, comfort) / 30.0 + 1e-9, "v{v}: speed jumped {prev} → {s}");
                let cap = target_speed(v, 1.0, 10.0, comfort).abs();
                assert!(s.abs() <= cap + 1e-9);
                // At Travel 0 the flight stops whatever the audio does.
                if i / 150 == 3 && i % 150 > 60 {
                    assert!(s.abs() < 1e-9, "v{v}: moving at Travel 0 ({s})");
                }
                prev = s;
            }
        }
    }
    // Without audio the speed is the travel's own speed.
    assert_eq!(target_speed(0, 0.5, 0.0, false), 70.0);
    assert_eq!(target_speed(1, -0.5, 0.0, false), -350.0);
    // The boost acts along the travel's sign only.
    assert!(target_speed(1, -0.5, 1.0, false) < -350.0);
    assert!(target_speed(1, 0.5, 1.0, false) > 350.0);
}

#[test]
fn surges_respect_their_cooldown() {
    let lim = QualityLimits::for_tier(Quality::Medium);
    let mut e = Cosmic::new(1, 4);
    let base = states(1, &[(ParamId::Travel, 0.5)], 1, 1.0 / 30.0).pop().unwrap();
    let mut surges = Vec::new();
    let mut last = 0.0;
    for i in 0..1800 {
        let mut vs = base;
        // A musical change every second.
        vs.direct.change = if i % 30 < 3 { 1.0 } else { 0.0 };
        e.advance(&vs, &lim);
        let mut u = FrameUniforms::default();
        e.uniforms(&vs, &lim, &mut u);
        if u.extra[8][0] > last + 0.5 {
            surges.push(i);
        }
        last = u.extra[8][0];
    }
    // 60 s with a change every second: a surge at most every 4 s.
    println!("surges at frames {surges:?}");
    assert!(surges.windows(2).all(|w| w[1] - w[0] >= 119), "surges closer than the cooldown: {surges:?}");
    assert!(surges.len() >= 11, "{} surges in 60 s", surges.len());
}

#[test]
fn a_short_flight_crosses_distinct_regions_and_bodies() {
    let lim = QualityLimits::for_tier(Quality::Medium);
    // The factory presets' travel per variant.
    for (v, travel) in [(0, 0.3), (1, 0.6), (2, 0.35), (3, 0.4)] {
        for seed in [1u32, 2, 3] {
            let vs = states(v, &[(ParamId::Travel, travel)], 1, 1.0 / 30.0).pop().unwrap();
            let mut e = Cosmic::new(v, seed);
            let mut regions = HashSet::new();
            let mut kinds = HashSet::new();
            // 30 s.
            for _ in 0..900 {
                e.advance(&vs, &lim);
                let z = e.position().0;
                regions.insert(region_blend(v, seed, z).0);
                for (_, c) in e.chunks() {
                    for b in &c.bodies {
                        if (b.centre[2] - z).abs() < 150.0 {
                            kinds.insert(b.kind as u32);
                        }
                    }
                    if !c.rocks.is_empty() && c.rocks.iter().any(|r| (r.centre[2] - z).abs() < 150.0) {
                        kinds.insert(10);
                    }
                }
            }
            println!("variant {v} seed {seed}: {} regions, {} kinds of object passed in 30 s", regions.len(), kinds.len());
            assert!(regions.len() >= 3, "v{v} seed {seed}: only {regions:?}");
            assert!(kinds.len() >= 2, "v{v} seed {seed}: only {kinds:?}");
        }
    }
}

#[test]
fn ray_casts_find_spheres_rings_and_ellipsoids() {
    let b = Body {
        centre: [0.0, 0.0, 100.0],
        radius: 10.0,
        kind: Kind::GasGiant,
        ring: 2.0,
        normal: [0.0, 1.0, 0.0],
        tone: 0.3,
        throat: false,
    };
    // Straight at the sphere: its near surface.
    let t = ray_body([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], &b, 1.0).unwrap();
    assert!((t - 90.0).abs() < 1e-9);
    // Scaled.
    assert!((ray_body([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], &b, 1.3).unwrap() - 87.0).abs() < 1e-9);
    // Down onto the ring plane at radius 15 (inside the annulus 12 … 20).
    let t = ray_body([15.0, 50.0, 100.0], [0.0, -1.0, 0.0], &b, 1.0).unwrap();
    assert!((t - 50.0).abs() < 1e-9);
    // The gap between sphere and ring, and beyond the ring: nothing.
    assert!(ray_body([11.0, 50.0, 100.0], [0.0, -1.0, 0.0], &b, 1.0).is_none());
    assert!(ray_body([21.0, 50.0, 100.0], [0.0, -1.0, 0.0], &b, 1.0).is_none());
    // An ellipsoid with semi-axes (1, 0.5, 0.5)·2, turned a quarter about z
    // by its tumble: along x it is now 1 deep.
    let r = Rock { centre: [0.0, 0.0, 0.0], radius: 2.0, quat: [0.0, 0.0, 0.0, 1.0], axes: [1.0, 0.5, 0.5], spin: 1.0 };
    assert!((ray_rock([-10.0, 0.0, 0.0], [1.0, 0.0, 0.0], &r, 0.0).unwrap() - 8.0).abs() < 1e-9);
    assert!((ray_rock([-10.0, 0.0, 0.0], [1.0, 0.0, 0.0], &r, std::f64::consts::FRAC_PI_2).unwrap() - 9.0).abs() < 1e-9);
    assert!(ray_rock([-10.0, 3.0, 0.0], [1.0, 0.0, 0.0], &r, 0.0).is_none());
}
