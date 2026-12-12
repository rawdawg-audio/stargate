//! Engine 1 — Julia Abyss: filled Julia sets of `z ← z² + c`
//! (`shaders/julia_abyss.wgsl`, CPU reference `fractal::julia`).
//!
//! `c` travels slowly along a path just outside/inside the main cardioid's
//! boundary (where Julia sets are most intricate); its radius is the Scale
//! control, a bounded perturbation the Deformation control. The view drifts
//! toward a boundary point of the set computed on the CPU and zooms by at
//! most ×32 beyond the Zoom control, which keeps 32-bit floats precise
//! (pixel spacing stays above ~1e-5). The tunnel variant is a log-polar
//! projection of the same set.

use super::{Engine, QualityLimits, SeedRng};
use crate::fractal;
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// Iteration cap of this engine: twice the tier's ray-step budget, never
/// more than the kernel's hard bound.
pub fn iteration_cap(limits: &QualityLimits, detail: f64) -> u32 {
    let cap = (limits.max_steps * 2).min(JULIA_HARD_CAP);
    ((cap as f64) * (0.4 + 0.6 * detail.clamp(0.0, 1.0))).round().max(16.0) as u32
}

/// The kernel's fixed loop bound.
pub const JULIA_HARD_CAP: u32 = 320;
/// Largest extra zoom of the drift.
pub const MAX_DRIFT_ZOOM: f64 = 32.0;

#[derive(Clone, Debug)]
pub struct Julia {
    variant: usize,
    theta: f64,
    perturb_phase: f64,
    drift_phase: f64,
    psi: f64,
    center: [f64; 2],
    rotation: f64,
    tunnel: f64,
}

impl Julia {
    pub fn new(variant: usize, seed: u32) -> Julia {
        let mut rng = SeedRng::new(seed, 1);
        Julia {
            variant,
            theta: rng.range(0.0, TAU),
            perturb_phase: rng.range(0.0, TAU),
            drift_phase: 0.0,
            psi: rng.range(0.0, TAU),
            center: [0.0, 0.0],
            rotation: rng.range(0.0, TAU),
            tunnel: 0.0,
        }
    }

    /// The current `c` for controls `scale` and `deformation`.
    pub fn c(&self, scale: f64, deformation: f64) -> [f64; 2] {
        let rho = 1.0 + 0.03 * scale.clamp(0.25, 8.0).log2() / 3.0;
        let base = fractal::cardioid_c(self.theta, rho);
        let (s, c) = self.perturb_phase.sin_cos();
        [base[0] + 0.04 * deformation * c, base[1] + 0.04 * deformation * s]
    }

    pub fn drift_zoom(&self) -> f64 {
        2f64.powf(2.5 * (1.0 - self.drift_phase.cos()))
    }
}

impl Engine for Julia {
    fn scene(&self) -> SceneId {
        SceneId::JuliaAbyss
    }

    fn advance(&mut self, vs: &VisualState, limits: &QualityLimits) {
        let c = &vs.controls;
        let dt = vs.dt;
        self.theta = (self.theta + dt * c.motion * 0.035).rem_euclid(TAU);
        self.perturb_phase = (self.perturb_phase + dt * (0.2 + 0.6 * c.motion)).rem_euclid(TAU);
        self.drift_phase = (self.drift_phase + dt * 0.04 * c.motion.max(0.05) * (1.0 + c.travel.abs())).rem_euclid(TAU);
        self.rotation = (self.rotation + dt * 0.03 * c.motion + dt * 0.2 * c.view_roll).rem_euclid(TAU);
        self.psi = (self.psi + dt * 0.01 * c.motion).rem_euclid(TAU);
        self.tunnel = (self.tunnel + dt * 0.25 * c.travel).rem_euclid(TAU);
        if vs.dt > 0.0 || self.center == [0.0, 0.0] {
            let target = fractal::julia_boundary_point(self.c(c.scale, c.deformation), self.psi, iteration_cap(limits, c.detail).min(160));
            // Follow the boundary point smoothly (no camera cuts).
            let a = if self.center == [0.0, 0.0] { 1.0 } else { 1.0 - (-vs.dt / 2.0).exp() };
            self.center[0] += a * (target[0] - self.center[0]);
            self.center[1] += a * (target[1] - self.center[1]);
        }
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let jc = self.c(c.scale, c.deformation);
        let zoom = c.zoom.clamp(0.25, 4.0) * self.drift_zoom();
        // Drift toward the boundary point as the zoom grows.
        let pull = 1.0 - 1.0 / self.drift_zoom();
        u.extra[0] = [jc[0] as f32, jc[1] as f32, zoom as f32, self.rotation as f32];
        // Tunnel scroll along log|z|: bounded back-and-forth, never wrapped.
        let scroll = 0.7 * self.tunnel.sin();
        u.extra[1] =
            [(self.center[0] * pull) as f32, (self.center[1] * pull) as f32, iteration_cap(limits, c.detail) as f32, scroll as f32];
        u.extra[2] = [c.symmetry as f32, c.density as f32, (limits.max_iterations >= 12) as u8 as f32, 0.0];
        u.extra[3] = [self.center[0] as f32, self.center[1] as f32, 0.0, 0.0];
        let _ = self.variant;
    }
}
