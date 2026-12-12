//! SG-06 (CPU references): the hyperbolic plane and H²×R, the 3-sphere,
//! and the camera frames that move through them.

use sg_core::params::{ParamId, ParamValues};
use sg_core::sim::{Simulation, StepInput};
use sg_core::state::{Prefs, Quality};
use sg_geometry::engines::hyperbolic::Hyperbolic;
use sg_geometry::engines::hyperbolic::Walls;
use sg_geometry::engines::spherical::{isoclinic, nearest, Spherical};
use sg_geometry::engines::{Engine, QualityLimits};
use sg_geometry::hyperbolic::*;
use sg_geometry::math::{dot4, len4, mul_mv, orthogonality_error, V4};
use sg_geometry::spherical::{distance as sdist, distance_to_circle, distance_to_clifford, great_circle, hopf_fibre, on_sphere, Frame4};
use std::f64::consts::{PI, TAU};

#[test]
fn hyperboloid_points_tangents_and_geodesic_arc_length() {
    let mut f = Frame::origin(0.7);
    f.advance(1.3);
    f.turn(0.4);
    for s in [0.0, 0.1, 1.0, 3.0, 6.0] {
        let x = geodesic(f.p, f.fwd, s);
        assert!((lorentz(x, x) + 1.0).abs() < 1e-9 * x[0] * x[0], "⟨x,x⟩ = −1 at s = {s}");
        assert!(x[0] > 0.0);
        assert!((distance(f.p, x) - s).abs() < 1e-7 * (1.0 + s), "distance equals arc length at s = {s}");
    }
    assert!((lorentz(f.fwd, f.fwd) - 1.0).abs() < 1e-12 && lorentz(f.p, f.fwd).abs() < 1e-12 && lorentz(f.fwd, f.right).abs() < 1e-12);
}

#[test]
fn reflections_are_lorentz_isometries_and_the_groups_are_hyperbolic() {
    for (p, q, r) in GROUPS {
        let g = TriangleGroup::new(p, q, r).unwrap();
        let gram = g.gram();
        for i in 0..3 {
            assert!((gram[i][i] - 1.0).abs() < 1e-12, "unit spacelike normals");
            for j in 0..3 {
                if i != j {
                    let m = g.order(i, j) as f64;
                    assert!((gram[i][j] + (PI / m).cos()).abs() < 1e-12, "⟨n{i},n{j}⟩ = −cos(π/{m})");
                }
            }
        }
        let mut a = Frame::origin(0.3);
        a.advance(0.8);
        let mut b = Frame::origin(2.1);
        b.advance(1.7);
        for n in g.normals {
            let (ra, rb) = (reflect(a.p, n), reflect(b.p, n));
            assert!((lorentz(ra, rb) - lorentz(a.p, b.p)).abs() < 1e-9, "reflection preserves the Lorentz product");
            let back = reflect(ra, n);
            assert!((0..3).all(|k| (back[k] - a.p[k]).abs() < 1e-12), "reflections are involutions");
        }
        // (R_i R_j)^m_ij = identity on a basis.
        for i in 0..3 {
            for j in i + 1..3 {
                for e in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
                    let mut x = e;
                    for _ in 0..g.order(i, j) {
                        x = reflect(reflect(x, g.normals[j]), g.normals[i]);
                    }
                    assert!((0..3).all(|k| (x[k] - e[k]).abs() < 1e-9), "({p},{q},{r}): (R{i}R{j})^{} ≠ I", g.order(i, j));
                }
            }
        }
        // Gauss–Bonnet: the triangle's area π − (π/p + π/q + π/r) is positive.
        let defect = PI - PI / p as f64 - PI / q as f64 - PI / r as f64;
        assert!(defect > 0.0);
        // The vertices lie on the hyperboloid and on their two mirrors.
        let v = g.vertices();
        for (k, (a, b)) in [(0usize, 1usize), (0, 2), (1, 2)].iter().enumerate() {
            let x = v[k];
            assert!((lorentz(x, x) + 1.0).abs() < 1e-9);
            assert!(lorentz(x, g.normals[*a]).abs() < 1e-9 && lorentz(x, g.normals[*b]).abs() < 1e-9, "vertex {k} on mirrors {a} and {b}");
        }
    }
    assert!(TriangleGroup::new(2, 3, 6).is_none(), "Euclidean triple refused");
    assert!(TriangleGroup::new(2, 3, 5).is_none(), "spherical triple refused");
}

#[test]
fn folding_lands_in_the_fundamental_domain_within_the_bound() {
    let g = TriangleGroup::new(7, 3, 2).unwrap();
    for k in 0..200 {
        let mut f = Frame::origin(k as f64 * 0.731);
        f.advance(0.03 * k as f64);
        let (x, _, count) = g.fold(f.p);
        assert!(g.in_domain(x, 1e-9), "point {k} not folded into the domain");
        assert!(count < 3 * MAX_FOLDS);
        // Folding is an isometry: the distance to the origin of the folded
        // point is at most the original distance (the domain contains it).
        assert!(distance(x, ORIGIN) <= distance(f.p, ORIGIN) + 1e-9);
    }
}

#[test]
fn frames_transport_and_recentre_without_changing_the_view() {
    let g = TriangleGroup::new(5, 4, 2).unwrap();
    let mut f = Frame::origin(0.2);
    let mut travelled = 0.0;
    for k in 0..400 {
        let start = f.p;
        f.advance(0.05);
        travelled += 0.05;
        assert!((distance(start, f.p) - 0.05).abs() < 1e-9);
        f.turn(0.01 * (k as f64 * 0.1).sin());
        assert!((lorentz(f.p, f.p) + 1.0).abs() < 1e-9);
        assert!(lorentz(f.p, f.fwd).abs() < 1e-9 && lorentz(f.fwd, f.right).abs() < 1e-9 && (lorentz(f.right, f.right) - 1.0).abs() < 1e-9);
        if k % 50 == 49 {
            // Distances from the camera to the tiling's walls along its view
            // directions are the same before and after recentring.
            let probe = |fr: &Frame| -> Vec<f64> {
                (0..8)
                    .map(|j| {
                        let a = j as f64 * TAU / 8.0;
                        let dir = [a.cos(), 0.0, a.sin()];
                        let (x, _) = ray_point(fr, 0.5, dir, 0.7, 1.0);
                        let (y, _, _) = g.fold(x);
                        distance_to_mirror(y, g.normals[2])
                    })
                    .collect()
            };
            let before = probe(&f);
            f.recenter(&g);
            let after = probe(&f);
            for (a, b) in before.iter().zip(&after) {
                assert!((a - b).abs() < 1e-7, "recentring changed the view ({a} vs {b})");
            }
            assert!(g.in_domain(f.p, 1e-9));
        }
    }
    assert!(travelled > 19.0);
}

#[test]
fn product_rays_are_geodesics_of_the_product_metric() {
    let mut f = Frame::origin(1.0);
    f.advance(0.4);
    for r in [0.5, 1.0, 2.0, 8.0] {
        for dir in [[0.0, 0.0, 1.0], [0.3, 0.2, 1.0], [-0.7, -0.5, 0.4], [0.1, 0.9, 0.2]] {
            for s in [0.2, 1.0, 3.5] {
                let (x, h) = ray_point(&f, 0.3, dir, s, r);
                let d = product_distance(f.p, 0.3, x, h, r);
                assert!((d - s).abs() < 1e-7 * (1.0 + s), "R {r}, dir {dir:?}, s {s}: product distance {d}");
            }
        }
    }
}

#[test]
fn curvature_radius_changes_the_geometry_not_just_the_scale() {
    // A geodesic circle of metric radius ρ in H² of radius R has
    // circumference 2πR·sinh(ρ/R): compare numerically.
    for r in [0.5, 1.0, 2.0, 4.0] {
        let rho = 2.0;
        let n = 32768;
        let f = Frame::origin(0.0);
        let mut c = 0.0;
        let pts: Vec<L3> = (0..=n)
            .map(|k| {
                let a = TAU * k as f64 / n as f64;
                ray_point(&f, 0.0, [a.cos(), 0.0, a.sin()], rho, r).0
            })
            .collect();
        for w in pts.windows(2) {
            c += r * distance(w[0], w[1]);
        }
        let expected = TAU * r * (rho / r).sinh();
        assert!((c - expected).abs() / expected < 2e-5, "R {r}: circumference {c} vs {expected}");
    }
    // The ratio circumference / (2πρ) is not a constant: this is geometry,
    // not a uniform rescaling (which would leave the ratio at 1).
    let ratio = |r: f64| (2.0 / r).sinh() * r / 2.0;
    assert!(ratio(1.0) > 1.8 && ratio(4.0) < 1.05 && ratio(0.5) > 6.0);
}

#[test]
fn hyperbolic_camera_stays_bounded_and_out_of_walls() {
    // At every step the eye is outside the wall solid (the kernel's own
    // distance, CPU twin), for wall heights and thicknesses across the
    // Scale, Symmetry and Deformation ranges and at full speed both ways.
    let mut worst = f64::MAX;
    for variant in 0..3 {
        // R = 1: rooms too small to walk (the camera flies over them); R = 3:
        // rooms large enough to walk through, rising over walls as needed.
        for (scale, sym, def, travel, radius) in [
            (1.0, 50.0, 20.0, 1.0, 1.0),
            (8.0, 100.0, 0.0, 1.0, 1.0),
            (0.25, 0.0, 100.0, -1.0, 1.0),
            (4.0, 100.0, 100.0, 0.6, 1.0),
            (8.0, 0.0, 0.0, -1.0, 1.0),
            (1.0, 50.0, 20.0, 1.0, 3.0),
            (8.0, 100.0, 0.0, 1.0, 3.0),
            (8.0, 0.0, 100.0, -1.0, 3.0),
            (0.25, 100.0, 0.0, 0.5, 3.0),
        ] {
            let mut p = ParamValues::default();
            p.set(ParamId::Scene, 4.0);
            p.set(ParamId::Variant, variant as f64);
            p.set(ParamId::Travel, travel);
            p.set(ParamId::Scale, scale);
            p.set(ParamId::Symmetry, sym);
            p.set(ParamId::Deformation, def);
            p.set(ParamId::Motion, 2.0);
            p.set(ParamId::CurvatureRadius, radius);
            let mut sim = Simulation::with_params(&p);
            let mut e = Hyperbolic::new(variant, 7);
            let l = QualityLimits::for_tier(Quality::Medium);
            let mut walked = false;
            for i in 0..3000 {
                let vs = sim.step(&StepInput {
                    params: &p,
                    routes: &[],
                    prefs: &Prefs::default(),
                    features: None,
                    dt: 1.0 / 30.0,
                    view: [0.0, 0.0],
                });
                e.advance(&vs, &l);
                assert!(
                    -lorentz(e.frame().p, ORIGIN) <= sg_geometry::engines::hyperbolic::RECENTER_COSH * 1.05,
                    "unbounded camera position"
                );
                if i > 30 {
                    let (x, h) = e.eye();
                    let clear = Walls::new(e.group(), &vs.controls).distance(x, h);
                    worst = worst.min(clear);
                    assert!(
                        clear > 0.02,
                        "variant {variant}, scale {scale}, R {radius}, travel {travel}: the eye is in a wall (clearance {clear:.4}) at step {i}"
                    );
                    walked |= !e.flying(radius);
                }
            }
            assert!(e.recentres() > 0, "100 s of travel recentred the camera");
            assert_eq!(
                walked,
                radius > 2.0,
                "variant {variant}: walking mode at R {radius} (room inradius {:.3})",
                e.cell_inradius(radius)
            );
        }
    }
    println!("smallest clearance of the eye from the walls: {worst:.4}");
}

#[test]
fn three_sphere_frames_close_great_circles_and_measure_arc_length() {
    let mut f = Frame4::identity();
    f.rotate(0, 2, 0.4);
    f.rotate(1, 3, 1.1);
    let start = f.p();
    let n = 1000;
    for _ in 0..n {
        f.advance(TAU / n as f64);
    }
    assert!(orthogonality_error(&f.0) < 1e-9, "frame orthonormal");
    assert!((0..4).all(|k| (f.p()[k] - start[k]).abs() < 1e-9), "a great circle closes after 2π");
    for s in [0.1, 1.0, 2.0, 3.0] {
        let mut g = Frame4::identity();
        g.advance(s);
        assert!((sdist(Frame4::identity().p(), g.p()) - s).abs() < 1e-9);
        assert!(on_sphere(g.p(), 1e-12));
        assert!(dot4(g.p(), g.0[1]).abs() < 1e-12, "tangent ⟂ position");
    }
}

#[test]
fn hopf_fibre_and_clifford_distances_match_brute_force() {
    let (a, b) = hopf_fibre(1.1, 0.7);
    assert!((len4(a) - 1.0).abs() < 1e-12 && (len4(b) - 1.0).abs() < 1e-12 && dot4(a, b).abs() < 1e-12);
    let pts: [V4; 4] = [[0.5, 0.5, 0.5, 0.5], [0.9, 0.1, 0.3, -0.3], [0.0, 0.0, 0.6, 0.8], [-0.2, 0.7, 0.1, 0.68]];
    for x in pts {
        let x = sg_geometry::math::norm4(x);
        let brute = (0..20000).map(|k| sdist(x, great_circle(a, b, TAU * k as f64 / 20000.0))).fold(f64::INFINITY, f64::min);
        assert!((distance_to_circle(x, a, b) - brute).abs() < 1e-6);
        // Clifford torus: brute force over its two angles.
        let mut best = f64::INFINITY;
        for i in 0..400 {
            for j in 0..400 {
                let (s, t) = (TAU * i as f64 / 400.0, TAU * j as f64 / 400.0);
                let q = [s.cos() / 2f64.sqrt(), s.sin() / 2f64.sqrt(), t.cos() / 2f64.sqrt(), t.sin() / 2f64.sqrt()];
                best = best.min(sdist(x, q));
            }
        }
        assert!((distance_to_clifford(x) - best).abs() < 2e-2, "Clifford distance {} vs {best}", distance_to_clifford(x));
    }
    // The isoclinic scene rotation is orthogonal.
    assert!(orthogonality_error(&isoclinic(0.83)) < 1e-12);
}

#[test]
fn spherical_camera_never_starts_inside_an_object() {
    for variant in 0..3 {
        let mut p = ParamValues::default();
        p.set(ParamId::Scene, 5.0);
        p.set(ParamId::Variant, variant as f64);
        p.set(ParamId::Travel, 1.0);
        let mut sim = Simulation::with_params(&p);
        let mut e = Spherical::new(variant, 11);
        let l = QualityLimits::for_tier(Quality::Medium);
        for _ in 0..600 {
            let vs = sim.step(&StepInput {
                params: &p,
                routes: &[],
                prefs: &Prefs::default(),
                features: None,
                dt: 1.0 / 30.0,
                view: [0.0, 0.0],
            });
            e.advance(&vs, &l);
            let mut u = sg_geometry::uniforms::FrameUniforms::default();
            e.uniforms(&vs, &l, &mut u);
            let r = vs.controls.curvature_radius;
            let radius = u.extra[0][1] as f64;
            // The scene rotation the kernel uses, applied to the camera.
            let aux: sg_geometry::math::M4 = std::array::from_fn(|c| std::array::from_fn(|k| u.aux[c][k] as f64));
            let clearance = nearest(variant, mul_mv(&aux, e.frame().p()), vs.controls.symmetry) * r;
            assert!(radius <= 0.46 * clearance + 1e-4 || radius <= 0.0051, "variant {variant}: radius {radius} vs clearance {clearance}");
        }
    }
}
