//! Engine 10 — Gyroid Ocean (`shaders/gyroid.wgsl`, CPU reference
//! `crate::periodic`): the walls `|f − c| < t` of the gyroid, Schwarz P and
//! Schwarz D level sets and a thickened helicoid, intersected with
//! Lipschitz-bounded steps and bisection. The camera flies along a line on
//! which `f ≤ −1` (or the helicoid's middle helix), so it never enters a
//! wall: the clearance is a proven bound, not a hope.

use super::{look_at_up, set_camera, Engine, QualityLimits, SeedRng};
use crate::math::{add3, scale3, V3};
use crate::periodic::{helix_camera, Field, HELIX_A, HELIX_EXTENT, HIT_DIST, HIT_GROWTH};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::{PI, SQRT_2, TAU};

/// March distance bound (cell units).
pub const MAX_DIST: f64 = 60.0;

#[derive(Clone, Debug)]
pub struct GyroidOcean {
    field: Field,
    /// Position along the camera line (cell units), wrapped by its period.
    s: f64,
    phase: f64,
    sway: f64,
    orbit: f64,
}

/// Cell period (world units) for the scale control.
pub fn cell_period(scale: f64) -> f64 {
    5.0 * scale.clamp(0.25, 8.0).sqrt()
}

/// Level offset `c` for the symmetry control and the breathing phase.
pub fn level(field: Field, symmetry: f64, deformation: f64, phase: f64) -> f64 {
    let (lo, hi) = field.level_range();
    let base = lo + (hi - lo) * symmetry.clamp(0.0, 1.0) * 0.85;
    (base + 0.12 * deformation.clamp(0.0, 1.0) * phase.sin()).clamp(lo, hi)
}

/// Wall half-thickness `t` (field units) for the density control.
pub fn thickness(density: f64) -> f64 {
    0.05 + 0.35 * density.clamp(0.0, 1.0)
}

/// Ray steps for the detail control within the tier's cap.
pub fn steps(limits: &QualityLimits, detail: f64) -> u32 {
    let cap = limits.max_steps.max(32);
    (32.0 + (cap - 32) as f64 * detail.clamp(0.0, 1.0)).round() as u32
}

impl GyroidOcean {
    pub fn new(variant: usize, seed: u32) -> GyroidOcean {
        let field = Field::of_variant(variant);
        let mut rng = SeedRng::new(seed, 10);
        GyroidOcean {
            field,
            s: rng.range(0.0, line_period(field)),
            phase: rng.range(0.0, TAU),
            sway: rng.range(0.0, TAU),
            orbit: rng.range(0.0, TAU),
        }
    }

    pub fn field(&self) -> Field {
        self.field
    }

    /// The eye and forward direction in cell units.
    pub fn pose(&self) -> (V3, V3) {
        match self.field {
            Field::Helicoid => {
                // Outside the staircase, rising with it and orbiting slowly,
                // looking at its axis a little above the eye.
                let p = helix_camera(self.orbit, self.s);
                (p, crate::math::norm3([-p[0], -p[1], 1.2]))
            }
            f => {
                let (o, d) = f.clear_line();
                (add3(o, scale3(d, self.s)), d)
            }
        }
    }
}

/// The camera line repeats after this distance (cell units).
pub fn line_period(field: Field) -> f64 {
    match field {
        Field::Gyroid | Field::SchwarzP => TAU,
        Field::SchwarzD => PI * SQRT_2,
        Field::Helicoid => TAU * HELIX_A,
    }
}

impl Engine for GyroidOcean {
    fn scene(&self) -> SceneId {
        SceneId::GyroidOcean
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        self.s = (self.s + vs.dt * 1.1 * c.travel).rem_euclid(line_period(self.field));
        self.phase = (self.phase + vs.dt * (0.15 + 0.6 * c.deformation)).rem_euclid(TAU);
        self.sway = (self.sway + vs.dt * (0.05 + 0.15 * c.motion)).rem_euclid(TAU);
        self.orbit = (self.orbit + vs.dt * (0.03 + 0.12 * c.motion)).rem_euclid(TAU);
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let ctl = &vs.controls;
        let k = TAU / cell_period(ctl.scale);
        let (eye_q, fwd) = self.pose();
        // Look along the line, swaying gently (rotation only: the eye stays
        // on the clear line).
        let yaw = 0.22 * self.sway.sin() + vs.view[0];
        let pitch = 0.15 * (0.7 * self.sway).cos() + vs.view[1];
        let up0 = [0.0, 0.0, 1.0];
        let side = crate::math::norm3(crate::math::cross(fwd, up0));
        let up = crate::math::cross(side, fwd);
        let f1 = add3(scale3(fwd, yaw.cos()), scale3(side, yaw.sin()));
        let f2 = add3(scale3(f1, pitch.cos()), scale3(up, pitch.sin()));
        let eye = scale3(eye_q, 1.0 / k);
        // Cell z is up (the helicoid's axis; any axis for the cubic fields).
        let (_, frame) = look_at_up(eye, add3(eye, f2), up0, 0.15 * ctl.view_roll);
        set_camera(u, eye, &frame);
        let c = level(self.field, ctl.symmetry, ctl.deformation, self.phase);
        let t = thickness(ctl.density);
        u.extra[0] = [k as f32, c as f32, t as f32, 0.0];
        let kind = match self.field {
            Field::Gyroid => 0.0,
            Field::SchwarzP => 1.0,
            Field::SchwarzD => 2.0,
            Field::Helicoid => 3.0,
        };
        u.extra[1] = [kind, steps(limits, ctl.detail) as f32, MAX_DIST as f32, HIT_DIST as f32];
        u.extra[2] = [HELIX_EXTENT as f32, HELIX_A as f32, HIT_GROWTH as f32, 0.0];
    }
}
