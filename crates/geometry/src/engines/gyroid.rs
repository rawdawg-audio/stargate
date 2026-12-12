//! Engine 10 — Gyroid Ocean (`shaders/gyroid.wgsl`, CPU reference
//! `crate::periodic`): the walls `|f − c| < t` of the gyroid, Schwarz P and
//! Schwarz D level sets and a thickened helicoid, intersected with
//! Lipschitz-bounded steps and bisection. The camera flies along a line on
//! which `f ≤ −1` (or the helicoid's middle helix), so it never enters a
//! wall: the clearance is a proven bound, not a hope.
//!
//! 0.2 ("Ocean of Consciousness"): the eye weaves around that line inside
//! half its proven clearance ([`weave_offset`]), so there is parallax
//! without leaving the clear tube; the view glances into side branches and
//! banks slowly; audio energy surges the travel (integrated, never a jump).
//! Walls are iridescent (colour follows the view angle and the cell
//! coordinate), and ribbons of light travel along a cell axis chosen by
//! the pitch-class balance, so a chord change re-orients the light while
//! the geometry stays exact. Ribbons, glints and glow are material only.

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
    /// Angle of the weave around the camera line.
    weave: f64,
    /// Smoothed ribbon axis (cell coordinates, unit).
    axis: V3,
}

/// The eye's offset from the clear line (cell units): a slow Lissajous
/// figure perpendicular to the line whose length never exceeds half the
/// proven clearance (`0.35·√2 < 0.5`), so the eye stays inside the clear
/// tube whatever the level and thickness.
pub fn weave_offset(field: Field, weave: f64, c: f64, t: f64) -> V3 {
    if field == Field::Helicoid {
        return [0.0; 3];
    }
    let (_, d) = field.clear_line();
    let a = crate::math::norm3(crate::math::cross(d, [0.0, 0.0, 1.0]));
    let a = if crate::math::dot3(a, a) < 0.5 { [0.0, 1.0, 0.0] } else { a };
    let b = crate::math::cross(d, a);
    let r = 0.35 * field.line_clearance(c, t).max(0.0);
    add3(scale3(a, r * weave.cos()), scale3(b, r * (1.7 * weave).sin()))
}

/// The ribbon axis for a pitch-class balance: the three groups of classes
/// (C, D♭, … taken modulo 3) weight the three cell axes. With no music the
/// axis is the diagonal.
pub fn ribbon_axis(chroma: &[f64; 12]) -> V3 {
    let mut w = [0.35f64; 3];
    for (k, c) in chroma.iter().enumerate() {
        w[k % 3] += 2.0 * c.max(0.0);
    }
    crate::math::norm3(w)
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
            weave: rng.range(0.0, TAU),
            axis: ribbon_axis(&[0.0; 12]),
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
        // Audio energy surges the travel in its own direction (zero at
        // master 0: `audio_speed` already carries it).
        let surge = 2.0 * vs.audio_speed * if c.travel < 0.0 { -1.0 } else { 1.0 };
        self.s = (self.s + vs.dt * (1.1 * c.travel + surge)).rem_euclid(line_period(self.field));
        self.phase = (self.phase + vs.dt * (0.15 + 0.6 * c.deformation)).rem_euclid(TAU);
        self.sway = (self.sway + vs.dt * (0.05 + 0.15 * c.motion)).rem_euclid(TAU);
        self.orbit = (self.orbit + vs.dt * (0.03 + 0.12 * c.motion)).rem_euclid(TAU);
        self.weave = (self.weave + vs.dt * (0.08 + 0.25 * c.motion + 0.6 * vs.audio_speed)).rem_euclid(TAU * 10.0);
        // The ribbon axis turns toward the chord's balance over ~0.4 s.
        let target = ribbon_axis(&vs.direct.chroma);
        let a = 1.0 - (-vs.dt / 0.4).exp();
        self.axis = crate::math::norm3(add3(scale3(self.axis, 1.0 - a), scale3(target, a)));
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let ctl = &vs.controls;
        let k = TAU / cell_period(ctl.scale);
        let c = level(self.field, ctl.symmetry, ctl.deformation, self.phase);
        let t = thickness(ctl.density);
        let (eye_line, fwd) = self.pose();
        let eye_q = add3(eye_line, weave_offset(self.field, self.weave, c, t));
        // Look along the line and glance into the side branches (rotation
        // only: the eye stays inside the clear tube).
        let comfort = if vs.comfort { 0.6 } else { 1.0 };
        let yaw = comfort * (0.5 * self.sway.sin() + 0.15 * (2.3 * self.sway).sin()) + vs.view[0];
        let pitch = comfort * 0.28 * (0.7 * self.sway).cos() + vs.view[1];
        let up0 = [0.0, 0.0, 1.0];
        let side = crate::math::norm3(crate::math::cross(fwd, up0));
        let up = crate::math::cross(side, fwd);
        let f1 = add3(scale3(fwd, yaw.cos()), scale3(side, yaw.sin()));
        let f2 = add3(scale3(f1, pitch.cos()), scale3(up, pitch.sin()));
        let eye = scale3(eye_q, 1.0 / k);
        // Cell z is up (the helicoid's axis; any axis for the cubic fields).
        let bank = comfort * 0.12 * (0.45 * self.sway).sin();
        let (_, frame) = look_at_up(eye, add3(eye, f2), up0, 0.15 * ctl.view_roll + bank);
        set_camera(u, eye, &frame);
        u.extra[0] = [k as f32, c as f32, t as f32, 0.0];
        u.extra[3] = [self.axis[0] as f32, self.axis[1] as f32, self.axis[2] as f32, 0.0];
        // Depth colour mapping: one cell period is a quarter of the range.
        u.phases[2] = (0.25 * k / TAU) as f32;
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
