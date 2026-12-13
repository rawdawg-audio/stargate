//! Engine 13 — Kaleidoscopic Infinity (`shaders/kaleidoscope.wgsl`, CPU
//! twin `crate::kaleido`): procedural fields folded by the dihedral group
//! D_N (see `crate::kaleido`). The engine integrates the rotation, the
//! log-depth travel and the ripple, chooses N from the Symmetry control
//! with hysteresis, steps N on musical changes within bounds, and
//! cross-fades between two exact patterns when N changes.

use super::{Engine, QualityLimits, SeedRng};
use crate::kaleido::{MAX_LAYERS, MAX_N, MIN_N};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// The order N the Symmetry control asks for (3 … 24).
pub fn requested_n(symmetry: f64) -> f64 {
    MIN_N as f64 + (MAX_N - MIN_N) as f64 * symmetry.clamp(0.0, 1.0)
}

/// Layers drawn for the detail control (2 … 6).
pub fn layers(detail: f64) -> u32 {
    (2.0 + 4.0 * detail.clamp(0.0, 1.0)).round().clamp(1.0, MAX_LAYERS as f64) as u32
}

/// Offsets that musical changes step N through (bounded, then wrapped).
const N_STEPS: [i32; 4] = [0, 2, -2, 4];

#[derive(Clone, Debug)]
pub struct Kaleidoscope {
    variant: usize,
    rot: f64,
    travel: f64,
    /// N on screen, the N being faded to, and the fade (0 … 1).
    n_from: u32,
    n_to: u32,
    fade: f64,
    step: usize,
    last_change: f64,
    last_accent: f64,
    ripple_age: f64,
    ripple_gain: f64,
    julia: f64,
}

impl Kaleidoscope {
    pub fn new(variant: usize, seed: u32) -> Kaleidoscope {
        let mut rng = SeedRng::new(seed, 13);
        let n = requested_n(0.5).round() as u32;
        Kaleidoscope {
            variant: variant.min(2),
            rot: rng.range(0.0, TAU),
            travel: rng.range(0.0, 4.0),
            n_from: n,
            n_to: n,
            fade: 1.0,
            step: 0,
            last_change: 0.0,
            last_accent: 0.0,
            ripple_age: 10.0,
            ripple_gain: 0.0,
            julia: rng.range(0.0, TAU),
        }
    }

    pub fn variant(&self) -> usize {
        self.variant
    }

    /// (N on screen, N faded to, fade 0 … 1).
    pub fn symmetry(&self) -> (u32, u32, f64) {
        (self.n_from, self.n_to, self.fade)
    }
}

impl Engine for Kaleidoscope {
    fn scene(&self) -> SceneId {
        SceneId::KaleidoscopicInfinity
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        let d = &vs.direct;
        let dt = vs.dt;
        // Rotation (signed) and travel: integrated; bass accelerates the
        // travel, audio energy surges it (zero at master 0).
        self.rot = (self.rot + dt * (0.5 * c.dim_rotation + 0.04 * c.motion)).rem_euclid(TAU);
        let surge = 1.2 * vs.audio_speed + 0.6 * d.bands[1];
        self.travel = (self.travel + dt * (0.25 * c.travel + 0.05 * c.motion + surge * super::travel_sign(c.travel))).rem_euclid(4096.0);
        self.julia = (self.julia + dt * (0.03 + 0.08 * c.motion + 0.3 * d.novelty)).rem_euclid(TAU);
        // N: the control's request with hysteresis, plus the step a musical
        // change chose; bounded to 3 … 24.
        let ch = d.change;
        if ch > self.last_change + 0.3 {
            self.step = (self.step + 1) % N_STEPS.len();
        }
        self.last_change = ch;
        let req = requested_n(c.symmetry) + N_STEPS[self.step] as f64;
        let req = req.clamp(MIN_N as f64, MAX_N as f64);
        let fade_s = if vs.comfort { 1.6 } else { 0.8 };
        if self.fade >= 1.0 {
            self.n_from = self.n_to;
            if (req - self.n_to as f64).abs() > 0.85 {
                self.n_to = req.round() as u32;
                self.fade = 0.0;
            }
        } else {
            self.fade = (self.fade + dt / fade_s).min(1.0);
        }
        // A transient starts a ripple running outward.
        let acc = d.accent;
        if acc > self.last_accent + 0.25 {
            self.ripple_age = 0.0;
            self.ripple_gain = acc;
        }
        self.last_accent = acc;
        self.ripple_age = (self.ripple_age + dt).min(10.0);
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let d = &vs.direct;
        let fade = self.fade * self.fade * (3.0 - 2.0 * self.fade);
        u.extra[0] = [self.n_from as f32, self.n_to as f32, fade as f32, layers(c.detail) as f32];
        // Bass breathes the pattern outward (bounded).
        let scale = (1.0 / c.scale.clamp(0.25, 8.0).sqrt()) * (1.0 - 0.25 * d.bands[0].clamp(0.0, 1.0));
        u.extra[1] = [self.rot as f32, (0.8 * (c.deformation - 0.2)) as f32, scale as f32, c.density as f32];
        let comfort = if vs.comfort { 0.6 } else { 1.0 };
        u.extra[2] = [self.travel as f32, self.ripple_age as f32, (self.ripple_gain * comfort) as f32, 0.0];
        let cr = 0.7885;
        u.extra[3] = [(cr * self.julia.cos()) as f32, (cr * self.julia.sin()) as f32, crate::kaleido::PRISM_ITERS as f32, 0.0];
        u.phases[2] = 0.6;
    }
}
