//! The headless renderer (TDD §5.2): WAV samples + state + timed events →
//! the same analyzer, simulation, engine and renderer as the plugin →
//! frames at an exact rational frame rate.
//!
//! Frame `n` is rendered after the analyzer has consumed exactly the
//! samples with index `< floor(n·rate/fps)` and every event at or before
//! that sample has been applied; nothing later is visible (no future
//! input). Past the end of the input, the analysis is fed zeros only for
//! the requested frames. The simulation advances exactly `1/fps` per frame.

use crate::gpu::GpuError;
use crate::Renderer;
use sg_core::analysis::{Analyzer, FeatureFrame};
use sg_core::modulation::Route;
use sg_core::offline::{EventTrack, FrameClock, TimedEvent};
use sg_core::params::ParamValues;
use sg_core::sim::{Simulation, StepInput, VisualState};
use sg_core::state::Prefs;
use sg_geometry::engines::QualityLimits;
use sg_geometry::uniforms::FrameUniforms;

/// Hard caps of one run (TDD: explicit duration/disk/resource cap).
pub const MAX_SECONDS: f64 = 600.0;
pub const MAX_FPS: u32 = 120;
pub const MAX_DIM: u32 = 3840;

/// Stereo input audio.
#[derive(Clone, Debug)]
pub struct OfflineAudio {
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

/// What to render.
#[derive(Clone, Debug)]
pub struct OfflineOptions {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Duration to render; must be ≤ [`MAX_SECONDS`].
    pub seconds: f64,
    pub params: ParamValues,
    pub routes: Vec<Route>,
    pub prefs: Prefs,
    pub events: Vec<TimedEvent>,
}

/// One rendered frame's provenance.
#[derive(Clone, Debug)]
pub struct FrameRecord {
    pub index: u64,
    pub time: f64,
    /// Audio sample boundary (exclusive) analysed before this frame.
    pub sample: u64,
    /// The newest analysis frame visible to this video frame.
    pub features: Option<FeatureFrame>,
    pub visual: VisualState,
    pub uniforms: FrameUniforms,
    pub width: u32,
    pub height: u32,
}

/// Errors of an offline run.
#[derive(Debug)]
pub enum OfflineError {
    Invalid(String),
    Gpu(GpuError),
    Sink(String),
}

impl std::fmt::Display for OfflineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OfflineError::Invalid(s) => write!(f, "invalid render request: {s}"),
            OfflineError::Gpu(e) => write!(f, "{e}"),
            OfflineError::Sink(s) => write!(f, "output failed: {s}"),
        }
    }
}

impl std::error::Error for OfflineError {}

impl OfflineOptions {
    pub fn validate(&self, audio: &OfflineAudio) -> Result<u64, OfflineError> {
        if self.width == 0 || self.height == 0 || self.width > MAX_DIM || self.height > MAX_DIM {
            return Err(OfflineError::Invalid(format!("dimensions {}x{} outside 1..{MAX_DIM}", self.width, self.height)));
        }
        if self.fps == 0 || self.fps > MAX_FPS {
            return Err(OfflineError::Invalid(format!("fps {} outside 1..{MAX_FPS}", self.fps)));
        }
        if !(self.seconds.is_finite() && self.seconds > 0.0 && self.seconds <= MAX_SECONDS) {
            return Err(OfflineError::Invalid(format!("duration {} s outside (0, {MAX_SECONDS}]", self.seconds)));
        }
        if audio.left.len() != audio.right.len() {
            return Err(OfflineError::Invalid("left and right channel lengths differ".into()));
        }
        if !(sg_core::analysis::MIN_RATE..=sg_core::analysis::MAX_RATE).contains(&audio.rate) {
            return Err(OfflineError::Invalid(format!("sample rate {} unsupported", audio.rate)));
        }
        sg_core::modulation::validate_routes(&self.routes).map_err(OfflineError::Invalid)?;
        Ok(FrameClock::new(audio.rate, self.fps).frames_for(self.seconds))
    }
}

/// Renders every frame and hands it to `sink` with its RGBA8 pixels (top
/// row first). Stops at the first sink error.
pub fn render(
    renderer: &mut Renderer,
    audio: &OfflineAudio,
    opts: &OfflineOptions,
    mut sink: impl FnMut(&FrameRecord, &[u8]) -> Result<(), String>,
) -> Result<u64, OfflineError> {
    let frames = opts.validate(audio)?;
    // Independent of whatever this renderer drew before.
    renderer.reset_scene_state();
    let clock = FrameClock::new(audio.rate, opts.fps);
    let limits = QualityLimits::for_tier(opts.prefs.quality);
    let mut analyzer = Analyzer::new(audio.rate);
    let mut track = EventTrack::new(opts.events.clone());
    let mut params = opts.params;
    let mut sim = Simulation::with_params(&params);
    let mut consumed = 0u64;
    let mut latest: Option<FeatureFrame> = None;
    let zeros = vec![0.0f32; 4096];
    for n in 0..frames {
        let boundary = clock.sample_of(n);
        // Audio strictly before the boundary; zeros past the input's end.
        while consumed < boundary {
            let len = (boundary - consumed).min(4096) as usize;
            let start = consumed as usize;
            let avail = audio.left.len().saturating_sub(start).min(len);
            let (l, r): (&[f32], &[f32]) = if avail == len {
                (&audio.left[start..start + len], &audio.right[start..start + len])
            } else {
                (&zeros[..len], &zeros[..len])
            };
            if avail > 0 && avail < len {
                analyzer.push(&audio.left[start..start + avail], &audio.right[start..start + avail], consumed, 1, |f| latest = Some(*f));
                analyzer.push(&zeros[..len - avail], &zeros[..len - avail], consumed + avail as u64, 1, |f| latest = Some(*f));
            } else {
                analyzer.push(l, r, consumed, 1, |f| latest = Some(*f));
            }
            consumed += len as u64;
        }
        track.apply_until(boundary, &mut params);
        let dt = if n == 0 { 0.0 } else { 1.0 / opts.fps as f64 };
        let vs = sim.step(&StepInput {
            params: &params,
            routes: &opts.routes,
            prefs: &opts.prefs,
            features: latest.as_ref(),
            dt,
            view: [0.0, 0.0],
        });
        renderer.render(&vs, &limits, opts.width, opts.height).map_err(OfflineError::Gpu)?;
        let (w, h, px) = renderer.read_output().map_err(OfflineError::Gpu)?;
        let record = FrameRecord {
            index: n,
            time: clock.time_of(n),
            sample: boundary,
            features: latest,
            visual: vs,
            uniforms: *renderer.last_uniforms(),
            width: w,
            height: h,
        };
        sink(&record, &px).map_err(OfflineError::Sink)?;
    }
    Ok(frames)
}
