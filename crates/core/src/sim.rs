//! The visual simulation clock (TDD §4, §5.2): turns parameters, routes and
//! feature frames into the effective controls the renderer draws with.
//!
//! * Time is simulation time: it advances by the caller's `dt` (live: the
//!   monotonic frame interval on the render owner; offline: exactly
//!   1/fps), clamped to [`MAX_STEP_S`]; a longer hitch is skipped, never
//!   caught up. Pause freezes everything; resume continues without a jump.
//! * Features are smoothed per source with attack `0.12·R` and release `R`
//!   (R = Reactivity), using `y += (1 − e^(−dt/τ))(x − y)`, so step
//!   responses do not depend on the frame rate.
//! * When input is idle or stale, the reactive gain fades to 0 (τ 1.5 s,
//!   2.5 s in comfort mode) and only the autonomous motion remains; noise is
//!   never gained up.
//! * Scene/variant/seed changes fade through dark (0.5 s, 1.2 s in comfort
//!   mode) and bump `scene_epoch`, which tells the engine to reset.

use crate::analysis::FeatureFrame;
use crate::modulation::{Dest, DestOffsets, Matrix, Route, Source, SourceValues};
use crate::params::{ParamId, ParamValues};
use crate::scenes::{SceneControl, SceneId};
use crate::state::Prefs;

/// Longest simulation step; longer frame intervals are truncated.
pub const MAX_STEP_S: f64 = 0.25;
/// Sub-step length used to split a long step.
pub const SUBSTEP_S: f64 = 1.0 / 60.0;
/// At most this many sub-steps per frame.
pub const MAX_SUBSTEPS: usize = 8;

/// Effective (modulated) control values, in plain units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub scale: f64,
    /// 0…1.
    pub detail: f64,
    pub curvature_radius: f64,
    /// 0…1.
    pub symmetry: f64,
    /// 0…1.
    pub deformation: f64,
    /// −1…1.
    pub dim_rotation: f64,
    /// 0…1.
    pub density: f64,
    /// −1…1.
    pub travel: f64,
    pub motion: f64,
    pub zoom: f64,
    pub hue_deg: f64,
    pub palette: u32,
    pub exposure_ev: f64,
    /// 0…1.
    pub bloom: f64,
    /// 0…0.92.
    pub feedback: f64,
    /// 0…1 (0.5 neutral).
    pub warmth: f64,
    /// 0…1.
    pub complexity: f64,
    /// 0…1.
    pub ripple: f64,
    /// −1…1.
    pub asymmetry: f64,
    /// −1…1: view-plane rotation in scenes without a fourth dimension.
    pub view_roll: f64,
}

/// Smoothed features scaled by the master amount and reactive gain, for
/// engines that bind features directly (spectral ribbons and the like).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DirectFeatures {
    /// Seven band levels 0…1.
    pub bands: [f64; 7],
    pub rms: f64,
    pub centroid: f64,
    pub onset: f64,
    pub flux: f64,
    pub entropy: f64,
    /// −1…1 (0 neutral), confidence-gated.
    pub pitch: f64,
    pub width: f64,
    pub balance: f64,
    pub evolution: f64,
}

/// Everything the renderer needs for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisualState {
    /// Scene and variant on screen (may lag the parameters during a fade).
    pub scene: SceneId,
    pub variant: usize,
    /// Transition brightness 0…1.
    pub fade: f64,
    /// Simulation seconds since the last reset.
    pub time: f64,
    /// This step's simulation dt (0 while paused).
    pub dt: f64,
    pub substeps: usize,
    pub controls: Controls,
    pub direct: DirectFeatures,
    /// 0…1: how much audio currently drives the scene (idle fades it out).
    pub reactive: f64,
    pub seed: u32,
    pub frame: u64,
    /// Bumped on every scene change and reset: the engine must restart.
    pub scene_epoch: u64,
    pub paused: bool,
    pub comfort: bool,
    /// User view offset from dragging the viewport: yaw and pitch in
    /// radians, bounded. Engines add it to their autonomous camera.
    pub view: [f64; 2],
}

/// The simulation of one instance (editor session or offline render).
#[derive(Clone, Debug)]
pub struct Simulation {
    smoothed: SourceValues,
    smoothed_init: bool,
    matrix: Matrix,
    offsets: DestOffsets,
    reactive: f64,
    /// Scene, variant and seed on screen.
    shown: (SceneId, usize, u32),
    fade: f64,
    fading_out: bool,
    time: f64,
    frame: u64,
    scene_epoch: u64,
}

impl Default for Simulation {
    fn default() -> Self {
        Self::new()
    }
}

/// Inputs of one step.
#[derive(Clone, Copy, Debug)]
pub struct StepInput<'a> {
    pub params: &'a ParamValues,
    pub routes: &'a [Route],
    pub prefs: &'a Prefs,
    /// The newest feature frame, or `None` when there is no (fresh) input.
    pub features: Option<&'a FeatureFrame>,
    /// Elapsed time since the previous step, seconds.
    pub dt: f64,
    /// User view offset (yaw, pitch), radians.
    pub view: [f64; 2],
}

impl Simulation {
    pub fn new() -> Simulation {
        Simulation {
            smoothed: SourceValues::neutral(),
            smoothed_init: false,
            matrix: Matrix::default(),
            offsets: DestOffsets::default(),
            reactive: 0.0,
            shown: (SceneId::SlitGate, 0, 0),
            fade: 0.0,
            fading_out: false,
            time: 0.0,
            frame: 0,
            scene_epoch: 0,
        }
    }

    /// Starts on the given parameters without a fade.
    pub fn with_params(params: &ParamValues) -> Simulation {
        let mut s = Simulation::new();
        s.shown = (params.scene(), params.effective_variant(), params.seed());
        s.fade = 1.0;
        s
    }

    /// "Reset scene": camera, deterministic engine state, time and feedback
    /// restart with the same seed and configuration. Audio is untouched.
    pub fn reset_scene(&mut self) {
        self.time = 0.0;
        self.scene_epoch += 1;
        self.matrix.reset();
    }

    pub fn smoothed_sources(&self) -> &SourceValues {
        &self.smoothed
    }

    pub fn offsets(&self) -> &DestOffsets {
        &self.offsets
    }

    pub fn matrix(&self) -> &Matrix {
        &self.matrix
    }

    pub fn reactive(&self) -> f64 {
        self.reactive
    }

    /// Advances by `input.dt` and returns the frame's visual state.
    pub fn step(&mut self, input: &StepInput) -> VisualState {
        let p = input.params;
        let paused = p.flag(ParamId::PauseVisual);
        let comfort = input.prefs.comfort;
        let raw_dt = if input.dt.is_finite() { input.dt.max(0.0) } else { 0.0 };
        let dt = if paused { 0.0 } else { raw_dt.min(MAX_STEP_S) };
        let substeps = if dt > 0.0 { ((dt / SUBSTEP_S).ceil() as usize).clamp(1, MAX_SUBSTEPS) } else { 0 };

        if !paused {
            // Feature smoothing.
            let r = p.get(ParamId::Responsiveness);
            let attack = (0.12 * r).max(0.02);
            let release = r.max(0.05);
            let target = match input.features {
                Some(f) if f.valid => SourceValues::from_frame(f, p.get(ParamId::Sensitivity)),
                _ => SourceValues::neutral(),
            };
            if !self.smoothed_init {
                self.smoothed = target;
                self.smoothed_init = true;
            } else {
                for (i, y) in self.smoothed.0.iter_mut().enumerate() {
                    let x = target.0[i];
                    let tau = if x > *y { attack } else { release };
                    *y += (1.0 - (-dt / tau).exp()) * (x - *y);
                }
            }
            // Reactive gain: idle, missing or stale input fades the audio's
            // influence; it returns when real input does.
            let live = matches!(input.features, Some(f) if f.valid && !f.idle);
            let tau = if comfort { 2.5 } else { 1.5 };
            let tau = if live { tau * 0.5 } else { tau };
            self.reactive += (1.0 - (-dt / tau).exp()) * ((live as u8 as f64) - self.reactive);

            // Transitions.
            // A new seed restarts the scene too, through the same fade.
            let requested = (p.scene(), p.effective_variant(), p.seed());
            let t_half = if comfort { 0.6 } else { 0.25 };
            if requested != self.shown && !self.fading_out {
                self.fading_out = true;
            }
            if self.fading_out {
                self.fade -= dt / t_half;
                if self.fade <= 0.0 {
                    self.fade = 0.0;
                    self.fading_out = false;
                    self.shown = requested;
                    self.scene_epoch += 1;
                    self.time = 0.0;
                    self.matrix.reset();
                }
            } else {
                self.fade = (self.fade + dt / t_half).min(1.0);
            }

            // Matrix.
            let gain = p.get(ParamId::AudioAmount) / 100.0 * self.reactive;
            let stereo = p.get(ParamId::StereoInfluence) / 100.0;
            self.offsets = self.matrix.evaluate(input.routes, &self.smoothed, dt, gain, stereo, self.shown.0, self.shown.1);
            self.time += dt;
            self.frame += 1;
        }

        let controls = self.controls(p, comfort);
        let gain = p.get(ParamId::AudioAmount) / 100.0 * self.reactive;
        let s = &self.smoothed;
        let direct = DirectFeatures {
            bands: std::array::from_fn(|b| s.0[Source::Sub as usize + b] * gain),
            rms: s.get(Source::Rms) * gain,
            centroid: 0.5 + (s.get(Source::Centroid) - 0.5) * gain,
            onset: s.get(Source::Onset) * gain * if comfort { 0.6 } else { 1.0 },
            flux: s.get(Source::Flux) * gain,
            entropy: s.get(Source::Entropy) * gain,
            pitch: (s.get(Source::Pitch) - 0.5) * 2.0 * gain,
            width: s.get(Source::Width) * gain * p.get(ParamId::StereoInfluence) / 100.0,
            balance: s.get(Source::Balance) * gain * p.get(ParamId::StereoInfluence) / 100.0,
            evolution: s.get(Source::Evolution) * gain,
        };
        VisualState {
            scene: self.shown.0,
            variant: self.shown.1,
            fade: self.fade.clamp(0.0, 1.0),
            time: self.time,
            dt,
            substeps,
            controls,
            direct,
            reactive: self.reactive,
            seed: self.shown.2,
            frame: self.frame,
            scene_epoch: self.scene_epoch,
            paused,
            comfort,
            view: [
                if input.view[0].is_finite() { input.view[0].clamp(-std::f64::consts::PI, std::f64::consts::PI) } else { 0.0 },
                if input.view[1].is_finite() { input.view[1].clamp(-1.2, 1.2) } else { 0.0 },
            ],
        }
    }

    fn controls(&self, p: &ParamValues, comfort: bool) -> Controls {
        let o = &self.offsets;
        // Effective plain value of a parameter: base + offset in the
        // normalized domain, clamped. With no offset the base is returned
        // exactly (amount 0 or master 0 changes nothing).
        let eff = |id: ParamId, d: Dest, limit: f64| -> f64 {
            let off = o.get(d).clamp(-limit, limit);
            let base = p.get(id);
            if off == 0.0 {
                base
            } else {
                let desc = id.desc();
                desc.to_plain((desc.to_normalized(base) + off).clamp(0.0, 1.0))
            }
        };
        let scene = self.shown.0;
        let variant = self.shown.1;
        let four_d = scene.control_applies(variant, SceneControl::DimensionRotation);
        let exposure_limit = if comfort { 0.15 } else { 0.35 };
        Controls {
            scale: eff(ParamId::Scale, Dest::Scale, 1.0),
            detail: eff(ParamId::Detail, Dest::Detail, 1.0) / 100.0,
            curvature_radius: eff(ParamId::CurvatureRadius, Dest::Curvature, 1.0),
            symmetry: eff(ParamId::Symmetry, Dest::Symmetry, 1.0) / 100.0,
            deformation: eff(ParamId::Deformation, Dest::Deformation, 1.0) / 100.0,
            dim_rotation: if four_d { eff(ParamId::DimensionRotation, Dest::Rotation, 1.0) } else { p.get(ParamId::DimensionRotation) },
            density: eff(ParamId::Density, Dest::Density, 1.0) / 100.0,
            travel: eff(ParamId::Travel, Dest::Travel, 1.0),
            motion: p.get(ParamId::Motion),
            zoom: p.get(ParamId::Zoom),
            hue_deg: (p.get(ParamId::Hue) + 180.0 * o.get(Dest::Hue)).rem_euclid(360.0),
            palette: p.get(ParamId::Palette).round().clamp(0.0, 7.0) as u32,
            exposure_ev: eff(ParamId::Exposure, Dest::Exposure, exposure_limit),
            bloom: p.get(ParamId::Bloom) / 100.0 * if comfort { 0.7 } else { 1.0 },
            feedback: (p.get(ParamId::Feedback) / 100.0).clamp(0.0, 0.92),
            warmth: (0.5 + o.get(Dest::Warmth)).clamp(0.0, 1.0),
            complexity: o.get(Dest::Complexity).clamp(0.0, 1.0),
            ripple: o.get(Dest::Ripple).clamp(0.0, 1.0) * if comfort { 0.5 } else { 1.0 },
            asymmetry: o.get(Dest::Asymmetry).clamp(-1.0, 1.0),
            view_roll: if four_d { 0.0 } else { o.get(Dest::Rotation).clamp(-1.0, 1.0) },
        }
    }
}
