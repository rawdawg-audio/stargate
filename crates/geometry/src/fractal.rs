//! CPU references of the three fractal engines (f64). The WGSL kernels
//! implement the same recurrences in f32; tests compare both.

use crate::math::{add3, dot3, len3, scale3, V3};

/// Escape radius² of the Julia iteration.
pub const JULIA_BAILOUT2: f64 = 256.0;

/// Result of iterating `z ← z² + c`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Escape {
    /// Iterations until |z|² > bailout (or `max` if it never escaped).
    pub n: u32,
    pub escaped: bool,
    /// Smooth (continuous) iteration count `n + 1 − log2(log|z|)`.
    pub smooth: f64,
    /// Minimum distance of the orbit to the trap (circle |z| = 0.6 and the
    /// real axis, weighted by `w`).
    pub trap: f64,
}

/// The Julia recurrence for `z0` and `c`, at most `max` iterations.
pub fn julia(z0: [f64; 2], c: [f64; 2], max: u32, w: f64) -> Escape {
    let (mut x, mut y) = (z0[0], z0[1]);
    let mut trap = f64::INFINITY;
    for n in 0..max {
        let r2 = x * x + y * y;
        let t = (r2.sqrt() - 0.6).abs() * (1.0 - w) + y.abs() * w;
        trap = trap.min(t);
        if r2 > JULIA_BAILOUT2 {
            let log_zn = 0.5 * r2.ln();
            let nu = (log_zn / std::f64::consts::LN_2).log2();
            return Escape { n, escaped: true, smooth: n as f64 + 1.0 - nu, trap };
        }
        let nx = x * x - y * y + c[0];
        y = 2.0 * x * y + c[1];
        x = nx;
    }
    Escape { n: max, escaped: false, smooth: max as f64, trap }
}

/// A point on the boundary of the main cardioid of the Mandelbrot set,
/// pushed outward/inward by `rho` (1 = on the boundary).
pub fn cardioid_c(theta: f64, rho: f64) -> [f64; 2] {
    let (s1, c1) = theta.sin_cos();
    let (s2, c2) = (2.0 * theta).sin_cos();
    [rho * (0.5 * c1 - 0.25 * c2), rho * (0.5 * s1 - 0.25 * s2)]
}

/// Bisects along the ray from the origin at angle `psi` for the first
/// boundary crossing of the filled Julia set within radius 2 (bounded).
pub fn julia_boundary_point(c: [f64; 2], psi: f64, max: u32) -> [f64; 2] {
    let (s, co) = psi.sin_cos();
    let inside = |r: f64| !julia([r * co, r * s], c, max, 0.0).escaped;
    let (mut lo, mut hi) = (0.0, 2.0);
    if !inside(lo) {
        // The origin escapes (disconnected set): use the radius where the
        // escape time peaks instead.
        let mut best = (0.0, 0u32);
        for k in 0..64 {
            let r = 2.0 * k as f64 / 64.0;
            let e = julia([r * co, r * s], c, max, 0.0);
            if e.n > best.1 {
                best = (r, e.n);
            }
        }
        return [best.0 * co, best.0 * s];
    }
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if inside(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    [lo * co, lo * s]
}

/// Mandelbulb distance estimate for power `n` (spherical-power recurrence)
/// with `iters` iterations, bailout 2. Returns (estimate, orbit trap).
/// `twist` adds a constant phase to the polar angle (a different but still
/// well-defined recurrence).
pub fn mandelbulb_de(p: V3, n: f64, iters: u32, twist: f64) -> (f64, f64) {
    let mut z = p;
    let mut dr = 1.0;
    let mut trap = f64::INFINITY;
    for _ in 0..iters {
        let r = len3(z);
        trap = trap.min(r);
        if r > 2.0 {
            break;
        }
        let theta = (z[2] / r.max(1e-300)).clamp(-1.0, 1.0).acos() + twist;
        let phi = z[1].atan2(z[0]);
        dr = r.powf(n - 1.0) * n * dr + 1.0;
        let zr = r.powf(n);
        let (st, ct) = (theta * n).sin_cos();
        let (sp, cp) = (phi * n).sin_cos();
        z = add3([zr * st * cp, zr * st * sp, zr * ct], p);
    }
    let r = len3(z).max(1e-300);
    (0.5 * r.ln().max(0.0) * r / dr.max(1e-300), trap)
}

/// `true` if `p` stays bounded under the Mandelbulb recurrence (membership
/// by brute force, used to test the estimator's conservativeness).
pub fn mandelbulb_inside(p: V3, n: f64, iters: u32, twist: f64) -> bool {
    let mut z = p;
    for _ in 0..iters {
        let r = len3(z);
        if r > 2.0 {
            return false;
        }
        let theta = (z[2] / r.max(1e-300)).clamp(-1.0, 1.0).acos() + twist;
        let phi = z[1].atan2(z[0]);
        let zr = r.powf(n);
        let (st, ct) = (theta * n).sin_cos();
        let (sp, cp) = (phi * n).sin_cos();
        z = add3([zr * st * cp, zr * st * sp, zr * ct], p);
    }
    len3(z) <= 2.0
}

/// Mandelbox parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxParams {
    pub scale: f64,
    pub fold_limit: f64,
    pub min_radius: f64,
    pub fixed_radius: f64,
}

/// Box fold: reflects each coordinate beyond ±limit back inside.
pub fn box_fold(v: V3, limit: f64) -> V3 {
    let f = |x: f64| x.clamp(-limit, limit) * 2.0 - x;
    [f(v[0]), f(v[1]), f(v[2])]
}

/// Sphere fold: inversion in the fixed sphere, linear inside the minimum
/// sphere. Returns the folded point and the derivative factor.
pub fn sphere_fold(v: V3, min_r: f64, fixed_r: f64) -> (V3, f64) {
    let r2 = dot3(v, v);
    let (m2, f2) = (min_r * min_r, fixed_r * fixed_r);
    if r2 < m2 {
        let k = f2 / m2;
        (scale3(v, k), k)
    } else if r2 < f2 {
        let k = f2 / r2;
        (scale3(v, k), k)
    } else {
        (v, 1.0)
    }
}

/// Mandelbox distance estimate with `iters` iterations.
pub fn mandelbox_de(p: V3, b: &BoxParams, iters: u32) -> f64 {
    let mut z = p;
    let mut dr = 1.0;
    for _ in 0..iters {
        z = box_fold(z, b.fold_limit);
        let (zz, k) = sphere_fold(z, b.min_radius, b.fixed_radius);
        z = add3(scale3(zz, b.scale), p);
        dr = dr * k * b.scale.abs() + 1.0;
    }
    len3(z) / dr.abs().max(1e-300)
}

/// Menger sponge IFS distance (exact for the iterated cross removal).
pub fn menger_de(p: V3, iters: u32) -> f64 {
    let sd_box = |q: V3, b: f64| {
        let d = [q[0].abs() - b, q[1].abs() - b, q[2].abs() - b];
        let outside = len3([d[0].max(0.0), d[1].max(0.0), d[2].max(0.0)]);
        outside + d[0].max(d[1]).max(d[2]).min(0.0)
    };
    let mut d = sd_box(p, 1.0);
    let mut s = 1.0;
    for _ in 0..iters {
        let a = [((p[0] * s).rem_euclid(2.0)) - 1.0, ((p[1] * s).rem_euclid(2.0)) - 1.0, ((p[2] * s).rem_euclid(2.0)) - 1.0];
        s *= 3.0;
        let r = [(1.0 - 3.0 * a[0].abs()).abs(), (1.0 - 3.0 * a[1].abs()).abs(), (1.0 - 3.0 * a[2].abs()).abs()];
        let da = r[0].max(r[1]);
        let db = r[1].max(r[2]);
        let dc = r[2].max(r[0]);
        let c = (da.min(db).min(dc) - 1.0) / s;
        d = d.max(c);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn julia_basics() {
        // c = 0: the unit disk is the filled Julia set.
        assert!(!julia([0.5, 0.0], [0.0, 0.0], 200, 0.0).escaped);
        assert!(julia([1.5, 0.0], [0.0, 0.0], 200, 0.0).escaped);
        // Smooth count increases continuously toward the boundary.
        let a = julia([1.2, 0.0], [0.0, 0.0], 200, 0.0).smooth;
        let b = julia([1.05, 0.0], [0.0, 0.0], 200, 0.0).smooth;
        assert!(b > a);
    }

    #[test]
    fn folds() {
        assert_eq!(box_fold([0.5, -0.5, 0.0], 1.0), [0.5, -0.5, 0.0]);
        assert_eq!(box_fold([1.5, -1.5, 0.0], 1.0), [0.5, -0.5, 0.0]);
        let (v, k) = sphere_fold([0.1, 0.0, 0.0], 0.5, 1.0);
        assert!((v[0] - 0.4).abs() < 1e-12 && (k - 4.0).abs() < 1e-12);
        let (v, _) = sphere_fold([0.8, 0.0, 0.0], 0.5, 1.0);
        assert!((v[0] - 1.25).abs() < 1e-12, "inversion: 1/0.8");
    }
}
