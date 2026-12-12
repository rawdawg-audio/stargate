//! Engine 0 — Slit Gate (procedural slit-scan optics). Kernel:
//! `shaders/slit_gate.wgsl`.
//!
//! CPU state: the travel position along the planes (wrapped by the
//! artwork's 64-unit period, so it never grows), the slit rotation, the
//! seven ribbon centres drifting slowly from seeded starting points, the
//! breathing radius and the ripple phase.

use super::{Engine, QualityLimits, SeedRng};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;

/// Period of the planes' artwork along the travel axis.
pub const ART_PERIOD: f64 = 64.0;
/// Travel speed in plane units per second at `travel = 1`.
pub const TRAVEL_SPEED: f64 = 9.0;

#[derive(Clone, Debug)]
pub struct SlitGate {
    variant: usize,
    travel: f64,
    rotation: f64,
    ribbon_phase: [f64; 7],
    ribbon_rate: [f64; 7],
    drift: f64,
    ripple_phase: f64,
    horizon_phase: f64,
}

impl SlitGate {
    pub fn new(variant: usize, seed: u32) -> SlitGate {
        let mut rng = SeedRng::new(seed, 0);
        SlitGate {
            variant,
            travel: rng.range(0.0, ART_PERIOD),
            rotation: rng.range(0.0, std::f64::consts::TAU),
            ribbon_phase: std::array::from_fn(|_| rng.unit()),
            ribbon_rate: std::array::from_fn(|_| rng.range(-0.012, 0.012)),
            drift: 0.0,
            ripple_phase: 0.0,
            horizon_phase: rng.range(0.0, 10.0),
        }
    }

    /// Current travel position (for tests).
    pub fn travel(&self) -> f64 {
        self.travel
    }

    /// Ribbon centre `b` in [0, 1).
    pub fn ribbon(&self, b: usize) -> f64 {
        // Spread the seven ribbons around the planes, then let them drift.
        (b as f64 / 7.0 + 0.11 * self.ribbon_phase[b] + self.drift * self.ribbon_rate[b] * 40.0).rem_euclid(1.0)
    }
}

impl Engine for SlitGate {
    fn scene(&self) -> SceneId {
        SceneId::SlitGate
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        let dt = vs.dt;
        // Bass (through the Travel destination) and the travel control move
        // the camera; a minimum drift keeps silence alive.
        let speed = TRAVEL_SPEED * c.travel + 0.25 * c.motion * c.travel.signum();
        self.travel = (self.travel + speed * dt).rem_euclid(ART_PERIOD);
        let rot_rate = if self.variant == 0 { 0.05 } else { 0.0 };
        self.rotation = (self.rotation + rot_rate * c.motion * dt).rem_euclid(std::f64::consts::TAU);
        self.drift += c.motion * dt;
        if self.drift > 1.0e4 {
            self.drift -= 1.0e4;
        }
        self.ripple_phase = (self.ripple_phase + dt * (0.6 + 0.6 * c.motion)).rem_euclid(1.0);
        self.horizon_phase = (self.horizon_phase + dt * 0.3 * c.motion).rem_euclid(std::f64::consts::TAU * 8.0);
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        // Scale is the plane spacing: the bass breathes the gate open.
        let radius = 0.35 * c.scale.clamp(0.25, 8.0);
        u.extra[0] = [self.travel as f32, self.rotation as f32, radius as f32, self.ripple_phase as f32];
        u.extra[1] = [self.ribbon(0) as f32, self.ribbon(1) as f32, self.ribbon(2) as f32, self.ribbon(3) as f32];
        u.extra[2] = [self.ribbon(4) as f32, self.ribbon(5) as f32, self.ribbon(6) as f32, 0.0];
        let streak = 0.4 + 3.0 * c.travel.abs();
        u.extra[3] = [streak as f32, self.horizon_phase as f32, self.drift as f32 % 1000.0, 0.0];
    }
}
