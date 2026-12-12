//! The 3-sphere S³ ⊂ R⁴ (curvature radius R: K = +1/R²).
//!
//! Points are unit vectors; geodesics are great circles
//! `x(s) = cos(s)·p + sin(s)·v` for a unit tangent `v ⊥ p`, closing after
//! 2π (2πR in metric units); the distance is `acos(⟨p,q⟩)`. The camera is
//! an orthonormal 4-frame (p, forward, right, up) — an SO(4) matrix whose
//! first column is the position.

use crate::math::{add4, dot4, len4, mul_mv, norm4, orthonormalize, scale4, M4, V4};
use std::f64::consts::PI;

pub fn distance(a: V4, b: V4) -> f64 {
    dot4(a, b).clamp(-1.0, 1.0).acos()
}

pub fn great_circle(p: V4, v: V4, s: f64) -> V4 {
    add4(scale4(p, s.cos()), scale4(v, s.sin()))
}

/// The Hopf fibre over the base point with polar angle `eta` and azimuth
/// `xi` on S²: the great circle spanned by the returned orthonormal pair.
pub fn hopf_fibre(eta: f64, xi: f64) -> (V4, V4) {
    let (c, s) = ((eta / 2.0).cos(), (eta / 2.0).sin());
    let a = [xi.cos() * c, xi.sin() * c, s, 0.0];
    let b = [-xi.sin() * c, xi.cos() * c, 0.0, s];
    (a, b)
}

/// Geodesic distance from `x` to the great circle spanned by orthonormal
/// `a`, `b`.
pub fn distance_to_circle(x: V4, a: V4, b: V4) -> f64 {
    let pa = dot4(x, a);
    let pb = dot4(x, b);
    (pa * pa + pb * pb).sqrt().clamp(0.0, 1.0).acos()
}

/// Geodesic distance from `x` to the Clifford torus |z1| = |z2| = 1/√2.
pub fn distance_to_clifford(x: V4) -> f64 {
    let r1 = (x[0] * x[0] + x[1] * x[1]).sqrt();
    let r2 = (x[2] * x[2] + x[3] * x[3]).sqrt();
    (r2.atan2(r1) - PI / 4.0).abs()
}

/// Base points of the Hopf fibres shown by the first variant: `rings`
/// latitudes with `per_ring` points each (a symmetric arrangement on S²).
pub fn hopf_bases(rings: usize, per_ring: usize) -> Vec<(f64, f64)> {
    let mut b = Vec::new();
    for i in 0..rings {
        let eta = PI * (i as f64 + 0.5) / rings as f64;
        for j in 0..per_ring {
            b.push((eta, 2.0 * PI * j as f64 / per_ring as f64 + 0.37 * i as f64));
        }
    }
    b
}

/// The camera frame: columns (position, forward, right, up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame4(pub M4);

impl Frame4 {
    pub fn identity() -> Frame4 {
        Frame4(crate::math::identity4())
    }

    pub fn p(&self) -> V4 {
        self.0[0]
    }

    /// Moves `s` radians along the forward great circle (rotation in the
    /// (position, forward) plane). After 2π the frame is back where it began.
    pub fn advance(&mut self, s: f64) {
        self.rotate(0, 1, s);
    }

    /// Rotates frame columns `i` and `j` by `a` (a rotation of SO(4) acting
    /// on the frame; keeps it orthonormal).
    pub fn rotate(&mut self, i: usize, j: usize, a: f64) {
        let (s, c) = a.sin_cos();
        let (ci, cj) = (self.0[i], self.0[j]);
        self.0[i] = add4(scale4(ci, c), scale4(cj, s));
        self.0[j] = add4(scale4(cj, c), scale4(ci, -s));
    }

    pub fn repair(&mut self) {
        self.0 = orthonormalize(&self.0);
    }

    /// The direction of a camera ray: (right, up, forward) local
    /// components mapped into the tangent space at the position.
    pub fn ray_dir(&self, local: [f64; 3]) -> V4 {
        let v = add4(add4(scale4(self.0[2], local[0]), scale4(self.0[3], local[1])), scale4(self.0[1], local[2]));
        norm4(v)
    }

    /// Applies a 4×4 isometry to the frame.
    pub fn transformed(&self, m: &M4) -> Frame4 {
        Frame4(std::array::from_fn(|c| mul_mv(m, self.0[c])))
    }
}

/// `true` when `x` is on the unit sphere within `eps`.
pub fn on_sphere(x: V4, eps: f64) -> bool {
    (len4(x) - 1.0).abs() < eps
}
