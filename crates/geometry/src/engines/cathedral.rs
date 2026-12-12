//! Engine 3 — Mandelbox / IFS Cathedral (`shaders/ifs_cathedral.wgsl`,
//! CPU references `fractal::mandelbox_de`, `fractal::menger_de`): box fold +
//! sphere fold + scale and translation (Mandelbox, scale −1.5 or +2) or the
//! Menger sponge IFS, at most 12 iterations, sphere-traced through a
//! conservative distance estimate. The camera flies a closed loop through
//! the interior that the CPU reference keeps clear of the surface; the
//! Menger variant follows its central corridor (period 2, wrapped).

use super::bulb::hysteresis;
use super::{look_at, set_camera, Engine, QualityLimits, SeedRng};
use crate::fractal::{mandelbox_de, BoxParams};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// The kernel's fixed iteration bound (TDD: depth ≤ 12).
pub const MAX_DEPTH: u32 = 12;

pub fn box_params(variant: usize, symmetry: f64, deformation: f64, scale: f64) -> BoxParams {
    let s = if variant == 1 { 2.0 } else { -1.5 };
    let s = s * (1.0 + 0.04 * scale.clamp(0.25, 8.0).log2() / 3.0);
    BoxParams { scale: s, fold_limit: 0.85 + 0.3 * symmetry, min_radius: 0.25 + 0.4 * deformation, fixed_radius: 1.0 }
}

#[derive(Clone, Debug)]
pub struct Cathedral {
    variant: usize,
    angle: f64,
    radius: f64,
    height: f64,
    bob: f64,
    corridor: f64,
    iters: u32,
}

/// The loop radius whose worst clearance (minimum distance estimate along
/// the loop) is largest, among candidates (CPU, at creation).
pub fn clear_loop(b: &BoxParams, height: f64, iters: u32) -> f64 {
    let mut best = (0.6, f64::NEG_INFINITY);
    for k in 0..28 {
        let r = 0.3 + 2.4 * k as f64 / 27.0;
        let mut worst = f64::INFINITY;
        for j in 0..48 {
            let a = TAU * j as f64 / 48.0;
            worst = worst.min(mandelbox_de([r * a.cos(), height, r * a.sin()], b, iters));
        }
        if worst > best.1 {
            best = (r, worst);
        }
    }
    best.0
}

impl Cathedral {
    pub fn new(variant: usize, seed: u32) -> Cathedral {
        let mut rng = SeedRng::new(seed, 3);
        let height = rng.range(-0.4, 0.4);
        let b = box_params(variant, 0.5, 0.2, 1.0);
        let radius = if variant == 0 { clear_loop(&b, height, 8) } else { 0.0 };
        Cathedral { variant, angle: rng.range(0.0, TAU), radius, height, bob: 0.0, corridor: rng.range(0.0, 2.0), iters: 0 }
    }

    pub fn loop_radius(&self) -> f64 {
        self.radius
    }
}

impl Engine for Cathedral {
    fn scene(&self) -> SceneId {
        SceneId::IfsCathedral
    }

    fn advance(&mut self, vs: &VisualState, limits: &QualityLimits) {
        let c = &vs.controls;
        let dt = vs.dt;
        let speed = 0.05 * c.travel + 0.01 * c.motion * c.travel.signum();
        self.angle = (self.angle + dt * speed).rem_euclid(TAU);
        self.corridor = (self.corridor + dt * 0.25 * c.travel).rem_euclid(2.0);
        self.bob = (self.bob + dt * 0.1 * c.motion).rem_euclid(TAU);
        let cap = limits.max_iterations.clamp(4, MAX_DEPTH);
        let target = 4.0 + (cap as f64 - 4.0) * c.detail.clamp(0.0, 1.0);
        self.iters = if self.iters == 0 { target.round() as u32 } else { hysteresis(self.iters, target) }.clamp(3, cap);
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let (eye, target) = if self.variant == 1 {
            // Citadel (scale +2): its bounding box is 6 units wide, so the
            // camera orbits outside at 9–11 units.
            let r = 10.0 + 1.0 * self.bob.sin();
            ([r * self.angle.cos(), 2.5 + 1.5 * (self.bob * 0.6).sin(), r * self.angle.sin()], [0.0, 0.0, 0.0])
        } else if self.variant == 2 {
            // Menger: the central corridor along z, wrapped by its period 2.
            let z = self.corridor;
            ([0.0, 0.05 * self.bob.sin(), z], [0.12 * (self.bob * 0.7).sin(), 0.0, z + 1.0])
        } else {
            let a = self.angle;
            let r = self.radius;
            let h = self.height + 0.05 * self.bob.sin();
            let ahead = a + 0.35 * c.travel.signum().max(0.0) + 0.35 * if c.travel < 0.0 { -1.0 } else { 0.0 };
            ([r * a.cos(), h, r * a.sin()], [r * (ahead + 0.3).cos(), h - 0.05, r * (ahead + 0.3).sin()])
        };
        let yawed = [target[0] + 0.6 * vs.view[0], target[1] + 0.6 * vs.view[1], target[2]];
        let (eye, frame) = look_at(eye, yawed, 0.3 * c.view_roll);
        set_camera(u, eye, &frame);
        let b = box_params(self.variant, c.symmetry, c.deformation, c.scale);
        u.extra[0] = [b.scale as f32, b.fold_limit as f32, b.min_radius as f32, b.fixed_radius as f32];
        let eps = 0.0012 * (1.6 - c.detail);
        u.extra[1] = [self.iters as f32, limits.max_steps as f32, eps as f32, c.density as f32];
    }
}
