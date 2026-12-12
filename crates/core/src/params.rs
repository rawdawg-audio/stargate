//! The one parameter schema (TDD §6).
//!
//! Every consumer derives from [`DESCRIPTORS`]: the state format, CLAP
//! (plain values), VST3 (normalized values through
//! [`ParamDesc::to_normalized`] / [`ParamDesc::to_plain`]), the editor and the
//! simulation. Values are stored in **plain** (physical) units everywhere.
//! IDs (1…24) and keys are append-only and never repurposed (ADR 0001);
//! `stable_schema_snapshot` pins them.
//!
//! No parameter changes audio. Every one of them only steers analysis,
//! mapping or rendering; `bypass` only stops the analysis capture.

use crate::scenes::{SceneId, SCENE_COUNT, VARIANT_SLOTS};
use std::fmt::Write as _;

/// Number of parameters.
pub const PARAM_COUNT: usize = 24;

/// Stable parameter identity. The discriminant is the index into
/// [`DESCRIPTORS`]; the host-visible numeric ID is [`ParamId::id`] (1…24).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum ParamId {
    Scene = 0,
    Variant = 1,
    Sensitivity = 2,
    Responsiveness = 3,
    AudioAmount = 4,
    Motion = 5,
    Travel = 6,
    Zoom = 7,
    Scale = 8,
    Detail = 9,
    CurvatureRadius = 10,
    Symmetry = 11,
    Deformation = 12,
    DimensionRotation = 13,
    Density = 14,
    Hue = 15,
    Palette = 16,
    Exposure = 17,
    Bloom = 18,
    Feedback = 19,
    StereoInfluence = 20,
    Seed = 21,
    PauseVisual = 22,
    Bypass = 23,
}

impl ParamId {
    /// Every parameter in schema order.
    pub const ALL: [ParamId; PARAM_COUNT] = [
        ParamId::Scene,
        ParamId::Variant,
        ParamId::Sensitivity,
        ParamId::Responsiveness,
        ParamId::AudioAmount,
        ParamId::Motion,
        ParamId::Travel,
        ParamId::Zoom,
        ParamId::Scale,
        ParamId::Detail,
        ParamId::CurvatureRadius,
        ParamId::Symmetry,
        ParamId::Deformation,
        ParamId::DimensionRotation,
        ParamId::Density,
        ParamId::Hue,
        ParamId::Palette,
        ParamId::Exposure,
        ParamId::Bloom,
        ParamId::Feedback,
        ParamId::StereoInfluence,
        ParamId::Seed,
        ParamId::PauseVisual,
        ParamId::Bypass,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Host-visible stable numeric ID (1…24, TDD §6).
    #[inline]
    pub const fn id(self) -> u32 {
        self as u32 + 1
    }

    #[inline]
    pub fn from_id(id: u32) -> Option<ParamId> {
        let index = id.checked_sub(1)? as usize;
        ParamId::ALL.get(index).copied()
    }

    pub fn from_key(key: &str) -> Option<ParamId> {
        DESCRIPTORS.iter().find(|d| d.key == key).map(|d| d.id)
    }

    #[inline]
    pub fn desc(self) -> &'static ParamDesc {
        &DESCRIPTORS[self as usize]
    }
}

/// How a plain value maps to the normalized `0..=1` range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mapping {
    /// `plain = min + n * (max - min)`.
    Linear,
    /// `plain = min * (max / min)^n`.
    Log,
}

/// Value kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Float,
    /// Exact integer (seed).
    Int,
    /// Stable enumeration (scene, variant, palette).
    Enum,
    Bool,
}

/// Editor and host grouping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Scene,
    Audio,
    Motion,
    Geometry,
    Look,
    Utility,
}

/// Unit, used for text formatting and parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    None,
    Percent,
    Decibels,
    Seconds,
    Degrees,
    Ev,
    Multiplier,
}

/// Everything known about one parameter.
#[derive(Clone, Copy, Debug)]
pub struct ParamDesc {
    pub id: ParamId,
    /// Stable key in state and preset documents.
    pub key: &'static str,
    /// Name shown by hosts and the editor.
    pub label: &'static str,
    pub kind: Kind,
    pub unit: Unit,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub mapping: Mapping,
    pub group: Group,
    pub decimals: u8,
    /// Host automation allowed. Every parameter here is automatable; the
    /// flag exists so the adapters derive host flags from the schema.
    pub automatable: bool,
    /// The standard host bypass flag.
    pub is_bypass: bool,
    pub tooltip: &'static str,
}

/// Names of the eight stable palettes (index = plain value).
pub const PALETTE_NAMES: [&str; 8] =
    ["Deep indigo / cyan / gold", "Ember", "Glacier", "Aurora", "Monolith", "Nebula violet", "Solar", "Abyssal green"];

const fn p(
    id: ParamId,
    key: &'static str,
    label: &'static str,
    kind: Kind,
    unit: Unit,
    range: (f64, f64, f64),
    mapping: Mapping,
    group: Group,
    decimals: u8,
    tooltip: &'static str,
) -> ParamDesc {
    ParamDesc {
        id,
        key,
        label,
        kind,
        unit,
        min: range.0,
        max: range.1,
        default: range.2,
        mapping,
        group,
        decimals,
        automatable: true,
        is_bypass: matches!(id, ParamId::Bypass),
        tooltip,
    }
}

use Group as G;
use Kind as K;
use Mapping::{Linear, Log};
use ParamId as P;
use Unit as U;

/// The schema, in ID order.
pub static DESCRIPTORS: [ParamDesc; PARAM_COUNT] = [
    p(
        P::Scene,
        "scene",
        "Scene",
        K::Enum,
        U::None,
        (0.0, (SCENE_COUNT - 1) as f64, 0.0),
        Linear,
        G::Scene,
        0,
        "Geometry engine. Changing it fades through dark (comfort) and resets the camera.",
    ),
    p(
        P::Variant,
        "variant",
        "Variant",
        K::Enum,
        U::None,
        (0.0, (VARIANT_SLOTS - 1) as f64, 0.0),
        Linear,
        G::Scene,
        0,
        "Variant of the current engine. Values beyond the engine's variants are clamped (shown in the editor).",
    ),
    p(
        P::Sensitivity,
        "sensitivity",
        "Sensitivity",
        K::Float,
        U::Decibels,
        (-24.0, 24.0, 0.0),
        Linear,
        G::Audio,
        1,
        "Input gain of the analysis only (the audio is never changed).",
    ),
    p(
        P::Responsiveness,
        "responsiveness",
        "Reactivity",
        K::Float,
        U::Seconds,
        (0.05, 20.0, 2.5),
        Log,
        G::Audio,
        2,
        "Release time of the feature smoothing: short reacts to rhythm, long follows drones and tails.",
    ),
    p(
        P::AudioAmount,
        "audio_amount",
        "Audio Amount",
        K::Float,
        U::Percent,
        (0.0, 100.0, 65.0),
        Linear,
        G::Audio,
        0,
        "Master of every audio modulation route. 0 leaves only the autonomous motion.",
    ),
    p(
        P::Motion,
        "motion",
        "Motion",
        K::Float,
        U::Multiplier,
        (0.0, 2.0, 0.35),
        Linear,
        G::Motion,
        2,
        "Speed of the autonomous scene motion.",
    ),
    p(
        P::Travel,
        "travel",
        "Travel",
        K::Float,
        U::None,
        (-1.0, 1.0, 0.15),
        Linear,
        G::Motion,
        2,
        "Signed camera velocity along the scene's path (geodesic in curved scenes).",
    ),
    p(
        P::Zoom,
        "zoom",
        "Zoom",
        K::Float,
        U::Multiplier,
        (0.25, 4.0, 1.0),
        Log,
        G::Motion,
        2,
        "Camera zoom (field of view or 2D magnification).",
    ),
    p(
        P::Scale,
        "scale",
        "Scale",
        K::Float,
        U::Multiplier,
        (0.25, 8.0, 1.0),
        Log,
        G::Geometry,
        2,
        "Scene-specific scale (see the tooltip in the editor for its meaning in the current scene).",
    ),
    p(
        P::Detail,
        "detail",
        "Detail",
        K::Float,
        U::Percent,
        (0.0, 100.0, 55.0),
        Linear,
        G::Geometry,
        0,
        "Scene detail within the quality tier's hard caps (iterations, steps, tessellation).",
    ),
    p(
        P::CurvatureRadius,
        "curvature_radius",
        "Curvature Radius",
        K::Float,
        U::Multiplier,
        (0.5, 8.0, 1.0),
        Log,
        G::Geometry,
        2,
        "Radius R of the curved space: K = −1/R² (hyperbolic) or +1/R² (spherical). Curved scenes only.",
    ),
    p(
        P::Symmetry,
        "symmetry",
        "Symmetry",
        K::Float,
        U::Percent,
        (0.0, 100.0, 50.0),
        Linear,
        G::Geometry,
        0,
        "Scene-specific symmetry control.",
    ),
    p(
        P::Deformation,
        "deformation",
        "Deformation",
        K::Float,
        U::Percent,
        (0.0, 100.0, 20.0),
        Linear,
        G::Geometry,
        0,
        "Scene-specific bounded deformation.",
    ),
    p(
        P::DimensionRotation,
        "dimension_rotation",
        "Dimension Rotation",
        K::Float,
        U::None,
        (-1.0, 1.0, 0.2),
        Linear,
        G::Geometry,
        2,
        "Rotation through the fourth dimension (Hyperspace, Spherical Continuum, phason of the cut-and-project tiling).",
    ),
    p(
        P::Density,
        "density",
        "Density",
        K::Float,
        U::Percent,
        (0.0, 100.0, 45.0),
        Linear,
        G::Geometry,
        0,
        "Scene-specific density (fog, ribbons, walls, trails).",
    ),
    p(P::Hue, "hue", "Hue", K::Float, U::Degrees, (0.0, 360.0, 215.0), Linear, G::Look, 0, "Hue rotation of the palette."),
    p(
        P::Palette,
        "palette",
        "Palette",
        K::Enum,
        U::None,
        (0.0, 7.0, 0.0),
        Linear,
        G::Look,
        0,
        "One of eight original procedural palettes.",
    ),
    p(P::Exposure, "exposure", "Exposure", K::Float, U::Ev, (-4.0, 3.0, -0.5), Linear, G::Look, 1, "Exposure before tone mapping."),
    p(P::Bloom, "bloom", "Bloom", K::Float, U::Percent, (0.0, 100.0, 25.0), Linear, G::Look, 0, "Restrained glow around bright structure."),
    p(
        P::Feedback,
        "feedback",
        "Feedback",
        K::Float,
        U::Percent,
        (0.0, 92.0, 12.0),
        Linear,
        G::Look,
        0,
        "Blend of the previous frame (visual persistence), at most 92%.",
    ),
    p(
        P::StereoInfluence,
        "stereo_influence",
        "Stereo Influence",
        K::Float,
        U::Percent,
        (0.0, 100.0, 35.0),
        Linear,
        G::Audio,
        0,
        "How much stereo width, balance and correlation shape the scene.",
    ),
    p(
        P::Seed,
        "seed",
        "Seed",
        K::Int,
        U::None,
        (0.0, 65535.0, 2001.0),
        Linear,
        G::Utility,
        0,
        "Deterministic seed: starting phase of the autonomous motion, particle and patch placement, grain.",
    ),
    p(
        P::PauseVisual,
        "pause_visual",
        "Pause Visuals",
        K::Bool,
        U::None,
        (0.0, 1.0, 0.0),
        Linear,
        G::Utility,
        0,
        "Freezes the visual simulation. Audio is never paused.",
    ),
    p(
        P::Bypass,
        "bypass",
        "Bypass",
        K::Bool,
        U::None,
        (0.0, 1.0, 0.0),
        Linear,
        G::Utility,
        0,
        "Host bypass: audio passes identically (as always) and the analysis capture stops.",
    ),
];

impl ParamDesc {
    pub fn is_stepped(&self) -> bool {
        !matches!(self.kind, Kind::Float)
    }

    /// Number of steps for a stepped parameter (VST3 `stepCount`).
    pub fn step_count(&self) -> u32 {
        if self.is_stepped() {
            (self.max - self.min).round() as u32
        } else {
            0
        }
    }

    /// Validates and canonicalizes a plain value: `None` if non-finite,
    /// otherwise clamped and, for stepped kinds, rounded.
    pub fn sanitize_plain(&self, v: f64) -> Option<f64> {
        if !v.is_finite() {
            return None;
        }
        let v = v.clamp(self.min, self.max);
        Some(if self.is_stepped() { v.round() } else { v })
    }

    pub fn to_normalized(&self, plain: f64) -> f64 {
        let v = if plain.is_finite() { plain.clamp(self.min, self.max) } else { self.default };
        let n = match self.mapping {
            Mapping::Linear => (v - self.min) / (self.max - self.min),
            Mapping::Log => (v / self.min).ln() / (self.max / self.min).ln(),
        };
        n.clamp(0.0, 1.0)
    }

    pub fn to_plain(&self, normalized: f64) -> f64 {
        let n = if normalized.is_finite() { normalized.clamp(0.0, 1.0) } else { self.to_normalized(self.default) };
        let v = match self.mapping {
            Mapping::Linear => self.min + n * (self.max - self.min),
            Mapping::Log => self.min * (self.max / self.min).powf(n),
        };
        let v = v.clamp(self.min, self.max);
        if self.is_stepped() {
            v.round()
        } else {
            round_sig(v)
        }
    }

    /// Human-readable value text.
    pub fn format_plain(&self, v: f64) -> String {
        let mut s = String::new();
        match (self.id, self.kind) {
            (ParamId::Scene, _) => {
                let i = v.round().clamp(0.0, (SCENE_COUNT - 1) as f64) as usize;
                s.push_str(SceneId::ALL[i].name());
            }
            (ParamId::Palette, _) => {
                let i = v.round().clamp(0.0, 7.0) as usize;
                s.push_str(PALETTE_NAMES[i]);
            }
            (_, Kind::Bool) => s.push_str(if v >= 0.5 { "On" } else { "Off" }),
            (_, Kind::Enum) | (_, Kind::Int) => {
                let _ = write!(s, "{}", v.round() as i64);
            }
            _ => {
                let d = self.decimals as usize;
                let _ = match self.unit {
                    Unit::None => write!(s, "{v:.d$}"),
                    Unit::Percent => write!(s, "{v:.d$} %"),
                    Unit::Decibels => write!(s, "{v:+.d$} dB"),
                    Unit::Seconds => write!(s, "{v:.d$} s"),
                    Unit::Degrees => write!(s, "{v:.d$}°"),
                    Unit::Ev => write!(s, "{v:+.d$} EV"),
                    Unit::Multiplier => write!(s, "×{v:.d$}"),
                };
            }
        }
        s
    }

    /// Parses value text (with or without unit) back to a plain value.
    pub fn parse_plain(&self, text: &str) -> Option<f64> {
        let t = text.trim();
        if self.id == ParamId::Scene {
            if let Some(s) = SceneId::ALL.iter().find(|s| s.name().eq_ignore_ascii_case(t)) {
                return Some(s.index() as f64);
            }
        }
        if self.id == ParamId::Palette {
            if let Some(i) = PALETTE_NAMES.iter().position(|n| n.eq_ignore_ascii_case(t)) {
                return Some(i as f64);
            }
        }
        if self.kind == Kind::Bool {
            match t.to_ascii_lowercase().as_str() {
                "on" | "true" | "yes" => return Some(1.0),
                "off" | "false" | "no" => return Some(0.0),
                _ => {}
            }
        }
        let num: String =
            t.trim_start_matches('×').chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')).collect();
        let v: f64 = num.parse().ok()?;
        self.sanitize_plain(v)
    }
}

/// Rounds to 12 significant digits so hosts read back what they set
/// (normalized ↔ plain round trips are otherwise off in the last bits).
pub fn round_sig(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let mag = v.abs().log10().floor() as i32;
    let scale = 10f64.powi(11 - mag);
    if !scale.is_finite() || scale == 0.0 {
        return v;
    }
    let r = (v * scale).round() / scale;
    if r.is_finite() {
        r
    } else {
        v
    }
}

/// A complete set of plain parameter values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamValues(pub [f64; PARAM_COUNT]);

impl Default for ParamValues {
    fn default() -> Self {
        ParamValues(std::array::from_fn(|i| DESCRIPTORS[i].default))
    }
}

impl ParamValues {
    #[inline]
    pub fn get(&self, id: ParamId) -> f64 {
        self.0[id.index()]
    }

    /// Sets a plain value after sanitizing it; non-finite values are ignored.
    pub fn set(&mut self, id: ParamId, plain: f64) {
        if let Some(v) = id.desc().sanitize_plain(plain) {
            self.0[id.index()] = v;
        }
    }

    pub fn normalized(&self, id: ParamId) -> f64 {
        id.desc().to_normalized(self.get(id))
    }

    pub fn scene(&self) -> SceneId {
        SceneId::ALL[(self.get(ParamId::Scene).round() as usize).min(SCENE_COUNT - 1)]
    }

    /// The variant actually rendered: the stored value clamped to the
    /// current engine's domain.
    pub fn effective_variant(&self) -> usize {
        self.scene().clamp_variant(self.get(ParamId::Variant).round().max(0.0) as usize)
    }

    pub fn flag(&self, id: ParamId) -> bool {
        self.get(id) >= 0.5
    }

    pub fn seed(&self) -> u32 {
        self.get(ParamId::Seed).round().clamp(0.0, 65535.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_keys_and_order_match_the_tdd() {
        let expected = [
            (1, "scene"),
            (2, "variant"),
            (3, "sensitivity"),
            (4, "responsiveness"),
            (5, "audio_amount"),
            (6, "motion"),
            (7, "travel"),
            (8, "zoom"),
            (9, "scale"),
            (10, "detail"),
            (11, "curvature_radius"),
            (12, "symmetry"),
            (13, "deformation"),
            (14, "dimension_rotation"),
            (15, "density"),
            (16, "hue"),
            (17, "palette"),
            (18, "exposure"),
            (19, "bloom"),
            (20, "feedback"),
            (21, "stereo_influence"),
            (22, "seed"),
            (23, "pause_visual"),
            (24, "bypass"),
        ];
        for (i, (id, key)) in expected.iter().enumerate() {
            let d = &DESCRIPTORS[i];
            assert_eq!(d.id.index(), i);
            assert_eq!(d.id.id(), *id);
            assert_eq!(d.key, *key);
            assert_eq!(ParamId::from_id(*id), Some(d.id));
            assert_eq!(ParamId::from_key(key), Some(d.id));
            assert!(d.min < d.max && d.default >= d.min && d.default <= d.max, "{key}");
        }
        assert_eq!(ParamId::from_id(0), None);
        assert_eq!(ParamId::from_id(25), None);
        assert!(DESCRIPTORS.iter().filter(|d| d.is_bypass).count() == 1);
    }

    #[test]
    fn normalized_round_trip_and_log_mapping() {
        for d in DESCRIPTORS.iter() {
            for k in 0..=20 {
                let n = k as f64 / 20.0;
                let plain = d.to_plain(n);
                let back = d.to_plain(d.to_normalized(plain));
                assert!((plain - back).abs() <= 1e-9 * plain.abs().max(1.0), "{} {plain} {back}", d.key);
            }
            assert_eq!(d.to_plain(f64::NAN), d.to_plain(d.to_normalized(d.default)));
            assert_eq!(d.sanitize_plain(f64::INFINITY), None);
        }
        let r = ParamId::Responsiveness.desc();
        assert!((r.to_plain(0.5) - (0.05f64 * 20.0).sqrt()).abs() < 1e-9);
    }

    #[test]
    fn text_round_trip() {
        for d in DESCRIPTORS.iter() {
            let text = d.format_plain(d.default);
            let back = d.parse_plain(&text).unwrap_or_else(|| panic!("{}: '{text}'", d.key));
            let tol = 10f64.powi(-(d.decimals as i32)) * 0.51;
            assert!((back - d.default).abs() <= tol, "{} '{text}' -> {back}", d.key);
        }
        assert_eq!(ParamId::Scene.desc().parse_plain("Hyperspace"), Some(6.0));
        assert_eq!(ParamId::Bypass.desc().parse_plain("on"), Some(1.0));
    }

    #[test]
    fn variant_is_clamped_to_the_scene() {
        let mut v = ParamValues::default();
        v.set(ParamId::Scene, 6.0);
        v.set(ParamId::Variant, 15.0);
        assert_eq!(v.effective_variant(), 4);
        v.set(ParamId::Scene, 2.0);
        assert_eq!(v.effective_variant(), 8);
    }
}
