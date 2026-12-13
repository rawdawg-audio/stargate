//! Curvature Well (CPU reference of `shaders/curvature_well.wgsl`): artistic,
//! spacetime-*inspired* lensing — not Schwarzschild or Kerr relativity and
//! not a real wormhole.
//!
//! Declared law: rays are bent by a softened point-mass field
//! `a(r) = −2k · r / (|r|² + r_c²)^{3/2}` (per lens), integrated with
//! velocity-Verlet steps and renormalised speed. In the straight-line (Born)
//! approximation this deflects a ray of impact parameter `b` by
//! `α(b) = 4k·b / (b² + r_c²)`, i.e. `θE²/b`-like away from the core
//! (with `θE² = 4k/D` for a lens at distance `D` and a source at infinity),
//! and smoothly to zero at `b = 0` — nothing divides by zero. Rays that come
//! within the `horizon` radius of a lens are absorbed (an impact-parameter
//! cutoff, drawn as a shadow).
//!
//! The "throat" variant glues two flat copies of space along a sphere of
//! radius `throat` (a thin-shell gluing): a ray reaching the sphere continues
//! on the other copy, reflected about the sphere's tangent plane so it moves
//! outward there, and sees the other copy's sky.

use crate::math::{add3, dot3, len3, norm3, scale3, sub3, V3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    /// Up to two point lenses: (position, strength k); k = 0 is absent.
    pub masses: [(V3, f64); 2],
    /// Core softening r_c.
    pub core: f64,
    /// Absorption radius (0: none).
    pub horizon: f64,
    /// Throat sphere radius about the origin (0: none).
    pub throat: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub dir: V3,
    /// Which copy of space the ray ended in (throat variant).
    pub side: u8,
    pub absorbed: bool,
    pub escaped: bool,
    pub steps: usize,
    pub crossings: u32,
}

/// Step bounds of the integrator (world units).
pub const H_MIN: f64 = 0.02;
pub const H_MAX: f64 = 1.0;
/// A ray this far from the origin, moving outward, has escaped.
pub const FAR: f64 = 40.0;
/// Step length relative to the distance to the nearest lens (the kernel's;
/// the deflection is within about 1.5 % of the converged value).
pub const STEP_FACTOR: f64 = 0.3;

impl Lens {
    pub fn accel(&self, p: V3) -> V3 {
        let mut a = [0.0; 3];
        for (c, k) in self.masses {
            if k == 0.0 {
                continue;
            }
            let d = sub3(p, c);
            let s = dot3(d, d) + self.core * self.core;
            a = add3(a, scale3(d, -2.0 * k / (s * s.sqrt())));
        }
        a
    }

    fn nearest(&self, p: V3) -> f64 {
        self.masses.iter().filter(|m| m.1 != 0.0).map(|m| len3(sub3(p, m.0))).fold(f64::MAX, f64::min)
    }

    /// The Born-approximation deflection of a single lens at impact
    /// parameter `b`: the declared law.
    pub fn born_deflection(k: f64, core: f64, b: f64) -> f64 {
        4.0 * k * b / (b * b + core * core)
    }

    /// Integrates a ray from `ro` along unit `rd` for at most `max_steps`,
    /// with the kernel's step factor.
    pub fn trace(&self, ro: V3, rd: V3, max_steps: usize) -> Trace {
        self.trace_with(ro, rd, max_steps, STEP_FACTOR)
    }

    /// [`Lens::trace`] with another step factor (convergence tests).
    pub fn trace_with(&self, ro: V3, rd: V3, max_steps: usize, factor: f64) -> Trace {
        self.trace_from(ro, rd, max_steps, factor, 0)
    }

    /// [`Lens::trace_with`] from a camera on copy `side` of the throat
    /// variant (the eye has passed through the throat).
    pub fn trace_from(&self, ro: V3, rd: V3, max_steps: usize, factor: f64, side: u8) -> Trace {
        let mut p = ro;
        let mut v = norm3(rd);
        let mut side = side;
        let mut crossings = 0;
        let mut a = self.accel(p);
        for i in 0..max_steps {
            let r = self.nearest(p);
            if self.horizon > 0.0 && r < self.horizon {
                return Trace { dir: v, side, absorbed: true, escaped: false, steps: i, crossings };
            }
            let pr = len3(p);
            if pr > FAR && dot3(p, v) > 0.0 {
                return Trace { dir: v, side, absorbed: false, escaped: true, steps: i, crossings };
            }
            let h = (factor * r.min(if self.throat > 0.0 { (pr - self.throat).abs().max(0.05) } else { f64::MAX }))
                .clamp(H_MIN.min(factor), H_MAX);
            // Velocity Verlet, speed renormalised (light: direction only).
            let vh = add3(v, scale3(a, 0.5 * h));
            let np = add3(p, scale3(vh, h));
            if self.throat > 0.0 && len3(np) < self.throat && pr >= self.throat {
                // Reached the throat: continue on the other copy, reflected
                // about the tangent plane (outward there).
                let n = norm3(p);
                v = norm3(sub3(v, scale3(n, 2.0 * dot3(v, n))));
                side ^= 1;
                crossings += 1;
                continue;
            }
            p = np;
            a = self.accel(p);
            v = norm3(add3(vh, scale3(a, 0.5 * h)));
        }
        Trace { dir: v, side, absorbed: false, escaped: false, steps: max_steps, crossings }
    }
}

/// Angle between two unit vectors.
pub fn angle(a: V3, b: V3) -> f64 {
    dot3(norm3(a), norm3(b)).clamp(-1.0, 1.0).acos()
}
