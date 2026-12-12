//! The audio-to-geometry modulation matrix (TDD §4).
//!
//! A route connects one smoothed feature ([`Source`]) to one typed
//! destination ([`Dest`]) with a signed amount in [−1, 1], its own response
//! time, a polarity and a curve. Routes are evaluated in their fixed stored
//! order; their smoothed contributions are summed per destination in the
//! normalized target domain, scaled by the master `audio_amount`, then
//! clamped. There are no circular dependencies: sources are features only.
//! A destination the current scene does not support is kept in the route
//! (stored per preset) but contributes nothing, and the editor shows it as
//! inapplicable.

use crate::analysis::FeatureFrame;
use crate::params::ParamId;
use crate::scenes::{SceneControl, SceneId};
use serde::{Deserialize, Serialize};

/// At most this many routes per state (TDD: up to 12).
pub const MAX_ROUTES: usize = 12;

/// A modulation source: one smoothed feature. Stable keys, append-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Rms,
    Peak,
    Sub,
    Bass,
    LowMid,
    Mid,
    HighMid,
    Presence,
    Air,
    Centroid,
    Spread,
    Entropy,
    Flux,
    Onset,
    Pitch,
    PitchConfidence,
    Harmonicity,
    Correlation,
    Width,
    Balance,
    Evolution,
}

impl Source {
    pub const ALL: [Source; 21] = [
        Source::Rms,
        Source::Peak,
        Source::Sub,
        Source::Bass,
        Source::LowMid,
        Source::Mid,
        Source::HighMid,
        Source::Presence,
        Source::Air,
        Source::Centroid,
        Source::Spread,
        Source::Entropy,
        Source::Flux,
        Source::Onset,
        Source::Pitch,
        Source::PitchConfidence,
        Source::Harmonicity,
        Source::Correlation,
        Source::Width,
        Source::Balance,
        Source::Evolution,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::Rms => "RMS",
            Source::Peak => "Peak",
            Source::Sub => "Sub band",
            Source::Bass => "Bass band",
            Source::LowMid => "Low-mid band",
            Source::Mid => "Mid band",
            Source::HighMid => "High-mid band",
            Source::Presence => "Presence band",
            Source::Air => "Air band",
            Source::Centroid => "Centroid",
            Source::Spread => "Spread",
            Source::Entropy => "Entropy",
            Source::Flux => "Flux",
            Source::Onset => "Onset",
            Source::Pitch => "Pitch (gated)",
            Source::PitchConfidence => "Pitch confidence",
            Source::Harmonicity => "Harmonicity",
            Source::Correlation => "Stereo correlation",
            Source::Width => "Stereo width",
            Source::Balance => "Stereo balance",
            Source::Evolution => "Slow evolution",
        }
    }

    /// Stereo sources are additionally scaled by `stereo_influence`.
    pub fn is_stereo(self) -> bool {
        matches!(self, Source::Correlation | Source::Width | Source::Balance)
    }

    /// Native range is [−1, 1] (otherwise [0, 1]).
    pub fn is_bipolar(self) -> bool {
        matches!(self, Source::Correlation | Source::Balance)
    }
}

/// A modulation destination. Stable keys, append-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dest {
    Scale,
    Curvature,
    Travel,
    Density,
    Detail,
    Exposure,
    Hue,
    Warmth,
    Complexity,
    Ripple,
    Symmetry,
    Asymmetry,
    Rotation,
    Deformation,
}

/// Number of destinations.
pub const DEST_COUNT: usize = 14;

impl Dest {
    pub const ALL: [Dest; DEST_COUNT] = [
        Dest::Scale,
        Dest::Curvature,
        Dest::Travel,
        Dest::Density,
        Dest::Detail,
        Dest::Exposure,
        Dest::Hue,
        Dest::Warmth,
        Dest::Complexity,
        Dest::Ripple,
        Dest::Symmetry,
        Dest::Asymmetry,
        Dest::Rotation,
        Dest::Deformation,
    ];

    pub fn index(self) -> usize {
        Dest::ALL.iter().position(|d| *d == self).unwrap_or(0)
    }

    pub fn label(self) -> &'static str {
        match self {
            Dest::Scale => "Scale (breathing)",
            Dest::Curvature => "Curvature radius",
            Dest::Travel => "Camera travel",
            Dest::Density => "Density / thickness",
            Dest::Detail => "Fine detail",
            Dest::Exposure => "Emission",
            Dest::Hue => "Hue offset",
            Dest::Warmth => "Palette warmth",
            Dest::Complexity => "Complexity / disorder",
            Dest::Ripple => "Ripple",
            Dest::Symmetry => "Symmetry",
            Dest::Asymmetry => "Left/right field",
            Dest::Rotation => "Rotation plane",
            Dest::Deformation => "Deformation",
        }
    }

    /// The parameter this destination offsets, if any.
    pub fn param(self) -> Option<ParamId> {
        Some(match self {
            Dest::Scale => ParamId::Scale,
            Dest::Curvature => ParamId::CurvatureRadius,
            Dest::Travel => ParamId::Travel,
            Dest::Density => ParamId::Density,
            Dest::Detail => ParamId::Detail,
            Dest::Exposure => ParamId::Exposure,
            Dest::Symmetry => ParamId::Symmetry,
            Dest::Deformation => ParamId::Deformation,
            Dest::Rotation => ParamId::DimensionRotation,
            Dest::Hue | Dest::Warmth | Dest::Complexity | Dest::Ripple | Dest::Asymmetry => return None,
        })
    }

    /// Whether the destination has an effect in `scene`/`variant`.
    pub fn applies(self, scene: SceneId, variant: usize) -> bool {
        let control = match self {
            Dest::Scale => Some(SceneControl::Scale),
            Dest::Curvature => Some(SceneControl::CurvatureRadius),
            Dest::Density => Some(SceneControl::Density),
            Dest::Detail => Some(SceneControl::Detail),
            Dest::Symmetry => Some(SceneControl::Symmetry),
            Dest::Deformation => Some(SceneControl::Deformation),
            // Rotation drives the w-plane rotation where there is one, and
            // the view's rotation plane everywhere else.
            Dest::Rotation => None,
            _ => None,
        };
        match control {
            Some(c) => scene.control_applies(variant, c),
            None => true,
        }
    }
}

/// Response curve applied to the source value in [0, 1].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curve {
    Linear,
    Smooth,
    SoftLog,
}

impl Curve {
    #[inline]
    pub fn apply(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Curve::Linear => u,
            Curve::Smooth => u * u * (3.0 - 2.0 * u),
            Curve::SoftLog => (1.0 + 9.0 * u).ln() / 10f64.ln(),
        }
    }
}

/// Unipolar maps the curved source to [0, 1]; bipolar to [−1, 1] around
/// the source's midpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Polarity {
    Unipolar,
    Bipolar,
}

/// One route.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub source: Source,
    pub dest: Dest,
    /// Signed amount in [−1, 1], in units of the destination's normalized range.
    pub amount: f64,
    /// Response (smoothing) time in seconds, 0.05…20.
    pub response_s: f64,
    pub polarity: Polarity,
    pub curve: Curve,
}

/// Response time bounds.
pub const RESPONSE_MIN_S: f64 = 0.05;
pub const RESPONSE_MAX_S: f64 = 20.0;

impl Route {
    pub const fn new(source: Source, dest: Dest, amount: f64, response_s: f64) -> Route {
        Route { source, dest, amount, response_s, polarity: Polarity::Unipolar, curve: Curve::Smooth }
    }

    pub const fn bipolar(mut self) -> Route {
        self.polarity = Polarity::Bipolar;
        self
    }

    pub const fn curve(mut self, c: Curve) -> Route {
        self.curve = c;
        self
    }

    /// Validates ranges; `Err` names the problem.
    pub fn validate(&self) -> Result<(), String> {
        if !(self.amount.is_finite() && (-1.0..=1.0).contains(&self.amount)) {
            return Err(format!("route amount {} outside [-1, 1]", self.amount));
        }
        if !(self.response_s.is_finite() && (RESPONSE_MIN_S..=RESPONSE_MAX_S).contains(&self.response_s)) {
            return Err(format!("route response {} s outside [{RESPONSE_MIN_S}, {RESPONSE_MAX_S}]", self.response_s));
        }
        Ok(())
    }

    /// The route's instantaneous target contribution for source value `s`
    /// (in the source's native range).
    pub fn target(&self, s: f64) -> f64 {
        let u = if self.source.is_bipolar() { 0.5 * (s + 1.0) } else { s };
        let c = self.curve.apply(u);
        let shaped = match self.polarity {
            Polarity::Unipolar => c,
            Polarity::Bipolar => 2.0 * c - 1.0,
        };
        self.amount * shaped
    }
}

/// Validates a whole route list.
pub fn validate_routes(routes: &[Route]) -> Result<(), String> {
    if routes.len() > MAX_ROUTES {
        return Err(format!("{} routes, at most {MAX_ROUTES}", routes.len()));
    }
    for r in routes {
        r.validate()?;
    }
    Ok(())
}

/// Smoothed, normalized feature values the matrix reads. Levels include the
/// sensitivity offset; all values are finite and within their native range.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SourceValues(pub [f64; 21]);

impl SourceValues {
    #[inline]
    pub fn get(&self, s: Source) -> f64 {
        self.0[s as usize]
    }

    /// Instantaneous (unsmoothed) normalized values of a frame.
    /// `sensitivity_db` shifts the level features only.
    pub fn from_frame(f: &FeatureFrame, sensitivity_db: f64) -> SourceValues {
        let level = |db: f32| ((db as f64 + sensitivity_db + 72.0) / 66.0).clamp(0.0, 1.0);
        let mut v = [0.0; 21];
        v[Source::Rms as usize] = level(f.rms_db);
        v[Source::Peak as usize] = level(f.peak_db);
        for b in 0..7 {
            v[Source::Sub as usize + b] = level(f.band_db[b]);
        }
        v[Source::Centroid as usize] = f.centroid as f64;
        v[Source::Spread as usize] = f.spread as f64;
        v[Source::Entropy as usize] = f.entropy as f64;
        v[Source::Flux as usize] = f.flux as f64;
        v[Source::Onset as usize] = f.onset as f64;
        // Pitch is reported as log-frequency over 50 Hz … 2 kHz and pulled
        // to the neutral midpoint as confidence falls: no invented notes.
        let conf = f.pitch_confidence as f64;
        let p = if f.pitch_hz > 0.0 { ((f.pitch_hz as f64 / 50.0).log2() / 40f64.log2()).clamp(0.0, 1.0) } else { 0.5 };
        v[Source::Pitch as usize] = 0.5 + (p - 0.5) * conf;
        v[Source::PitchConfidence as usize] = conf;
        v[Source::Harmonicity as usize] = f.harmonicity as f64;
        v[Source::Correlation as usize] = f.correlation as f64;
        v[Source::Width as usize] = f.width as f64;
        v[Source::Balance as usize] = f.balance as f64;
        v[Source::Evolution as usize] = f.evolution as f64;
        for x in v.iter_mut() {
            if !x.is_finite() {
                *x = 0.0;
            }
        }
        SourceValues(v)
    }

    /// The neutral values (silence).
    pub fn neutral() -> SourceValues {
        let mut v = [0.0; 21];
        v[Source::Centroid as usize] = 0.5;
        v[Source::Pitch as usize] = 0.5;
        SourceValues(v)
    }
}

/// Per-route smoothing state and the evaluated destination offsets.
#[derive(Clone, Debug, Default)]
pub struct Matrix {
    smoothed: [f64; MAX_ROUTES],
    initialized: bool,
}

/// Evaluated offsets per destination, in normalized units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DestOffsets(pub [f64; DEST_COUNT]);

impl DestOffsets {
    #[inline]
    pub fn get(&self, d: Dest) -> f64 {
        self.0[d.index()]
    }
}

impl Matrix {
    pub fn reset(&mut self) {
        self.smoothed = [0.0; MAX_ROUTES];
        self.initialized = false;
    }

    /// Advances the route smoothers by `dt` seconds toward the targets for
    /// `sources` and returns the summed offsets. `gain` is
    /// `audio_amount × reactive gain`; `stereo` is `stereo_influence`.
    /// Unsupported destinations contribute 0 but keep their state.
    pub fn evaluate(
        &mut self,
        routes: &[Route],
        sources: &SourceValues,
        dt: f64,
        gain: f64,
        stereo: f64,
        scene: SceneId,
        variant: usize,
    ) -> DestOffsets {
        let mut out = DestOffsets::default();
        for (i, r) in routes.iter().take(MAX_ROUTES).enumerate() {
            let mut target = r.target(sources.get(r.source));
            if r.source.is_stereo() {
                target *= stereo;
            }
            let tau = r.response_s.clamp(RESPONSE_MIN_S, RESPONSE_MAX_S);
            let a = if self.initialized { 1.0 - (-dt.max(0.0) / tau).exp() } else { 1.0 };
            self.smoothed[i] += a * (target - self.smoothed[i]);
            if r.dest.applies(scene, variant) {
                out.0[r.dest.index()] += self.smoothed[i] * gain;
            }
        }
        self.initialized = true;
        for v in out.0.iter_mut() {
            if !v.is_finite() {
                *v = 0.0;
            }
        }
        out
    }

    /// Current smoothed contribution of route `i` (for the editor).
    pub fn route_value(&self, i: usize) -> f64 {
        self.smoothed.get(i).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_monotone_and_bounded() {
        for c in [Curve::Linear, Curve::Smooth, Curve::SoftLog] {
            let mut prev = -1.0;
            for k in 0..=100 {
                let y = c.apply(k as f64 / 100.0);
                assert!((0.0..=1.0).contains(&y) && y >= prev);
                prev = y;
            }
            assert_eq!(c.apply(0.0), 0.0);
            assert!((c.apply(1.0) - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn validation_rejects_out_of_range() {
        assert!(Route::new(Source::Rms, Dest::Exposure, 1.5, 1.0).validate().is_err());
        assert!(Route::new(Source::Rms, Dest::Exposure, 0.5, 0.0).validate().is_err());
        assert!(Route::new(Source::Rms, Dest::Exposure, f64::NAN, 1.0).validate().is_err());
        assert!(validate_routes(&[Route::new(Source::Rms, Dest::Exposure, 0.5, 1.0); 13]).is_err());
    }
}
