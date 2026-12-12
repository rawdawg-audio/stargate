//! SG-08 (CPU): Curvature Well's declared lensing — the deflection against
//! impact parameter (finite everywhere, the declared law away from the
//! core), the Einstein ring, the binary's mirror symmetry, the throat's
//! two-sided transport, and the absorption cutoff.

use sg_geometry::engines::curvature_well::{einstein_angle, lens, DISTANCE};
use sg_geometry::lensing::{angle, Lens};
use sg_geometry::math::{len3, norm3, V3};

fn single(k: f64, core: f64) -> Lens {
    Lens { masses: [([0.0; 3], k), ([0.0; 3], 0.0)], core, horizon: 0.0, throat: 0.0 }
}

#[test]
fn deflection_follows_the_declared_law_and_is_finite_at_every_impact_parameter() {
    // Weak field (deflections ≤ 0.01 rad), where the Born approximation —
    // the declared law — is the limit: α(b) = 2kb/(b² + r_c²) · [s/√(b² + r_c² + s²)]
    // over the path, from z = −38 to the far radius 40, → 4kb/(b² + r_c²).
    let (k, core) = (0.002, 0.2);
    let l = single(k, core);
    let mut worst: f64 = 0.0;
    for i in 0..=60 {
        let b = i as f64 * 0.1;
        let t = l.trace([b, 0.0, -38.0], [0.0, 0.0, 1.0], 20_000);
        assert!(t.dir.iter().all(|x| x.is_finite()) && t.escaped, "b {b}: {t:?}");
        let alpha = angle(t.dir, [0.0, 0.0, 1.0]);
        if b == 0.0 {
            assert!(alpha < 1e-12, "a central ray is deflected ({alpha})");
            continue;
        }
        let q = b * b + core * core;
        let exit = (40.0f64 * 40.0 - b * b).sqrt();
        let born = 2.0 * k * b / q * (exit / (q + exit * exit).sqrt() + 38.0 / (q + 38.0 * 38.0).sqrt());
        assert!((Lens::born_deflection(k, core, b) - born).abs() / born < 0.02, "the path is long enough to be the full law");
        let rel = (alpha - born).abs() / born;
        if b >= 0.5 {
            worst = worst.max(rel);
        }
    }
    println!("relative deviation from the Born (declared) deflection for b ≥ 2.5 r_c: {worst:.5}");
    assert!(worst < 0.03);
    // The deviation has two parts: the kernel's step (0.3 of the distance to
    // the lens) and the physical second-order term (the bent path passes
    // closer to the lens), proportional to the strength. At a fine step only
    // the latter remains: halving k halves it, so the integration converges
    // to the declared law as k → 0.
    let dev = |k: f64| -> f64 {
        let t = single(k, core).trace_with([1.0, 0.0, -38.0], [0.0, 0.0, 1.0], 400_000, 0.01);
        let q = 1.0 + core * core;
        let exit = (40.0f64 * 40.0 - 1.0).sqrt();
        let born = 2.0 * k / q * (exit / (q + exit * exit).sqrt() + 38.0 / (q + 38.0 * 38.0).sqrt());
        (angle(t.dir, [0.0, 0.0, 1.0]) - born) / born
    };
    let (d1, d2, d3) = (dev(0.004), dev(0.002), dev(0.001));
    println!("deviation at b = 1: k 0.004 → {d1:.5}, 0.002 → {d2:.5}, 0.001 → {d3:.5}");
    assert!((d1 / d2 - 2.0).abs() < 0.2 && (d2 / d3 - 2.0).abs() < 0.2, "not converging to the declared law");
    // And at any strength the response stays finite and bounded, peaking
    // near the core (softened, no 1/b blow-up).
    let strong = single(0.5, 0.2);
    let peak = (0..=100)
        .map(|i| angle(strong.trace([i as f64 * 0.01, 0.0, -38.0], [0.0, 0.0, 1.0], 20_000).dir, [0.0, 0.0, 1.0]))
        .fold(0.0, f64::max);
    assert!(peak.is_finite() && peak <= std::f64::consts::PI);
}

#[test]
fn an_aligned_source_is_imaged_as_a_ring_at_the_einstein_angle() {
    // Camera at distance D on −z, lens at the origin, source at infinity on
    // +z: rays leaving at angle θ end parallel to +z at θ = θE (lens
    // equation β = θ − α = 0), for every azimuth.
    for scale in [0.5, 1.0, 2.0] {
        let l = lens(0, scale, 0.5, 1.0);
        let te = einstein_angle(scale);
        let miss = |theta: f64, phi: f64| -> f64 {
            let d = [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()];
            let t = l.trace([0.0, 0.0, -DISTANCE], d, 20_000);
            assert!(t.escaped && !t.absorbed);
            // Signed: positive when the ray ends on the far side of the axis.
            let side = t.dir[0] * phi.cos() + t.dir[1] * phi.sin();
            side.signum() * angle(t.dir, [0.0, 0.0, 1.0])
        };
        // Bisect the ring angle along one azimuth.
        let (mut lo, mut hi) = (0.5 * te, 2.0 * te);
        assert!(miss(lo, 0.0) < 0.0 && miss(hi, 0.0) > 0.0);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if miss(mid, 0.0) < 0.0 {
                lo = mid
            } else {
                hi = mid
            }
        }
        let ring = 0.5 * (lo + hi);
        // The softened core and the finite distance shift it slightly.
        println!("scale {scale}: ring at {ring:.5} rad, θE = {te:.5}");
        assert!((ring / te - 1.0).abs() < 0.12, "ring {ring} vs θE {te}");
        for i in 0..12 {
            let phi = i as f64 * std::f64::consts::TAU / 12.0;
            assert!(miss(ring, phi).abs() < 1e-3 * te.max(0.05), "ring not round at azimuth {phi}");
        }
    }
}

#[test]
fn the_binary_lens_is_mirror_symmetric() {
    let l = lens(1, 1.0, 0.6, 0.5);
    for i in 0..200 {
        let a = i as f64 * 0.031;
        let d = norm3([0.12 * a.cos(), 0.12 * a.sin(), 1.0]);
        let m = [-d[0], d[1], d[2]];
        let (t1, t2) = (l.trace([0.0, 0.0, -DISTANCE], d, 20_000), l.trace([0.0, 0.0, -DISTANCE], m, 20_000));
        assert_eq!(t1.absorbed, t2.absorbed);
        if !t1.absorbed {
            let mirrored: V3 = [-t2.dir[0], t2.dir[1], t2.dir[2]];
            // Equal up to rounding (the two lenses are summed in the other order).
            assert!(angle(t1.dir, mirrored) < 1e-7);
        }
    }
}

#[test]
fn the_throat_sends_rays_to_the_other_side_and_stays_bounded() {
    let l = lens(2, 1.0, 0.5, 0.5);
    assert!(l.throat > 0.0 && l.horizon == 0.0);
    let (mut other, mut total) = (0, 0);
    for i in 0..400 {
        let a = i as f64 * 0.0157;
        let r = 0.002 * i as f64;
        let d = norm3([r * a.cos(), r * a.sin(), 1.0]);
        let t = l.trace([0.0, 0.0, -DISTANCE], d, 20_000);
        assert!(t.dir.iter().all(|x| x.is_finite()) && (len3(t.dir) - 1.0).abs() < 1e-9);
        assert!(t.crossings <= 4 && !t.absorbed);
        total += 1;
        if t.side == 1 {
            other += 1;
            assert!(t.crossings % 2 == 1);
        }
    }
    // Rays aimed into the throat end on the other side.
    let t = l.trace([0.0, 0.0, -DISTANCE], [0.0, 0.0, 1.0], 20_000);
    assert_eq!((t.side, t.crossings), (1, 1));
    println!("{other} of {total} rays end on the other side");
    assert!(other > 20 && other < total);
}

#[test]
fn rays_inside_the_cutoff_are_absorbed_and_none_escape_non_finite() {
    let l = lens(0, 1.0, 0.5, 0.5);
    let t = l.trace([0.0, 0.0, -DISTANCE], [0.0, 0.0, 1.0], 20_000);
    assert!(t.absorbed);
    // Every direction, even with a tiny step budget, gives a finite result.
    for budget in [1, 8, 48, 160] {
        for i in 0..100 {
            let a = i as f64 * 0.37;
            let d = norm3([0.4 * a.cos(), 0.4 * a.sin(), 1.0 - 0.001 * i as f64]);
            let t = l.trace([0.0, 0.0, -DISTANCE], d, budget);
            assert!(t.dir.iter().all(|x| x.is_finite()));
        }
    }
}
