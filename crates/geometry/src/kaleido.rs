//! Engine 13 — Kaleidoscopic Infinity: the CPU twin of the kernel's scalar
//! fields (`shaders/kaleidoscope.wgsl`).
//!
//! A screen point p (after the global rotation) has log-polar coordinates
//! `ρ = ln r`, θ. The angle is folded into one mirror wedge of the
//! dihedral group D_N, `f(θ) = |mod(θ + α, 2α) − α|` with `α = π/N`, after
//! a log-spiral twist `θ − twist·ρ`; every field is evaluated on (ρ, folded
//! angle) only, so it is invariant under the N rotations by `2π/N` and the N
//! reflections of D_N acting on the twisted coordinates (with twist 0: the
//! ordinary mirrors through the centre). A change of N cross-fades two
//! exact patterns (each D_N-symmetric; the mixture during the fade is not,
//! and is not claimed to be).
//!
//! Variants:
//! * 0 Chromatic Mandala — nested layers of contour rings whose radial
//!   coordinate is a log scale (each layer its own, drifting outward), with
//!   an angular motif inside the wedge.
//! * 1 Infinite Mirror Tunnel — nested regular N-gon chambers in log depth,
//!   travelled through (`travel` advances the depth), each chamber turned by
//!   a multiple of α (which keeps the D_N mirrors), a finite core.
//! * 2 Fractal Prism — a bounded Julia iteration `z ← z² + c` on the folded
//!   point, its orbit trap as the field.

use std::f64::consts::{PI, TAU};

/// Bounds of the symmetry order.
pub const MIN_N: u32 = 3;
pub const MAX_N: u32 = 24;
/// Most layers drawn.
pub const MAX_LAYERS: u32 = 6;
/// Julia iterations of the Fractal Prism.
pub const PRISM_ITERS: u32 = 20;
/// Radius below which the field fades (the centre is finite).
pub const CORE: f64 = 0.02;

/// Folds an angle into the mirror wedge [0, π/N] of D_N.
pub fn fold(theta: f64, n: u32) -> f64 {
    let a = PI / n as f64;
    let m = (theta + a).rem_euclid(2.0 * a);
    (m - a).abs()
}

/// The field parameters the kernel reads from the uniforms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub n: u32,
    pub layers: u32,
    pub twist: f64,
    pub density: f64,
    /// Log-depth travel (phase).
    pub travel: f64,
    /// Julia parameter (Fractal Prism).
    pub c: [f64; 2],
}

/// Log radius (with the core clamp) and folded angle of a point.
pub fn coords(p: [f64; 2], n: u32, twist: f64) -> (f64, f64) {
    let r = (p[0] * p[0] + p[1] * p[1]).sqrt().max(CORE);
    let rho = r.ln();
    let theta = p[1].atan2(p[0]) - twist * rho;
    (rho, fold(theta, n))
}

fn line(v: f64, sharp: f64) -> f64 {
    (1.0 - (2.0 * v - 1.0).abs()).max(0.0).powf(sharp)
}

/// The scalar field (0 … ~layers) of `variant` at `p`.
pub fn field(variant: usize, p: [f64; 2], k: &Params) -> f64 {
    let (rho, tf) = coords(p, k.n, k.twist);
    let alpha = PI / k.n as f64;
    let a = tf / alpha;
    match variant {
        0 => {
            let mut f = 0.0;
            for i in 0..k.layers.min(MAX_LAYERS) {
                let fi = i as f64;
                let rho_i = rho * (1.0 + 0.25 * fi) - k.travel * (0.6 + 0.2 * fi) + 0.37 * fi;
                let ring = (rho_i * (0.6 + 1.2 * k.density)).rem_euclid(1.0);
                let petal = (PI * a * (1.0 + (i % 3) as f64)).cos();
                let v = 0.5 + 0.5 * (TAU * ring + 2.0 * petal).sin();
                f += line(v, 3.0);
            }
            f
        }
        1 => {
            // Chamber index along the log depth, its N-gon wall.
            let z = -rho + k.travel;
            let dens = 1.2 + 2.0 * k.density;
            let idx = (z * dens).floor();
            // Each chamber turned by a whole number of α keeps the mirrors.
            let turned = fold(tf + idx * alpha, k.n);
            // Distance in log radius to the regular N-gon (vertices at even
            // multiples of α): its edge is r cos(α − φ) = R cos α.
            let poly = ((alpha - turned).cos() / alpha.cos()).ln();
            let w = (z * dens - idx) - poly * dens;
            line(w.rem_euclid(1.0), 8.0) + 0.5 * line((PI * a).cos() * 0.5 + 0.5, 12.0)
        }
        _ => {
            // Julia iteration on the folded point (scaled into the set).
            let r = rho.exp();
            let mut z = [r * tf.cos() * 1.6, r * tf.sin() * 1.6];
            let mut trap: f64 = 1.0e9;
            for _ in 0..PRISM_ITERS {
                z = [z[0] * z[0] - z[1] * z[1] + k.c[0], 2.0 * z[0] * z[1] + k.c[1]];
                let m = z[0] * z[0] + z[1] * z[1];
                trap = trap.min(m.sqrt());
                if m > 16.0 {
                    break;
                }
            }
            (-trap * 2.5).exp()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fold_lands_in_the_wedge_and_is_dihedral() {
        for n in MIN_N..=MAX_N {
            let a = PI / n as f64;
            for k in 0..500 {
                let th = -10.0 + 20.0 * k as f64 / 500.0;
                let f = fold(th, n);
                assert!((0.0..=a + 1e-12).contains(&f));
                // Rotation by 2α and reflection θ → −θ do not change it.
                assert!((fold(th + 2.0 * a, n) - f).abs() < 1e-9);
                assert!((fold(-th, n) - f).abs() < 1e-9);
            }
        }
    }
}
