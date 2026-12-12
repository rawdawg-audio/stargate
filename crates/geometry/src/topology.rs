//! Non-orientable surfaces for One-Sided Universe: parametrizations, their
//! boundary identifications, meshes and travelling markers.
//!
//! * Möbius strip (an embedding with boundary): `u ∈ [0, 2π)`, `v ∈ [−1, 1]`,
//!   `x = (1 + w·v/2·cos(u/2))·(cos u, sin u) , z = w·v/2·sin(u/2)`;
//!   identification `(u + 2π, v) ~ (u, −v)`.
//! * Klein bottle, figure-8 immersion: `u, v ∈ [0, 2π)`,
//!   `r = a + cos(u/2)·sin v − sin(u/2)·sin 2v`,
//!   `x = (r cos u, r sin u, sin(u/2)·sin v + cos(u/2)·sin 2v)`;
//!   identification `(u + 2π, v) ~ (u, −v)`, v periodic.
//! * Klein bottle, classic "bottle" immersion (a standard polynomial
//!   parametrization): `u ∈ [0, π)`, `v ∈ [0, 2π)`; identification
//!   `(u + π, v) ~ (u, π − v)`, v periodic.
//!
//! Both identifications reverse the v orientation, so the parameter-space
//! normal changes sign across the seam: the surfaces are one-sided. The
//! Klein immersions intersect themselves in R³ by necessity (no embedding
//! exists); that is shown, not hidden.

use crate::math::{add3, cross, len3, norm3, scale3, sub3, V3};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Mobius,
    Klein8,
    KleinBottle,
}

impl Surface {
    pub fn of_variant(v: usize) -> Surface {
        match v {
            0 => Surface::Mobius,
            1 => Surface::Klein8,
            _ => Surface::KleinBottle,
        }
    }

    /// Period of u (the seam is crossed when u advances by it).
    pub fn u_period(self) -> f64 {
        match self {
            Surface::KleinBottle => PI,
            _ => TAU,
        }
    }

    /// Range of v: `(min, max, periodic)`.
    pub fn v_range(self) -> (f64, f64, bool) {
        match self {
            Surface::Mobius => (-1.0, 1.0, false),
            _ => (0.0, TAU, true),
        }
    }

    /// The identification: where (u + period, v) lands in the fundamental
    /// domain, i.e. `(u, seam_v(v))`.
    pub fn seam_v(self, v: f64) -> f64 {
        match self {
            Surface::Mobius => -v,
            Surface::Klein8 => (-v).rem_euclid(TAU),
            Surface::KleinBottle => (PI - v).rem_euclid(TAU),
        }
    }

    pub fn point(self, u: f64, v: f64, width: f64) -> V3 {
        match self {
            Surface::Mobius => {
                let r = 1.0 + width * v * 0.5 * (u / 2.0).cos();
                [r * u.cos(), r * u.sin(), width * v * 0.5 * (u / 2.0).sin()]
            }
            Surface::Klein8 => {
                let a = 1.6;
                let (c2, s2) = ((u / 2.0).cos(), (u / 2.0).sin());
                let r = a + c2 * v.sin() - s2 * (2.0 * v).sin();
                [r * u.cos() * 0.6, r * u.sin() * 0.6, (s2 * v.sin() + c2 * (2.0 * v).sin()) * 0.6]
            }
            Surface::KleinBottle => {
                let (cu, su, cv, sv) = (u.cos(), u.sin(), v.cos(), v.sin());
                let x = -2.0 / 15.0 * cu * (3.0 * cv - 30.0 * su + 90.0 * cu.powi(4) * su - 60.0 * cu.powi(6) * su + 5.0 * cu * cv * su);
                let y = -1.0 / 15.0
                    * su
                    * (3.0 * cv - 3.0 * cu * cu * cv - 48.0 * cu.powi(4) * cv + 48.0 * cu.powi(6) * cv - 60.0 * su + 5.0 * cu * cv * su
                        - 5.0 * cu.powi(3) * cv * su
                        - 80.0 * cu.powi(5) * cv * su
                        + 80.0 * cu.powi(7) * cv * su);
                let z = 2.0 / 15.0 * (3.0 + 5.0 * cu * su) * sv;
                // Centre its bounding box (x ∈ [−1.52, 1.82], y ∈ [0, 4.21])
                // and scale it to about the size of the others, upright.
                [(x - 0.153) * 0.5, (y - 2.103) * 0.5, z * 0.5]
            }
        }
    }

    /// Unit normal from the parameter derivatives (central differences).
    pub fn normal(self, u: f64, v: f64, width: f64) -> V3 {
        let h = 1e-5;
        let du = sub3(self.point(u + h, v, width), self.point(u - h, v, width));
        let dv = sub3(self.point(u, v + h, width), self.point(u, v - h, width));
        let n = cross(du, dv);
        if len3(n) < 1e-14 {
            // Degenerate parameter point (the classic bottle's poles):
            // use a slightly offset sample.
            return self.normal(u + 1e-3, v + 1e-3, width);
        }
        norm3(n)
    }

    /// The seam-continuous ripple used by the kernel: odd in the seam
    /// sense, so the displaced surface still closes up.
    pub fn ripple(self, u: f64, v: f64, phase: f64) -> f64 {
        let k = TAU / self.u_period();
        let along = (1.5 * k * u + phase).sin();
        let across = match self {
            Surface::Mobius => (0.5 * PI * v).cos(),
            Surface::Klein8 => v.cos() + 0.3,
            Surface::KleinBottle => (v - 0.5 * PI).cos() + 0.3,
        };
        along * across
    }
}

/// Interleaved mesh vertices: position (3), normal (3), uv (2).
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    pub nu: usize,
    pub nv: usize,
}

/// Tessellates the fundamental domain on a (nu+1)×(nv+1) grid. The last
/// u column is the seam: its positions coincide with the first column at
/// the identified v.
pub fn mesh(s: Surface, nu: usize, nv: usize, width: f64) -> Mesh {
    let (v0, v1, _) = s.v_range();
    let up = s.u_period();
    let mut vertices = Vec::with_capacity((nu + 1) * (nv + 1) * 8);
    for i in 0..=nu {
        let u = up * i as f64 / nu as f64;
        for j in 0..=nv {
            let v = v0 + (v1 - v0) * j as f64 / nv as f64;
            let p = s.point(u, v, width);
            let n = s.normal(u, v, width);
            vertices.extend([p[0], p[1], p[2], n[0], n[1], n[2], u / up, j as f64 / nv as f64].iter().map(|x| *x as f32));
        }
    }
    let mut indices = Vec::with_capacity(nu * nv * 6);
    let row = (nv + 1) as u32;
    for i in 0..nu as u32 {
        for j in 0..nv as u32 {
            let a = i * row + j;
            let b = (i + 1) * row + j;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    Mesh { vertices, indices, nu, nv }
}

/// A marker travelling along u at fixed v, offset to one side of the
/// surface. Crossing the seam maps it to `(u − period, seam_v(v))` and flips
/// its side: after one loop it is on the other face — the one-sidedness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    pub u: f64,
    pub v: f64,
    pub side: f64,
    pub hue: f64,
}

impl Marker {
    pub fn advance(&mut self, s: Surface, du: f64) {
        self.u += du;
        let p = s.u_period();
        while self.u >= p {
            self.u -= p;
            self.v = s.seam_v(self.v);
            self.side = -self.side;
        }
        while self.u < 0.0 {
            self.u += p;
            self.v = s.seam_v(self.v);
            self.side = -self.side;
        }
    }

    /// World position: on the surface, lifted along the normal.
    pub fn position(&self, s: Surface, width: f64, lift: f64) -> V3 {
        add3(s.point(self.u, self.v, width), scale3(s.normal(self.u, self.v, width), lift * self.side))
    }
}
