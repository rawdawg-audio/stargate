//! Gyroid Ocean's fields (CPU reference of `shaders/gyroid.wgsl`): three
//! triply periodic level-set surfaces and the helicoid, the bounds that make
//! ray intersection safe, and the camera lines that are provably clear.
//!
//! Fields, in cell coordinates `q = k·p` (period 2π):
//! * **Gyroid**: `f = sin x cos y + sin y cos z + sin z cos x`.
//! * **Schwarz P**: `f = cos x + cos y + cos z`.
//! * **Schwarz D** (the standard nodal approximation):
//!   `f = sin x sin y sin z + sin x cos y cos z + cos x sin y cos z + cos x cos y sin z`
//!   `  = cos(x − y) sin z + sin(x + y) cos z`.
//! * **Helicoid** with pitch 2πa: the surface `(r cos u, r sin u, a u)`, i.e.
//!   the zero set of `F = x sin(z/a) − y cos(z/a)` (`F = r sin(z/a − φ)`),
//!   bounded to `r ≤ R` (a spiral staircase seen from outside).
//!
//! The walls are the solid `|f − c| < t` (level offset `c`, thickness `t`);
//! for the helicoid `|F| < t` and `r < R`.
//! A field value is not a distance, so the march steps by `g / L` with
//! `g = |f − c| − t` and `L` a bound of `|∇f|` along the step:
//! Gyroid `|∂f/∂x| = |cos x cos y − sin x sin z| ≤ √(cos²y + sin²z) ≤ √2`
//! (Cauchy–Schwarz), so `L = √6`; Schwarz D likewise `L = √6`; Schwarz P
//! `L = √3`; the helicoid's `|∇F|² = 1 + r² cos²(z/a − φ)/a² ≤ 1 + r²/a²`
//! grows with the radius, so its bound is taken at the step's farthest
//! radius, and the distance to the bounded helicoid is at least the larger
//! of that bound and the exact distance `r − R` to its cylinder. When a
//! step ends inside the solid, bisection finds the boundary.

use crate::math::{add3, scale3, V3};
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Gyroid,
    SchwarzP,
    SchwarzD,
    Helicoid,
}

pub const FIELDS: [Field; 4] = [Field::Gyroid, Field::SchwarzP, Field::SchwarzD, Field::Helicoid];

/// Helicoid pitch parameter `a` in cell units (one turn every 2πa).
pub const HELIX_A: f64 = 1.0;
/// Radius of the bounded helicoid (cell units).
pub const HELIX_EXTENT: f64 = 3.0;
/// The camera's orbit radius around the helicoid (cell units).
pub const HELIX_RADIUS: f64 = 6.5;
/// Bisection iterations of the root refinement (the kernel uses the same).
pub const BISECTIONS: usize = 8;
/// A ray whose distance bound to the walls falls below
/// `HIT_DIST · (1 + HIT_GROWTH · s)` (cell units, at march distance `s`)
/// has hit. The march never steps further than the bound, so no wall,
/// however thin, is stepped over.
pub const HIT_DIST: f64 = 1e-3;
pub const HIT_GROWTH: f64 = 0.25;

/// The hit tolerance at march distance `s`.
pub fn hit_dist(s: f64) -> f64 {
    HIT_DIST * (1.0 + HIT_GROWTH * s)
}

impl Field {
    pub fn of_variant(v: usize) -> Field {
        FIELDS[v.min(3)]
    }

    pub fn value(self, q: V3) -> f64 {
        let [x, y, z] = q;
        match self {
            Field::Gyroid => x.sin() * y.cos() + y.sin() * z.cos() + z.sin() * x.cos(),
            Field::SchwarzP => x.cos() + y.cos() + z.cos(),
            Field::SchwarzD => (x - y).cos() * z.sin() + (x + y).sin() * z.cos(),
            Field::Helicoid => x * (z / HELIX_A).sin() - y * (z / HELIX_A).cos(),
        }
    }

    /// The analytic gradient.
    pub fn gradient(self, q: V3) -> V3 {
        let [x, y, z] = q;
        match self {
            Field::Gyroid => {
                [x.cos() * y.cos() - z.sin() * x.sin(), -x.sin() * y.sin() + y.cos() * z.cos(), -y.sin() * z.sin() + z.cos() * x.cos()]
            }
            Field::SchwarzP => [-x.sin(), -y.sin(), -z.sin()],
            Field::SchwarzD => {
                let (a, b) = ((x - y).sin() * z.sin(), (x + y).cos() * z.cos());
                [-a + b, a + b, (x - y).cos() * z.cos() - (x + y).sin() * z.sin()]
            }
            Field::Helicoid => {
                let (s, c) = (z / HELIX_A).sin_cos();
                [s, -c, (x * c + y * s) / HELIX_A]
            }
        }
    }

    /// A bound of |∇f| over the ball of radius `reach` around `q`.
    pub fn lipschitz(self, q: V3, reach: f64) -> f64 {
        match self {
            Field::Gyroid | Field::SchwarzD => 6f64.sqrt(),
            Field::SchwarzP => 3f64.sqrt(),
            Field::Helicoid => {
                let r = (q[0] * q[0] + q[1] * q[1]).sqrt() + reach;
                (1.0 + r * r / (HELIX_A * HELIX_A)).sqrt()
            }
        }
    }

    /// The level offset's allowed range (the camera line stays clear and
    /// the surfaces keep their topology).
    pub fn level_range(self) -> (f64, f64) {
        match self {
            Field::Helicoid => (0.0, 0.0),
            _ => (-0.3, 0.9),
        }
    }

    /// The camera line: a point and a unit direction (cell units) along
    /// which `f ≤ −1` everywhere (gyroid, D: `f ≡ −1`; P: `f = cos s − 2`).
    /// Around the helicoid the camera follows [`helix_camera`] instead.
    pub fn clear_line(self) -> (V3, V3) {
        match self {
            Field::Gyroid => ([0.0, -FRAC_PI_2, 0.0], [1.0, 0.0, 0.0]),
            Field::SchwarzP => ([0.0, PI, PI], [1.0, 0.0, 0.0]),
            Field::SchwarzD => ([-FRAC_PI_2, 0.0, 0.0], [1.0 / SQRT_2, -1.0 / SQRT_2, 0.0]),
            Field::Helicoid => ([HELIX_RADIUS, 0.0, 0.0], [0.0, 0.0, 1.0]),
        }
    }

    /// Clearance of the camera path from the walls (cell units): within
    /// this distance of the path no wall exists.
    pub fn line_clearance(self, c: f64, t: f64) -> f64 {
        match self {
            Field::Helicoid => HELIX_RADIUS - HELIX_EXTENT,
            _ => (1.0 + c - t) / self.lipschitz([0.0; 3], 0.0),
        }
    }

    /// A lower bound of the distance from `q` (outside the solid) to the
    /// walls: what one march step may advance.
    pub fn step_bound(self, q: V3, c: f64, t: f64) -> f64 {
        match self {
            Field::Helicoid => {
                let g = self.value(q).abs() - t;
                let guess = g / self.lipschitz(q, 0.0);
                let r = (q[0] * q[0] + q[1] * q[1]).sqrt();
                (g / self.lipschitz(q, guess)).max(r - HELIX_EXTENT)
            }
            _ => (wall(self, q, c, t)) / self.lipschitz(q, 0.0),
        }
    }
}

/// The camera around the helicoid: on the circle of radius
/// [`HELIX_RADIUS`] at angle `psi`, height `z` (cell units).
pub fn helix_camera(psi: f64, z: f64) -> V3 {
    [HELIX_RADIUS * psi.cos(), HELIX_RADIUS * psi.sin(), z]
}

/// The wall function: negative inside the solid (`|f − c| < t`; for the
/// helicoid also `r < R`).
pub fn wall(field: Field, q: V3, c: f64, t: f64) -> f64 {
    let g = (field.value(q) - c).abs() - t;
    match field {
        Field::Helicoid => g.max((q[0] * q[0] + q[1] * q[1]).sqrt() - HELIX_EXTENT),
        _ => g,
    }
}

/// Outcome of a march.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub dist: f64,
    pub steps: usize,
}

/// The kernel's march (cell units): each step is the distance bound
/// [`Field::step_bound`]; the ray has hit once that bound is below
/// [`hit_dist`]. A sample found inside the solid (possible only through
/// rounding) is refined by bisection against the previous one. `max_steps`
/// and `max_dist` bound the work. One bound evaluation per iteration, as in
/// the kernel.
pub fn march(field: Field, ro: V3, rd: V3, c: f64, t: f64, max_steps: usize, max_dist: f64) -> Option<Hit> {
    let mut s = 0.0;
    let mut prev = 0.0;
    for i in 0..max_steps {
        let p = add3(ro, scale3(rd, s));
        if wall(field, p, c, t) < 0.0 {
            if i == 0 {
                return Some(Hit { dist: 0.0, steps: 0 });
            }
            let (mut lo, mut hi) = (prev, s);
            for _ in 0..BISECTIONS {
                let mid = 0.5 * (lo + hi);
                if wall(field, add3(ro, scale3(rd, mid)), c, t) < 0.0 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            return Some(Hit { dist: hi, steps: i });
        }
        let bound = field.step_bound(p, c, t);
        if bound < hit_dist(s) {
            return Some(Hit { dist: s, steps: i });
        }
        prev = s;
        s += bound;
        if s > max_dist {
            return None;
        }
    }
    None
}

/// Brute-force reference: the first sample along the ray inside the solid
/// at spacing `ds` (for tests).
pub fn first_inside(field: Field, ro: V3, rd: V3, c: f64, t: f64, ds: f64, max_dist: f64) -> Option<f64> {
    let n = (max_dist / ds) as usize;
    (0..=n).map(|i| i as f64 * ds).find(|&s| wall(field, add3(ro, scale3(rd, s)), c, t) < 0.0)
}
