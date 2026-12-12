//! Engine 2 — Mandelbulb (`shaders/mandelbulb.wgsl`, CPU reference
//! `fractal::mandelbulb_de`): the spherical-power recurrence with integer
//! power 2–10 chosen by the variant, rendered by sphere tracing its
//! derivative distance *estimate* with a conservative step factor.
//! Iterations follow the Detail control with hysteresis (never above the
//! tier cap); the camera orbits slowly and approaches with Travel.

use super::{look_at, orbit, set_camera, Engine, QualityLimits, SeedRng};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// Powers of the variants, in variant order.
pub const POWERS: [f64; 9] = [8.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 9.0, 10.0];

/// Sphere-tracing step factor for power `n`: the derivative estimate is
/// less reliable at low powers, so they step more cautiously (checked
/// against brute-force membership in `sg05_fractals`).
pub fn step_factor(n: f64) -> f64 {
    if n <= 2.5 {
        0.6
    } else if n <= 4.5 {
        0.75
    } else {
        0.9
    }
}

/// Applies hysteresis to an integer iteration count: it changes only when
/// the continuous target is more than 0.75 away.
pub fn hysteresis(current: u32, target: f64) -> u32 {
    if (target - current as f64).abs() > 0.75 {
        target.round().max(1.0) as u32
    } else {
        current
    }
}

#[derive(Clone, Debug)]
pub struct Bulb {
    power: f64,
    yaw: f64,
    pitch_phase: f64,
    approach: f64,
    iters: u32,
}

impl Bulb {
    pub fn new(variant: usize, seed: u32) -> Bulb {
        let mut rng = SeedRng::new(seed, 2);
        Bulb {
            power: POWERS[variant.min(POWERS.len() - 1)],
            yaw: rng.range(0.0, TAU),
            pitch_phase: rng.range(0.0, TAU),
            approach: 0.0,
            iters: 0,
        }
    }

    pub fn power(&self) -> f64 {
        self.power
    }

    pub fn iterations(&self) -> u32 {
        self.iters
    }
}

impl Engine for Bulb {
    fn scene(&self) -> SceneId {
        SceneId::Mandelbulb
    }

    fn advance(&mut self, vs: &VisualState, limits: &QualityLimits) {
        let c = &vs.controls;
        let dt = vs.dt;
        self.yaw = (self.yaw + dt * (0.06 * c.motion + 0.15 * c.view_roll)).rem_euclid(TAU);
        self.pitch_phase = (self.pitch_phase + dt * 0.023 * c.motion).rem_euclid(TAU);
        // Travel approaches (bounded): the distance oscillates in [2.1, 3.4].
        self.approach = (self.approach + dt * 0.08 * c.travel).rem_euclid(TAU);
        let cap = limits.max_iterations.max(4);
        let target = 4.0 + (cap as f64 - 4.0) * c.detail.clamp(0.0, 1.0);
        self.iters = if self.iters == 0 { target.round() as u32 } else { hysteresis(self.iters, target) }.clamp(2, cap);
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let dist = 2.75 + 0.65 * self.approach.sin();
        let pitch = 0.35 * self.pitch_phase.sin() + vs.view[1];
        let eye = orbit([0.0, 0.0, 0.0], dist, self.yaw + vs.view[0], pitch);
        let (eye, frame) = look_at(eye, [0.0, 0.0, 0.0], 0.0);
        set_camera(u, eye, &frame);
        let twist = 0.6 * c.deformation;
        let field_scale = c.scale.clamp(0.25, 8.0).powf(0.25);
        u.extra[0] = [self.power as f32, self.iters as f32, twist as f32, field_scale as f32];
        let eps = 0.0025 * (1.6 - c.detail);
        u.extra[1] = [eps as f32, limits.max_steps as f32, c.symmetry as f32, c.density as f32];
        u.extra[2] = [step_factor(self.power) as f32, 0.0, 0.0, 0.0];
    }
}
