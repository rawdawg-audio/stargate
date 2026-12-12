//! SG-05 (CPU references): the three fractal recurrences and their bounds.

use sg_core::state::Quality;
use sg_geometry::engines::bulb::{hysteresis, step_factor, POWERS};
use sg_geometry::engines::cathedral::{box_params, MAX_DEPTH};
use sg_geometry::engines::julia::{iteration_cap, JULIA_HARD_CAP};
use sg_geometry::engines::QualityLimits;
use sg_geometry::fractal::*;
use sg_geometry::math::{add3, len3, norm3, scale3};

#[test]
fn julia_escape_reference_points() {
    // c = 0: |z| < 1 stays, |z| > 1 escapes.
    for r in [0.1, 0.5, 0.99] {
        assert!(!julia([r, 0.0], [0.0, 0.0], 500, 0.0).escaped);
    }
    for r in [1.01, 1.5, 3.0] {
        assert!(julia([r, 0.0], [0.0, 0.0], 500, 0.0).escaped);
    }
    // Basilica c = −1: 0 → −1 → 0 is a 2-cycle (bounded).
    assert!(!julia([0.0, 0.0], [-1.0, 0.0], 1000, 0.0).escaped);
    // Smooth count is continuous: nearby points outside differ little.
    let a = julia([1.3, 0.2], [-0.4, 0.6], 500, 0.0).smooth;
    let b = julia([1.3001, 0.2], [-0.4, 0.6], 500, 0.0).smooth;
    assert!((a - b).abs() < 0.01, "{a} vs {b}");
    // Trap is the orbit's closest approach (finite for escaping orbits).
    let e = julia([1.3, 0.2], [-0.4, 0.6], 500, 1.0);
    assert!(e.trap.is_finite() && e.trap >= 0.0);
}

#[test]
fn the_c_path_is_the_main_cardioid_boundary() {
    for k in 0..32 {
        let theta = k as f64 * 0.2;
        let c = cardioid_c(theta, 1.0);
        // On the boundary the attracting fixed point has multiplier |2z*| = 1,
        // with z* = e^{iθ}/2.
        let z = [0.5 * theta.cos(), 0.5 * theta.sin()];
        let z2 = [z[0] * z[0] - z[1] * z[1] + c[0], 2.0 * z[0] * z[1] + c[1]];
        assert!((z2[0] - z[0]).abs() < 1e-12 && (z2[1] - z[1]).abs() < 1e-12, "z* is fixed at θ = {theta}");
    }
}

#[test]
fn boundary_points_have_inside_and_outside_neighbours() {
    let c = cardioid_c(1.1, 1.0);
    for psi in [0.3, 1.4, 2.9, 4.2] {
        let b = julia_boundary_point(c, psi, 300);
        let mut inside = 0;
        let mut outside = 0;
        for k in 0..32 {
            let a = k as f64 * 0.196;
            let p = [b[0] + 0.01 * a.cos(), b[1] + 0.01 * a.sin()];
            if julia(p, c, 300, 0.0).escaped {
                outside += 1;
            } else {
                inside += 1;
            }
        }
        assert!(inside > 0 && outside > 0, "ψ {psi}: {inside} inside, {outside} outside around {b:?}");
    }
}

#[test]
fn mandelbulb_estimate_is_finite_and_never_steps_over_the_set() {
    for &n in &POWERS {
        // Finite everywhere in a box, including the origin and the bailout shell.
        for i in -6..=6 {
            for j in -6..=6 {
                for k in -6..=6 {
                    let p = [i as f64 * 0.25, j as f64 * 0.25, k as f64 * 0.25];
                    let (d, trap) = mandelbulb_de(p, n, 10, 0.0);
                    assert!(d.is_finite() && d >= 0.0 && trap.is_finite(), "power {n} at {p:?}: {d}");
                }
            }
        }
        // Conservative: sphere tracing with the estimate (the kernel's step
        // factor for this power) stops
        // before the first point a fine brute-force walk finds inside.
        let iters = 10;
        for r in 0..12 {
            let ang = r as f64 * 0.52;
            let ro = [2.6 * ang.cos(), 0.7 * (ang * 0.7).sin(), 2.6 * ang.sin()];
            let rd = norm3(scale3(add3(ro, [0.1 * (ang * 3.0).sin(), 0.0, 0.1]), -1.0));
            let mut t = 0.0;
            let mut hit = None;
            for _ in 0..400 {
                let d = mandelbulb_de(add3(ro, scale3(rd, t)), n, iters, 0.0).0;
                // The kernel's pixel-cone threshold (stricter constant): at
                // finite iterations the estimate inside the set is small but
                // not zero, so a fixed tiny threshold would march inward.
                if d < 0.0015 * t {
                    hit = Some(t);
                    break;
                }
                t += step_factor(n) * d;
                if t > 6.0 {
                    break;
                }
            }
            // The true set (membership at 60 iterations): finite-iteration
            // membership over-approximates it near the surface.
            let mut brute = None;
            let mut s = 0.0;
            while s < 6.0 {
                if mandelbulb_inside(add3(ro, scale3(rd, s)), n, 60, 0.0) {
                    brute = Some(s);
                    break;
                }
                s += 0.002;
            }
            if let Some(b) = brute {
                let h = hit.unwrap_or(f64::INFINITY);
                assert!(h <= b + 0.003, "power {n}, ray {r}: estimate stepped to {h} past the surface at {b}");
            }
        }
    }
}

#[test]
fn mandelbox_and_menger_estimates() {
    for variant in [0, 1] {
        let b = box_params(variant, 0.5, 0.2, 1.0);
        for i in -8..=8 {
            for j in -8..=8 {
                let p = [i as f64 * 0.4, j as f64 * 0.4, 0.13];
                let d = mandelbox_de(p, &b, MAX_DEPTH);
                assert!(d.is_finite() && d >= 0.0, "variant {variant} at {p:?}: {d}");
            }
        }
    }
    // Menger: the central corridor is empty at every depth; the corners are solid.
    for z in [-0.9, -0.3, 0.0, 0.5, 0.99] {
        assert!(menger_de([0.0, 0.0, z], 6) > 0.0);
    }
    // A point in the corner sub-cube at every level stays solid; the
    // centre of a level-3 sub-cube (0.9 lies in a middle third) is removed.
    assert!(menger_de([0.999, 0.999, 0.999], 6) <= 1e-9, "the corner is solid at every level");
    assert!(menger_de([0.9, 0.9, 0.9], 6) > 0.0, "a level-3 centre is removed");
    assert!(menger_de([2.0, 0.0, 0.0], 6) > 0.9, "outside the unit box: about the box distance");
}

#[test]
fn iteration_budgets_respect_the_tier_caps() {
    for q in Quality::ALL {
        let l = QualityLimits::for_tier(q);
        for k in 0..=10 {
            let d = k as f64 / 10.0;
            assert!(iteration_cap(&l, d) <= JULIA_HARD_CAP.min(l.max_steps * 2));
        }
        assert!(l.max_iterations <= MAX_DEPTH);
    }
    // Hysteresis: small target wobble never changes the count.
    let mut n = 8;
    for k in 0..100 {
        let target = 8.0 + 0.7 * (k as f64 * 0.37).sin();
        n = hysteresis(n, target);
        assert_eq!(n, 8);
    }
    assert_eq!(hysteresis(8, 9.0), 9);
    let _ = len3([0.0; 3]);
}
