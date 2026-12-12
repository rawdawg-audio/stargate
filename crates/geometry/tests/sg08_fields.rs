//! SG-08 (CPU): Gyroid Ocean's fields — periodicity, the helicoid
//! reference, gradient bounds, clear camera paths and a march that never
//! steps over a wall.

use sg_geometry::engines::gyroid::{level, thickness};
use sg_geometry::math::{add3, len3, norm3, scale3, sub3, V3};
use sg_geometry::periodic::{first_inside, helix_camera, hit_dist, march, wall, Field, FIELDS, HELIX_A};
use std::f64::consts::{PI, TAU};

/// Deterministic pseudo-random numbers in [0, 1).
struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    fn point(&mut self, r: f64) -> V3 {
        [self.range(-r, r), self.range(-r, r), self.range(-r, r)]
    }
    fn dir(&mut self) -> V3 {
        loop {
            let v = self.point(1.0);
            let l = len3(v);
            if l > 0.1 && l <= 1.0 {
                return scale3(v, 1.0 / l);
            }
        }
    }
}

const CUBIC: [Field; 3] = [Field::Gyroid, Field::SchwarzP, Field::SchwarzD];

#[test]
fn the_cubic_fields_are_2pi_periodic_and_d_has_its_product_form() {
    let mut r = Rng(1);
    for f in CUBIC {
        for _ in 0..2000 {
            let q = r.point(20.0);
            for e in [[TAU, 0.0, 0.0], [0.0, TAU, 0.0], [0.0, 0.0, TAU]] {
                assert!((f.value(add3(q, e)) - f.value(q)).abs() < 1e-9, "{f:?}");
            }
        }
    }
    // Schwarz D: the standard four-term nodal form equals the compact one used.
    for _ in 0..2000 {
        let [x, y, z] = r.point(10.0);
        let four = x.sin() * y.sin() * z.sin() + x.sin() * y.cos() * z.cos() + x.cos() * y.sin() * z.cos() + x.cos() * y.cos() * z.sin();
        assert!((four - Field::SchwarzD.value([x, y, z])).abs() < 1e-12);
    }
}

#[test]
fn the_helicoid_is_the_screw_surface_r_cos_u_r_sin_u_a_u() {
    let f = Field::Helicoid;
    // Every point of the parametric helicoid is on the zero set.
    for i in 0..200 {
        for j in 0..40 {
            let u = -10.0 + 20.0 * i as f64 / 200.0;
            let rr = -3.0 + 6.0 * j as f64 / 40.0;
            assert!(f.value([rr * u.cos(), rr * u.sin(), HELIX_A * u]).abs() < 1e-12);
        }
    }
    // And it is invariant under the screw motion (rotate θ, rise aθ).
    let mut r = Rng(2);
    for _ in 0..1000 {
        let q = r.point(5.0);
        let th = r.range(-PI, PI);
        let (s, c) = th.sin_cos();
        let moved = [c * q[0] - s * q[1], s * q[0] + c * q[1], q[2] + HELIX_A * th];
        assert!((f.value(moved) - f.value(q)).abs() < 1e-9);
    }
}

#[test]
fn gradients_are_exact_and_within_the_lipschitz_bounds() {
    let mut r = Rng(3);
    for f in FIELDS {
        let mut worst: f64 = 0.0;
        for _ in 0..20000 {
            let q = r.point(if f == Field::Helicoid { 4.0 } else { 12.0 });
            let g = f.gradient(q);
            let h = 1e-6;
            for k in 0..3 {
                let mut a = q;
                let mut b = q;
                a[k] += h;
                b[k] -= h;
                let fd = (f.value(a) - f.value(b)) / (2.0 * h);
                assert!((fd - g[k]).abs() < 1e-6, "{f:?}: gradient component {k}");
            }
            let ratio = len3(g) / f.lipschitz(q, 0.0);
            worst = worst.max(ratio);
        }
        println!("{f:?}: max |∇f| / bound = {worst:.4}");
        assert!(worst <= 1.0 + 1e-12, "{f:?}: the Lipschitz bound is violated");
    }
}

#[test]
fn the_camera_paths_are_clear_with_the_stated_margin() {
    let mut r = Rng(4);
    for f in CUBIC {
        let (o, d) = f.clear_line();
        for i in 0..4000 {
            let p = add3(o, scale3(d, i as f64 * 0.01));
            let v = f.value(p);
            assert!(v <= -1.0 + 1e-9, "{f:?}: f = {v} on the camera line");
        }
    }
    // For every level and thickness the controls reach, no wall is within
    // the clearance of the path.
    for f in FIELDS {
        for (sym, def, den) in [(0.0, 0.0, 0.0), (1.0, 1.0, 1.0), (0.5, 0.2, 0.4), (1.0, 0.0, 1.0), (0.0, 1.0, 1.0)] {
            for ph in [0.0, 0.5 * PI, PI, 1.5 * PI] {
                let c = level(f, sym, def, ph);
                let t = thickness(den);
                let clear = f.line_clearance(c, t);
                assert!(clear > 0.05, "{f:?}: clearance {clear} at c {c} t {t}");
                for _ in 0..400 {
                    let s = r.range(0.0, 20.0);
                    let base = match f {
                        Field::Helicoid => helix_camera(r.range(0.0, TAU), s),
                        _ => {
                            let (o, d) = f.clear_line();
                            add3(o, scale3(d, s))
                        }
                    };
                    let p = add3(base, scale3(r.dir(), 0.999 * clear * r.unit()));
                    assert!(wall(f, p, c, t) > 0.0, "{f:?}: a wall within the clearance (c {c}, t {t})");
                }
            }
        }
    }
}

#[test]
fn the_march_never_steps_over_a_wall() {
    let mut r = Rng(5);
    for f in FIELDS {
        let (c, t) = (level(f, 0.5, 0.2, 1.0), thickness(0.4));
        let (mut agree, mut total, mut grazing) = (0, 0, 0);
        let mut gaps: Vec<f64> = Vec::new();
        for _ in 0..1500 {
            let ro = match f {
                Field::Helicoid => helix_camera(r.range(0.0, TAU), r.range(-5.0, 5.0)),
                _ => {
                    let (o, d) = f.clear_line();
                    add3(o, scale3(d, r.range(0.0, 10.0)))
                }
            };
            let rd = match f {
                // Toward the staircase, so most rays meet it.
                Field::Helicoid => norm3(add3(scale3(norm3(sub3([0.0, 0.0, ro[2]], ro)), 1.0), scale3(r.dir(), 0.5))),
                _ => r.dir(),
            };
            let max_dist = 25.0;
            let fine = first_inside(f, ro, rd, c, t, 1e-3, max_dist);
            let m = march(f, ro, rd, c, t, 4000, max_dist);
            total += 1;
            if let Some(h) = m {
                // Every hit is on the wall (within the hit tolerance) …
                let p = add3(ro, scale3(rd, h.dist));
                let g = wall(f, p, c, t);
                assert!(g <= f.lipschitz(p, 0.1) * hit_dist(h.dist) * 1.01, "{f:?}: hit at {} off the wall (g = {g})", h.dist);
            }
            match (m, fine) {
                (Some(h), Some(b)) => {
                    // … and never beyond the first sample inside one: no
                    // wall is stepped over.
                    assert!(h.dist <= b + 1e-3, "{f:?}: march hit at {} but the ray is inside at {b}", h.dist);
                    gaps.push((b - h.dist).max(0.0));
                    agree += 1;
                }
                (None, None) => agree += 1,
                (Some(_), None) => grazing += 1, // touched a wall tangentially
                (None, Some(b)) => panic!("{f:?}: march missed a wall the ray enters at {b}"),
            }
        }
        gaps.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = gaps[gaps.len() * 95 / 100];
        // Gaps past 0.05: the ray grazed one wall within the tolerance
        // before entering another (or the same one further on).
        let far = gaps.iter().filter(|g| **g > 0.05).count() + grazing;
        println!("{f:?}: {agree}/{total} rays agree with brute force on hit/miss; entry gap p95 {p95:.4} cells; {far} tangent touches");
        // The tolerance is 0.001–0.007 cells along the normal (growing with
        // distance), i.e. that over sin(incidence) along the ray, plus the
        // reference's own 0.001 sampling.
        assert!(p95 < 0.02, "{f:?}: hits land early (p95 {p95})");
        assert!(far * 50 <= total, "{f:?}: too many tangent hits ({far})");
    }
}
