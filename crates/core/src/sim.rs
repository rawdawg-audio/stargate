//! The visual simulation clock (TDD §4, §5.2): turns parameters, routes and
//! feature frames into the effective controls the renderer draws with.
//!
//! * Time is simulation time: it advances by the caller's `dt` (live: the
//!   monotonic frame interval on the render owner; offline: exactly
//!   1/fps), clamped to [`MAX_STEP_S`]; a longer hitch is skipped, never
//!   caught up. Pause freezes everything; resume continues without a jump.
//! * Features are smoothed per source with `y += (1 − e^(−dt/τ))(x − y)`,
//!   so step responses do not depend on the frame rate. The Legacy profile
//!   (release v0.2.0, every version-1 document) uses attack `0.12·R` and
//!   release `R` (R = Reactivity) for every source. Drone, Balanced and
//!   Performance give each source the time constants of its layer
//!   ([`Layer`]: fast, musical, atmosphere; [`profile_times`]) scaled by
//!   `m = clamp(R / 2.5 s, 0.25, 4)`, so Reactivity keeps its range and
//!   direction (shorter is faster) and the default 2.5 s means ×1. A route
//!   then adds its own response only where it is meant to be slower: one
//!   dominant time constant per path, never seconds on seconds.
//! * Onsets and musical changes are counted by the analyzer; the
//!   simulation turns each new count into its own envelope (1, decaying),
//!   so an event survives skipped snapshots, and a gap, a new generation or
//!   a resume re-baselines the counters without firing.
//! * Integrated phases: `flow_phase` advances by `0.05·Motion` plus the
//!   audio's fast energy times the master, `color_phase` by Color Motion;
//!   nothing is `time × speed`, so a speed change never jumps.
//! * When input is idle or stale, the reactive gain fades to 0 (τ 1.5 s,
//!   2.5 s in comfort mode) and only the autonomous motion remains; noise is
//!   never gained up.
//! * Scene/variant/seed changes fade through dark (0.5 s, 1.2 s in comfort
//!   mode) and bump `scene_epoch`, which tells the engine to reset.

use crate::analysis::FeatureFrame;
use crate::analysis::{CHROMA_BINS, MAX_PEAKS, PITCH_BASE_HZ};
use crate::modulation::{Dest, DestOffsets, Layer, Matrix, Route, Source, SourceValues};
use crate::params::{ParamId, ParamValues, ResponseProfile};
use crate::scenes::{SceneControl, SceneId};
use crate::state::Prefs;

/// Longest simulation step; longer frame intervals are truncated.
pub const MAX_STEP_S: f64 = 0.25;
/// Sub-step length used to split a long step.
pub const SUBSTEP_S: f64 = 1.0 / 60.0;
/// At most this many sub-steps per frame.
pub const MAX_SUBSTEPS: usize = 8;

/// Time constants of a response profile at Reactivity 2.5 s (seconds):
/// (attack, release) per layer and the decay of the event envelopes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileTimes {
    pub fast: (f64, f64),
    pub musical: (f64, f64),
    pub atmosphere: (f64, f64),
    pub event_decay: f64,
}

/// The layer time constants of a profile; `None` for Legacy.
pub fn profile_times(p: ResponseProfile) -> Option<ProfileTimes> {
    match p {
        ResponseProfile::Legacy => None,
        ResponseProfile::Drone => Some(ProfileTimes { fast: (0.12, 0.6), musical: (0.6, 2.5), atmosphere: (8.0, 8.0), event_decay: 0.8 }),
        ResponseProfile::Balanced => {
            Some(ProfileTimes { fast: (0.03, 0.15), musical: (0.15, 0.5), atmosphere: (4.0, 4.0), event_decay: 0.35 })
        }
        ResponseProfile::Performance => {
            Some(ProfileTimes { fast: (0.015, 0.08), musical: (0.08, 0.3), atmosphere: (2.5, 2.5), event_decay: 0.25 })
        }
    }
}

/// Reactivity as a time multiplier in the non-Legacy profiles.
pub fn reactivity_scale(r_seconds: f64) -> f64 {
    (r_seconds / 2.5).clamp(0.25, 4.0)
}

/// Fastest colour-cycle speed (cycles/s) with comfort mode on.
pub const COMFORT_MAX_CYCLE: f64 = 0.35;
/// Slew limit of the audio-driven colour phase (cycles/s): comfort, normal.
pub const COLOR_PHASE_SLEW: (f64, f64) = (0.5, 1.5);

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
    /// Effective palette 0…14 (classic 0…7, transfer maps 8…14).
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
    /// 0…1.
    pub saturation: f64,
    pub reverse_palette: bool,
    /// [`crate::params::ColorMapping`] as an index.
    pub color_mapping: u32,
    /// 0…1.
    pub spectral_color: f64,
    /// Audio-driven palette offset in cycles (slew-limited).
    pub color_offset: f64,
    /// Palette coordinate spread around its centre (1 = as designed).
    pub color_spread: f64,
    /// 0…1 local pulse (route destination).
    pub pulse: f64,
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
    // 0.2 additions, all scaled by the master and the reactive gain.
    pub fast_rms: f64,
    pub dynamics: f64,
    /// Musical-change envelope (1 at a chord/note change).
    pub change: f64,
    pub novelty: f64,
    pub sub_attack: f64,
    pub bass_attack: f64,
    pub high_attack: f64,
    /// −1…1 around the neutral register.
    pub register: f64,
    /// Pitch-class weights (sum ≤ 1), already multiplied by the confidence.
    pub chroma: [f64; CHROMA_BINS],
    pub chroma_confidence: f64,
    /// Salient peak slots: log-frequency position 0…1 over 27.5 Hz … 7 kHz
    /// and salience.
    pub peak_pos: [f64; MAX_PEAKS],
    pub peak_sal: [f64; MAX_PEAKS],
    /// Combined accent 0…1 (onset, dynamics, change) for local material pulses.
    pub accent: f64,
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
    /// Integrated flow (cycles): autonomous motion plus audio energy.
    pub flow_phase: f64,
    /// Integrated colour cycle (cycles, wrapped to 0…1).
    pub color_phase: f64,
    /// Audio speed this step (cycles/s of `flow_phase` from audio), ≥ 0.
    pub audio_speed: f64,
}

/// Counter-driven event envelopes.
#[derive(Clone, Copy, Debug, Default)]
struct Events {
    key: Option<(u32, u32)>,
    onsets: u32,
    changes: u32,
    onset_env: f64,
    change_env: f64,
}

impl Events {
    fn observe(&mut self, f: &FeatureFrame, rebaseline: bool) {
        let key = (f.generation, f.gaps);
        let newer = |new: u32, old: u32| {
            let d = new.wrapping_sub(old);
            d > 0 && d < 1_000_000
        };
        if rebaseline || self.key != Some(key) || !newer(f.onsets, self.onsets) && f.onsets != self.onsets {
            self.key = Some(key);
            self.onsets = f.onsets;
            self.changes = f.changes;
            return;
        }
        if newer(f.onsets, self.onsets) {
            self.onset_env = 1.0;
            self.onsets = f.onsets;
        }
        if newer(f.changes, self.changes) {
            self.change_env = 1.0;
            self.changes = f.changes;
        } else if f.changes != self.changes {
            self.changes = f.changes;
        }
    }

    fn decay(&mut self, dt: f64, tau: f64) {
        let k = (-dt / tau.max(1e-3)).exp();
        self.onset_env *= k;
        self.change_env *= k;
    }
}

/// Smoothed direct vectors.
#[derive(Clone, Copy, Debug)]
struct Vectors {
    chroma: [f64; CHROMA_BINS],
    confidence: f64,
    peak_pos: [f64; MAX_PEAKS],
    peak_sal: [f64; MAX_PEAKS],
}

impl Default for Vectors {
    fn default() -> Self {
        Vectors { chroma: [0.0; CHROMA_BINS], confidence: 0.0, peak_pos: [0.5; MAX_PEAKS], peak_sal: [0.0; MAX_PEAKS] }
    }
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
    events: Events,
    vectors: Vectors,
    was_paused: bool,
    flow_phase: f64,
    color_phase: f64,
    color_offset: f64,
    audio_speed: f64,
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
            events: Events::default(),
            vectors: Vectors::default(),
            was_paused: false,
            flow_phase: 0.0,
            color_phase: 0.0,
            color_offset: 0.0,
            audio_speed: 0.0,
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
        self.flow_phase = 0.0;
        self.color_phase = 0.0;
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
            let times = profile_times(p.response_profile());
            let m = reactivity_scale(r);
            let valid = input.features.filter(|f| f.valid);
            let mut target = match valid {
                Some(f) => SourceValues::from_frame(f, p.get(ParamId::Sensitivity)),
                _ => SourceValues::neutral(),
            };
            // Event envelopes from the analyzer's counters.
            let resumed = self.was_paused;
            if let Some(f) = valid {
                self.events.observe(f, resumed);
            }
            let event_tau = times.map_or(0.35, |t| t.event_decay * m);
            self.events.decay(dt, event_tau);
            if times.is_some() {
                target.0[Source::Onset as usize] = self.events.onset_env;
            }
            target.0[Source::MusicalChange as usize] = self.events.change_env;
            let tau_of = |src: usize, rising: bool| -> f64 {
                match times {
                    None => {
                        if rising {
                            attack
                        } else {
                            release
                        }
                    }
                    Some(t) => {
                        let (a, rl) = match Source::ALL[src].layer() {
                            Layer::Fast => t.fast,
                            Layer::Musical => t.musical,
                            Layer::Atmosphere => t.atmosphere,
                        };
                        (if rising { a } else { rl }) * m
                    }
                }
            };
            if !self.smoothed_init {
                self.smoothed = target;
                self.smoothed_init = true;
            } else {
                for (i, y) in self.smoothed.0.iter_mut().enumerate() {
                    let x = target.0[i];
                    // Event envelopes are the response already.
                    if Source::ALL[i].is_event() && (times.is_some() || i == Source::MusicalChange as usize) {
                        *y = x;
                        continue;
                    }
                    let tau = tau_of(i, x > *y);
                    *y += (1.0 - (-dt / tau).exp()) * (x - *y);
                }
            }
            // Direct vectors: chroma and peaks follow the musical layer.
            let (va, vr) = match times {
                None => (attack, release),
                Some(t) => (t.musical.0 * m, t.musical.1 * m),
            };
            let step = |y: &mut f64, x: f64| {
                let tau = if x > *y { va } else { vr };
                *y += (1.0 - (-dt / tau).exp()) * (x - *y);
            };
            let v = &mut self.vectors;
            match valid.filter(|f| f.long_valid) {
                Some(f) => {
                    for k in 0..CHROMA_BINS {
                        step(&mut v.chroma[k], f.chroma[k] as f64);
                    }
                    step(&mut v.confidence, f.chroma_confidence as f64);
                    for k in 0..MAX_PEAKS {
                        let sal = f.peaks_salience[k] as f64;
                        if sal > 0.0 {
                            let pos = ((f.peaks_hz[k] as f64 / PITCH_BASE_HZ).max(1.0).log2() / 8.0).clamp(0.0, 1.0);
                            // A slot that was empty takes its new peak's
                            // position at once (its salience still fades in).
                            if v.peak_sal[k] < 0.02 {
                                v.peak_pos[k] = pos;
                            } else {
                                step(&mut v.peak_pos[k], pos);
                            }
                        }
                        step(&mut v.peak_sal[k], sal);
                    }
                }
                None => {
                    for k in 0..CHROMA_BINS {
                        step(&mut v.chroma[k], 0.0);
                    }
                    step(&mut v.confidence, 0.0);
                    for k in 0..MAX_PEAKS {
                        step(&mut v.peak_sal[k], 0.0);
                    }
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

            // Integrated phases. The audio part is zero at master 0.
            let sm = &self.smoothed;
            let energy = 0.35 * sm.get(Source::FastRms)
                + 0.8 * sm.get(Source::Dynamics)
                + 0.5 * self.events.change_env
                + 0.4 * self.events.onset_env;
            self.audio_speed = 0.25 * gain * energy;
            self.flow_phase = (self.flow_phase + dt * (0.05 * p.get(ParamId::Motion) + self.audio_speed)).rem_euclid(4096.0);
            let max_cycle = if comfort { COMFORT_MAX_CYCLE } else { 1.0 };
            self.color_phase = (self.color_phase + dt * p.get(ParamId::ColorCycle).clamp(-max_cycle, max_cycle)).rem_euclid(1.0);
            // Audio-driven colour offset: half a cycle at full route amount,
            // slew-limited so the whole field never swaps hue at once.
            let want = 0.5 * self.offsets.get(Dest::ColorPhase).clamp(-1.0, 1.0);
            let slew = if comfort { COLOR_PHASE_SLEW.0 } else { COLOR_PHASE_SLEW.1 } * dt;
            self.color_offset += (want - self.color_offset).clamp(-slew, slew);
            self.time += dt;
            self.frame += 1;
        }
        self.was_paused = paused;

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
            fast_rms: s.get(Source::FastRms) * gain,
            dynamics: s.get(Source::Dynamics) * gain,
            change: self.events.change_env * gain,
            novelty: s.get(Source::SpectralChange) * gain,
            sub_attack: s.get(Source::SubAttack) * gain,
            bass_attack: s.get(Source::BassAttack) * gain,
            high_attack: s.get(Source::HighAttack) * gain,
            register: (s.get(Source::Register) - 0.5) * 2.0 * gain,
            chroma: self.vectors.chroma.map(|c| c * self.vectors.confidence * gain),
            chroma_confidence: self.vectors.confidence * gain,
            // A position means nothing without its salience; at master 0
            // both are neutral so no audio trace reaches the renderer.
            peak_pos: if gain > 0.0 { self.vectors.peak_pos } else { [0.5; MAX_PEAKS] },
            peak_sal: self.vectors.peak_sal.map(|x| x * gain),
            accent: (self.events.onset_env.max(s.get(Source::Dynamics)).max(0.7 * self.events.change_env) * gain).clamp(0.0, 1.0)
                * if comfort { 0.6 } else { 1.0 },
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
            flow_phase: self.flow_phase,
            color_phase: self.color_phase,
            audio_speed: self.audio_speed,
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
            palette: p.palette() as u32,
            exposure_ev: eff(ParamId::Exposure, Dest::Exposure, exposure_limit),
            bloom: p.get(ParamId::Bloom) / 100.0 * if comfort { 0.7 } else { 1.0 },
            feedback: (p.get(ParamId::Feedback) / 100.0).clamp(0.0, 0.92),
            warmth: (0.5 + o.get(Dest::Warmth)).clamp(0.0, 1.0),
            complexity: o.get(Dest::Complexity).clamp(0.0, 1.0),
            ripple: o.get(Dest::Ripple).clamp(0.0, 1.0) * if comfort { 0.5 } else { 1.0 },
            asymmetry: o.get(Dest::Asymmetry).clamp(-1.0, 1.0),
            view_roll: if four_d { 0.0 } else { o.get(Dest::Rotation).clamp(-1.0, 1.0) },
            saturation: p.get(ParamId::Saturation) / 100.0,
            reverse_palette: p.flag(ParamId::ReversePalette),
            color_mapping: p.color_mapping() as u32,
            spectral_color: p.get(ParamId::SpectralColor) / 100.0,
            color_offset: self.color_offset,
            color_spread: (1.0 + o.get(Dest::ColorSpread)).clamp(0.25, 3.0),
            pulse: o.get(Dest::Pulse).clamp(0.0, 1.0) * if comfort { 0.6 } else { 1.0 },
        }
    }
}
