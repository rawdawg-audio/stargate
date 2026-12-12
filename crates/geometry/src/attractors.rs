//! The four strange attractors of Chaotic Attractor, with the equations and
//! constants the engine integrates (TDD §3: documented before use).
//!
//! * **Lorenz** (1963): `ẋ = σ(y − x)`, `ẏ = x(ρ − z) − y`, `ż = xy − βz`;
//!   σ = 10, β = 8/3; ρ varied (classic 28).
//! * **Rössler** (1976): `ẋ = −y − z`, `ẏ = x + ay`, `ż = b + z(x − c)`;
//!   a = b = 0.2; c varied (classic 5.7).
//! * **Aizawa**: `ẋ = (z − b)x − dy`, `ẏ = dx + (z − b)y`,
//!   `ż = c + az − z³/3 − (x² + y²)(1 + ez) + fzx³`;
//!   b = 0.7, c = 0.6, d = 3.5, e = 0.25, f = 0.1; a varied (classic 0.95).
//! * **Thomas** (1999): `ẋ = sin y − bx`, `ẏ = sin z − by`, `ż = sin x − bz`;
//!   b varied. Dissipative for b > 0 and confined to |x|, |y|, |z| ≤ 1/b.
//!
//! The varied parameter moves only through [`System::chaotic_intervals`]:
//! intervals where the largest Lyapunov exponent was measured positive on a
//! fine grid (two-trajectory renormalisation, RK4 at the engine's step;
//! re-measured by `crates/geometry/tests/sg08_attractors.rs`). The chaotic
//! sets have periodic windows — Rössler below c = 5.55 and near 6.0 and 6.65, Aizawa below
//! a = 0.948 and at 0.963–0.976, and Thomas at its often quoted b = 0.19 —
//! where the orbit settles on a limit cycle; the intervals avoid them. For
//! Thomas the robust chaos is the small-b "labyrinth" regime.
//!
//! Each system is integrated with classical fixed-step RK4 at its own step
//! `h`.

use crate::math::{add3, len3, scale3, sub3, V3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Lorenz,
    Rossler,
    Aizawa,
    Thomas,
}

pub const SYSTEMS: [System; 4] = [System::Lorenz, System::Rossler, System::Aizawa, System::Thomas];

impl System {
    pub fn of_variant(v: usize) -> System {
        SYSTEMS[v.min(3)]
    }

    /// Where the varied parameter may go: measured chaotic intervals, in
    /// increasing order.
    pub fn chaotic_intervals(self) -> &'static [(f64, f64)] {
        match self {
            System::Lorenz => &[(24.8, 34.0)],
            System::Rossler => &[(5.6, 5.95), (6.05, 6.62)],
            System::Aizawa => &[(0.949, 0.962), (0.978, 0.995)],
            System::Thomas => &[(0.035, 0.075), (0.196, 0.199)],
        }
    }

    /// Lowest and highest value the parameter takes.
    pub fn param_range(self) -> (f64, f64) {
        let iv = self.chaotic_intervals();
        (iv[0].0, iv[iv.len() - 1].1)
    }

    /// The parameter at `t` ∈ [0, 1] of the intervals' total length (the
    /// gaps between them are skipped).
    pub fn param_at(self, t: f64) -> f64 {
        let iv = self.chaotic_intervals();
        let total: f64 = iv.iter().map(|(a, b)| b - a).sum();
        let mut m = t.clamp(0.0, 1.0) * total;
        for &(a, b) in iv {
            if m <= b - a {
                return a + m;
            }
            m -= b - a;
        }
        iv[iv.len() - 1].1
    }

    /// The parameter for the Scale control (0.25 … 8, logarithmic): its
    /// position along the chaotic intervals (the default 1 sits at 40 %).
    pub fn param_for_scale(self, scale: f64) -> f64 {
        self.param_at((scale.clamp(0.25, 8.0) / 0.25).ln() / 32f64.ln())
    }

    pub fn deriv(self, p: f64, v: V3) -> V3 {
        let [x, y, z] = v;
        match self {
            System::Lorenz => {
                let (sigma, beta) = (10.0, 8.0 / 3.0);
                [sigma * (y - x), x * (p - z) - y, x * y - beta * z]
            }
            System::Rossler => {
                let (a, b) = (0.2, 0.2);
                [-y - z, x + a * y, b + z * (x - p)]
            }
            System::Aizawa => {
                let (a, b, c, d, e, f) = (p, 0.7, 0.6, 3.5, 0.25, 0.1);
                [
                    (z - b) * x - d * y,
                    d * x + (z - b) * y,
                    c + a * z - z * z * z / 3.0 - (x * x + y * y) * (1.0 + e * z) + f * z * x * x * x,
                ]
            }
            System::Thomas => [y.sin() - p * x, z.sin() - p * y, x.sin() - p * z],
        }
    }

    /// The fixed RK4 step (system time units).
    pub fn step(self) -> f64 {
        match self {
            System::Lorenz => 0.004,
            System::Rossler => 0.02,
            System::Aizawa => 0.01,
            System::Thomas => 0.1,
        }
    }

    /// Roughly one turn around the attractor, in system time: the engine's
    /// speed control is expressed in turns per second.
    pub fn turn_time(self) -> f64 {
        match self {
            System::Lorenz => 0.75,
            System::Rossler => 6.0,
            System::Aizawa => 1.8,
            System::Thomas => 8.0,
        }
    }

    /// A standard initial condition (before the transient).
    pub fn start(self) -> V3 {
        match self {
            System::Lorenz => [1.0, 1.0, 1.0],
            System::Rossler => [1.0, 1.0, 0.0],
            System::Aizawa => [0.1, 0.0, 0.0],
            System::Thomas => [0.1, 0.0, 0.0],
        }
    }

    /// A point near the middle of the attractor (system units).
    pub fn middle(self, p: f64) -> V3 {
        match self {
            System::Lorenz => [0.0, 0.0, p - 3.5],
            System::Rossler => [1.0, -1.5, 2.0 * p],
            System::Aizawa => [0.0, 0.0, 0.7],
            System::Thomas => [0.0; 3],
        }
    }

    /// A state this far from [`System::middle`] (system units) has escaped
    /// and is reset: well outside every orbit of the safe range (measured
    /// extents: Lorenz ≤ 35, Rössler ≤ 45, Aizawa ≤ 2, Thomas ≤ 8).
    pub fn escape_radius(self) -> f64 {
        match self {
            System::Lorenz => 120.0,
            System::Rossler => 150.0,
            System::Aizawa => 12.0,
            System::Thomas => 40.0,
        }
    }

    pub fn escaped(self, p: f64, v: V3) -> bool {
        !(v.iter().all(|x| x.is_finite()) && len3(sub3(v, self.middle(p))) < self.escape_radius())
    }
}

/// One classical RK4 step.
pub fn rk4(s: System, p: f64, v: V3, h: f64) -> V3 {
    let k1 = s.deriv(p, v);
    let k2 = s.deriv(p, add3(v, scale3(k1, 0.5 * h)));
    let k3 = s.deriv(p, add3(v, scale3(k2, 0.5 * h)));
    let k4 = s.deriv(p, add3(v, scale3(k3, h)));
    add3(v, scale3(add3(add3(k1, scale3(k2, 2.0)), add3(scale3(k3, 2.0), k4)), h / 6.0))
}

/// `n` RK4 steps of size `h`.
pub fn integrate(s: System, p: f64, mut v: V3, h: f64, n: usize) -> V3 {
    for _ in 0..n {
        v = rk4(s, p, v, h);
    }
    v
}
