//! The hyperbolic plane H² in the hyperboloid model, and H²×R.
//!
//! Points of H² are vectors `x = (x0, x1, x2)` of R^(2,1) with
//! `⟨x,x⟩ = −1, x0 > 0` under the Lorentz product
//! `⟨a,b⟩ = −a0·b0 + a1·b1 + a2·b2`. Geodesics are
//! `x(s) = cosh(s)·p + sinh(s)·v` for a unit spacelike tangent `v`
//! (`⟨v,v⟩ = 1, ⟨p,v⟩ = 0`); the distance is `acosh(−⟨p,q⟩)`. A curvature
//! radius R scales every H² distance by R, so K = −1/R². H²×R adds a
//! Euclidean height with the product metric `ds² = R²·ds_H² + dh²`.
//!
//! Tilings come from a hyperbolic triangle reflection group (p, q, r) with
//! `1/p + 1/q + 1/r < 1`: three mirror geodesics with unit spacelike
//! normals whose Gram matrix is `⟨n_i, n_j⟩ = −cos(π/m_ij)`. Reflection in a
//! mirror, `x ↦ x − 2⟨x,n⟩n`, is a Lorentz isometry.

use std::f64::consts::PI;

pub type L3 = [f64; 3];

#[inline]
pub fn lorentz(a: L3, b: L3) -> f64 {
    -a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn add(a: L3, b: L3) -> L3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn scale(a: L3, s: f64) -> L3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub const ORIGIN: L3 = [1.0, 0.0, 0.0];

/// Projects a point back onto the upper sheet of the hyperboloid (keeps the
/// spatial part, recomputes x0): bounded repair of rounding drift.
pub fn reproject(p: L3) -> L3 {
    [(1.0 + p[1] * p[1] + p[2] * p[2]).sqrt(), p[1], p[2]]
}

/// Hyperbolic distance on the unit hyperboloid.
pub fn distance(p: L3, q: L3) -> f64 {
    (-lorentz(p, q)).max(1.0).acosh()
}

/// The point at arc length `s` along the geodesic from `p` with unit tangent `v`.
pub fn geodesic(p: L3, v: L3, s: f64) -> L3 {
    add(scale(p, s.cosh()), scale(v, s.sinh()))
}

/// Reflection in the mirror with unit spacelike normal `n`.
pub fn reflect(x: L3, n: L3) -> L3 {
    add(x, scale(n, -2.0 * lorentz(x, n)))
}

/// Distance from `x` to the mirror geodesic with unit normal `n`.
pub fn distance_to_mirror(x: L3, n: L3) -> f64 {
    lorentz(x, n).abs().asinh()
}

/// Lorentz "cross product": orthogonal (in the Lorentz product) to both.
pub fn cross_l(a: L3, b: L3) -> L3 {
    // J·(a × b) with J = diag(−1, 1, 1) makes ⟨cross_l(a,b), a⟩ = 0.
    let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    [-c[0], c[1], c[2]]
}

/// A hyperbolic triangle reflection group with the vertex of angle π/p at
/// the origin (mirrors 1 and 2 through it), angle π/q between mirrors 1 and
/// 3 and π/r between mirrors 2 and 3. Its fundamental domain is
/// `{x : ⟨x, n_i⟩ ≥ 0}`; the walls of the tiling are the images of mirror 3.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriangleGroup {
    pub p: u32,
    pub q: u32,
    pub r: u32,
    pub normals: [L3; 3],
}

/// Most reflections a fold applies (bounded loop; the domain is reached
/// within it for every point the renderer folds).
pub const MAX_FOLDS: u32 = 64;

impl TriangleGroup {
    /// `None` unless 1/p + 1/q + 1/r < 1 (the hyperbolic case).
    pub fn new(p: u32, q: u32, r: u32) -> Option<TriangleGroup> {
        // 1/p + 1/q + 1/r < 1, decided exactly in integers (in floating
        // point the Euclidean triple (2, 3, 6) sums to 0.999…9).
        let (pp, qq, rr) = (p as u64, q as u64, r as u64);
        if p < 2 || q < 2 || r < 2 || qq * rr + pp * rr + pp * qq >= pp * qq * rr {
            return None;
        }
        let (ap, aq, ar) = (PI / p as f64, PI / q as f64, PI / r as f64);
        let n1 = [0.0, 0.0, 1.0];
        let n2 = [0.0, ap.sin(), -ap.cos()];
        let z = -aq.cos();
        let y = (-ar.cos() + z * ap.cos()) / ap.sin();
        let x2 = y * y + z * z - 1.0;
        if x2 <= 0.0 {
            return None;
        }
        let n3 = [-x2.sqrt(), y, z];
        Some(TriangleGroup { p, q, r, normals: [n1, n2, n3] })
    }

    /// The Gram matrix ⟨n_i, n_j⟩.
    pub fn gram(&self) -> [[f64; 3]; 3] {
        std::array::from_fn(|i| std::array::from_fn(|j| lorentz(self.normals[i], self.normals[j])))
    }

    /// The order m_ij of the rotation `R_i R_j`.
    pub fn order(&self, i: usize, j: usize) -> u32 {
        match (i.min(j), i.max(j)) {
            (0, 1) => self.p,
            (0, 2) => self.q,
            (1, 2) => self.r,
            _ => 1,
        }
    }

    /// The triangle's vertices: the origin (angle π/p), mirrors 1∩3 (π/q)
    /// and 2∩3 (π/r).
    pub fn vertices(&self) -> [L3; 3] {
        let v = |a: L3, b: L3| {
            let c = cross_l(a, b);
            let n = (-lorentz(c, c)).sqrt();
            let c = scale(c, 1.0 / n);
            if c[0] < 0.0 {
                scale(c, -1.0)
            } else {
                c
            }
        };
        [ORIGIN, v(self.normals[0], self.normals[2]), v(self.normals[1], self.normals[2])]
    }

    /// Folds `x` into the fundamental domain by reflections. Returns the
    /// folded point, the parity of the reflections applied and their count.
    pub fn fold(&self, mut x: L3) -> (L3, u32, u32) {
        let mut parity = 0;
        let mut count = 0;
        for _ in 0..MAX_FOLDS {
            let mut done = true;
            for n in &self.normals {
                let d = lorentz(x, *n);
                if d < 0.0 {
                    x = add(x, scale(*n, -2.0 * d));
                    parity ^= 1;
                    count += 1;
                    done = false;
                }
            }
            if done {
                break;
            }
            x = reproject(x);
        }
        (x, parity, count)
    }

    /// `true` if `x` is in the closed fundamental domain (within `eps`).
    pub fn in_domain(&self, x: L3, eps: f64) -> bool {
        self.normals.iter().all(|n| lorentz(x, *n) >= -eps)
    }
}

/// The three tilings offered as variants, as (p at the cell centre, q, r).
pub const GROUPS: [(u32, u32, u32); 3] = [(7, 3, 2), (5, 4, 2), (4, 3, 3)];

/// A camera frame on H²: position and two Lorentz-orthonormal tangents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub p: L3,
    pub fwd: L3,
    pub right: L3,
}

impl Frame {
    pub fn origin(heading: f64) -> Frame {
        let (s, c) = heading.sin_cos();
        Frame { p: ORIGIN, fwd: [0.0, c, s], right: [0.0, -s, c] }
    }

    /// Moves `s` (unit-hyperboloid arc length) along the forward geodesic,
    /// parallel-transporting the frame.
    pub fn advance(&mut self, s: f64) {
        let (ch, sh) = (s.cosh(), s.sinh());
        let p = add(scale(self.p, ch), scale(self.fwd, sh));
        let f = add(scale(self.p, sh), scale(self.fwd, ch));
        self.p = p;
        self.fwd = f;
        self.repair();
    }

    /// Turns in the tangent plane.
    pub fn turn(&mut self, a: f64) {
        let (s, c) = a.sin_cos();
        let f = add(scale(self.fwd, c), scale(self.right, s));
        let r = add(scale(self.right, c), scale(self.fwd, -s));
        self.fwd = f;
        self.right = r;
        self.repair();
    }

    /// Re-orthonormalizes against rounding drift (Lorentz Gram–Schmidt).
    pub fn repair(&mut self) {
        let p = scale(self.p, 1.0 / (-lorentz(self.p, self.p)).sqrt());
        let mut f = add(self.fwd, scale(p, lorentz(self.fwd, p)));
        f = scale(f, 1.0 / lorentz(f, f).sqrt());
        let mut r = add(self.right, scale(p, lorentz(self.right, p)));
        r = add(r, scale(f, -lorentz(r, f)));
        r = scale(r, 1.0 / lorentz(r, r).sqrt());
        self.p = p;
        self.fwd = f;
        self.right = r;
    }

    /// Applies an isometry given by a reflection.
    pub fn reflect(&mut self, n: L3) {
        self.p = reflect(self.p, n);
        self.fwd = reflect(self.fwd, n);
        self.right = reflect(self.right, n);
    }

    /// Bounded recentring: moves the frame into the group's fundamental
    /// domain by the same reflections that fold its position. The tiling is
    /// invariant under the group, so the view is unchanged; the returned
    /// parity tells the renderer to swap the two tile colours.
    pub fn recenter(&mut self, g: &TriangleGroup) -> u32 {
        let mut parity = 0;
        for _ in 0..MAX_FOLDS {
            let mut done = true;
            for n in &g.normals {
                if lorentz(self.p, *n) < 0.0 {
                    self.reflect(*n);
                    parity ^= 1;
                    done = false;
                }
            }
            if done {
                break;
            }
        }
        self.repair();
        parity
    }
}

/// Product-metric distance in H²×R for curvature radius `r`.
pub fn product_distance(a: L3, ha: f64, b: L3, hb: f64, r: f64) -> f64 {
    let dh = r * distance(a, b);
    (dh * dh + (ha - hb) * (ha - hb)).sqrt()
}

/// A ray of H²×R: from the frame, direction (right, up, forward) in the
/// camera's local orthonormal basis; returns the point at arc length `s`.
pub fn ray_point(f: &Frame, h0: f64, dir: [f64; 3], s: f64, r: f64) -> (L3, f64) {
    let n = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    let (x, y, z) = (dir[0] / n, dir[1] / n, dir[2] / n);
    let horiz = (x * x + z * z).sqrt();
    if horiz < 1e-12 {
        return (f.p, h0 + s * y.signum());
    }
    let u = scale(add(scale(f.right, x), scale(f.fwd, z)), 1.0 / horiz);
    (geodesic(f.p, u, s * horiz / r), h0 + s * y)
}
