//! Factory presets (TDD §7) and the default modulation matrix.
//!
//! The values are tuning seeds checked against rendered sequences of the
//! project's own synthetic fixtures (`cargo xtask visual-smoke`), not
//! claims of quality. Every engine has at least one preset; every variant
//! is reachable directly through the `variant` parameter.

use crate::modulation::{Curve, Dest, Route, Source};
use crate::params::{ParamId, ParamValues};
use crate::scenes::SceneId;
use crate::state::Preset;

/// The default routes of a new instance and of version-2 documents that
/// omit `routes`.
pub fn default_routes() -> Vec<Route> {
    legacy_default_routes()
}

/// The default routes of release v0.2.0 (TDD §4 "suggested default
/// mapping"): what a version-1 document without `routes` meant.
pub fn legacy_default_routes() -> Vec<Route> {
    vec![
        Route::new(Source::Sub, Dest::Scale, 0.30, 1.5),
        Route::new(Source::LowMid, Dest::Density, 0.35, 1.0),
        Route::new(Source::HighMid, Dest::Detail, 0.25, 1.0),
        Route::new(Source::Rms, Dest::Exposure, 0.30, 0.5),
        Route::new(Source::Centroid, Dest::Warmth, 0.45, 2.0).bipolar(),
        Route::new(Source::Entropy, Dest::Complexity, 0.40, 2.0),
        Route::new(Source::Onset, Dest::Ripple, 0.45, 0.3).curve(Curve::Linear),
        Route::new(Source::Evolution, Dest::Travel, 0.20, 3.0),
    ]
}

/// One factory preset.
#[derive(Debug)]
pub struct FactoryPreset {
    pub name: &'static str,
    pub scene: SceneId,
    pub variant: usize,
    pub character: &'static str,
    /// Parameter overrides on top of the defaults.
    pub set: &'static [(ParamId, f64)],
    pub routes: fn() -> Vec<Route>,
}

impl FactoryPreset {
    pub fn values(&self) -> ParamValues {
        let mut v = ParamValues::default();
        v.select_scene(self.scene);
        v.set(ParamId::Variant, self.variant as f64);
        for (id, x) in self.set {
            v.set(*id, *x);
        }
        v
    }

    pub fn preset(&self) -> Preset {
        Preset { name: self.name.to_owned(), params: self.values(), routes: (self.routes)() }
    }
}

use ParamId as P;
use SceneId as S;

fn r_beyond() -> Vec<Route> {
    vec![
        Route::new(Source::Sub, Dest::Scale, 0.35, 1.5),
        Route::new(Source::Centroid, Dest::Warmth, 0.55, 2.0).bipolar(),
        Route::new(Source::Evolution, Dest::Travel, 0.30, 3.0),
        Route::new(Source::Rms, Dest::Exposure, 0.25, 0.6),
        Route::new(Source::HighMid, Dest::Detail, 0.25, 1.0),
        Route::new(Source::Onset, Dest::Ripple, 0.35, 0.4).curve(Curve::Linear),
        // Revised in 0.2: a chord change displaces the planes.
        Route::new(Source::MusicalChange, Dest::Deformation, 0.35, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_europa() -> Vec<Route> {
    vec![
        Route::new(Source::Pitch, Dest::Hue, 0.18, 3.0).bipolar(),
        Route::new(Source::Harmonicity, Dest::Symmetry, 0.35, 2.0),
        Route::new(Source::Bass, Dest::Deformation, 0.30, 2.0),
        Route::new(Source::Rms, Dest::Exposure, 0.25, 0.8),
        Route::new(Source::Entropy, Dest::Complexity, 0.35, 2.0),
        Route::new(Source::Width, Dest::Rotation, 0.25, 3.0),
        // Revised in 0.2: attacks perturb c (the set itself shivers) and
        // send a ripple through the orbit traps (the release preset
        // answered no onset).
        Route::new(Source::Onset, Dest::Deformation, 0.4, 0.05).curve(Curve::Linear),
        Route::new(Source::Onset, Dest::Ripple, 0.6, 0.05).curve(Curve::Linear),
    ]
}
fn r_bulb() -> Vec<Route> {
    vec![
        Route::new(Source::Bass, Dest::Scale, 0.25, 1.5),
        Route::new(Source::Entropy, Dest::Detail, 0.35, 2.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.40, 2.0).bipolar(),
        Route::new(Source::Rms, Dest::Exposure, 0.25, 0.6),
        Route::new(Source::Harmonicity, Dest::Symmetry, 0.30, 2.0),
        Route::new(Source::Onset, Dest::Ripple, 0.30, 0.4),
        // Revised in 0.2: a chord change twists the spherical angles.
        Route::new(Source::MusicalChange, Dest::Deformation, 0.3, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_cathedral() -> Vec<Route> {
    // Revised in 0.2: chord and note changes reshape the folds (sphere-fold
    // radius, box-fold limit by register); dynamics light the gilded edges.
    vec![
        Route::new(Source::MusicalChange, Dest::Deformation, 0.35, 0.15),
        Route::new(Source::Register, Dest::Symmetry, 0.3, 0.4).bipolar(),
        Route::new(Source::Sub, Dest::Scale, 0.15, 0.6),
        Route::new(Source::LowMid, Dest::Density, 0.30, 0.5),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
        Route::new(Source::Dynamics, Dest::Pulse, 0.8, 0.05).curve(Curve::Linear),
        Route::new(Source::Evolution, Dest::Travel, 0.25, 4.0),
        Route::new(Source::Balance, Dest::Asymmetry, 0.50, 1.5).bipolar(),
    ]
}
fn r_euclid() -> Vec<Route> {
    vec![
        Route::new(Source::Sub, Dest::Curvature, 0.30, 2.0),
        Route::new(Source::LowMid, Dest::Deformation, 0.35, 1.5),
        Route::new(Source::Evolution, Dest::Travel, 0.30, 3.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.40, 2.0).bipolar(),
        Route::new(Source::Rms, Dest::Exposure, 0.25, 0.6),
        Route::new(Source::HighMid, Dest::Symmetry, 0.25, 1.0),
        // Revised in 0.2: a chord change bends the plane itself.
        Route::new(Source::MusicalChange, Dest::Curvature, 0.3, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_horizon() -> Vec<Route> {
    vec![
        Route::new(Source::Sub, Dest::Curvature, 0.25, 2.5),
        Route::new(Source::Width, Dest::Rotation, 0.40, 2.0),
        Route::new(Source::LowMid, Dest::Scale, 0.25, 1.5),
        Route::new(Source::Centroid, Dest::Warmth, 0.45, 2.0).bipolar(),
        Route::new(Source::Rms, Dest::Exposure, 0.25, 0.8),
        Route::new(Source::Evolution, Dest::Travel, 0.25, 3.0),
        // Revised in 0.2: a chord change changes the radius of the 3-sphere.
        Route::new(Source::MusicalChange, Dest::Curvature, 0.3, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_fourth() -> Vec<Route> {
    vec![
        Route::new(Source::Bass, Dest::Rotation, 0.35, 1.5),
        Route::new(Source::Harmonicity, Dest::Symmetry, 0.30, 2.0),
        Route::new(Source::HighMid, Dest::Detail, 0.30, 1.0),
        Route::new(Source::Rms, Dest::Density, 0.30, 0.6),
        Route::new(Source::Centroid, Dest::Warmth, 0.40, 2.0).bipolar(),
        Route::new(Source::Onset, Dest::Deformation, 0.40, 0.3).curve(Curve::Linear),
        // Revised in 0.2: a chord change moves the 4D eye and turns the
        // w-planes faster.
        Route::new(Source::MusicalChange, Dest::Scale, 0.3, 0.05).curve(Curve::Linear),
        Route::new(Source::MusicalChange, Dest::Rotation, 0.4, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_mobius() -> Vec<Route> {
    vec![
        Route::new(Source::LowMid, Dest::Density, 0.40, 1.0),
        Route::new(Source::Bass, Dest::Deformation, 0.30, 1.5),
        Route::new(Source::Centroid, Dest::Warmth, 0.45, 2.0).bipolar(),
        Route::new(Source::Evolution, Dest::Travel, 0.30, 3.0),
        Route::new(Source::Rms, Dest::Exposure, 0.20, 0.6),
        // Revised in 0.2: a chord change ripples the surface.
        Route::new(Source::MusicalChange, Dest::Deformation, 0.4, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_klein() -> Vec<Route> {
    vec![
        Route::new(Source::Sub, Dest::Scale, 0.20, 2.0),
        Route::new(Source::LowMid, Dest::Density, 0.30, 1.0),
        Route::new(Source::Width, Dest::Rotation, 0.30, 2.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.40, 2.0).bipolar(),
        Route::new(Source::Onset, Dest::Ripple, 0.35, 0.4),
        // Revised in 0.2: a chord change ripples the surface.
        Route::new(Source::MusicalChange, Dest::Deformation, 0.4, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_stairway() -> Vec<Route> {
    // Revised in 0.2: the endless climb surges with each new chord; the
    // structures' edges pulse with the dynamics; bass reshapes the rise.
    vec![
        Route::new(Source::Evolution, Dest::Travel, 0.35, 3.0),
        Route::new(Source::MusicalChange, Dest::Travel, 0.4, 0.05).curve(Curve::Linear),
        Route::new(Source::Bass, Dest::Deformation, 0.25, 0.5),
        Route::new(Source::Dynamics, Dest::Pulse, 0.8, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.4, 0.15),
        Route::new(Source::Rms, Dest::Exposure, 0.15, 0.3),
        Route::new(Source::LowMid, Dest::Density, 0.25, 0.5),
    ]
}
fn r_crystal() -> Vec<Route> {
    vec![
        // Chord changes raise districts and surge the glide; dynamics pulse
        // the edges; the spectrum moves the colour waves.
        Route::new(Source::MusicalChange, Dest::Deformation, 0.4, 0.1).curve(Curve::Linear),
        Route::new(Source::MusicalChange, Dest::Travel, 0.6, 0.05).curve(Curve::Linear),
        Route::new(Source::Dynamics, Dest::Pulse, 0.9, 0.05).curve(Curve::Linear),
        Route::new(Source::HighAttack, Dest::Ripple, 0.3, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
        Route::new(Source::Register, Dest::ColorSpread, 0.4, 0.3).bipolar(),
        Route::new(Source::Bass, Dest::Density, 0.3, 0.2),
        Route::new(Source::Evolution, Dest::Travel, 0.2, 3.0),
    ]
}
/// Paradox routes (owner brief): bass sets the scale and pushes the
/// travel; chord changes surge the walk (and, in the engine, turn the
/// floating clusters and re-light the systems by pitch class); transients
/// send ripples and pulses along the structures; the spectrum moves the
/// colour; the drone's slow evolution drifts the travel.
fn r_paradox(detail: bool) -> Vec<Route> {
    let mut r = vec![
        Route::new(Source::Bass, Dest::Scale, 0.25, 0.3),
        Route::new(Source::MusicalChange, Dest::Travel, 0.5, 0.05).curve(Curve::Linear),
        Route::new(Source::Dynamics, Dest::Pulse, 0.9, 0.05).curve(Curve::Linear),
        Route::new(Source::HighAttack, Dest::Ripple, 0.45, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
        Route::new(Source::Register, Dest::ColorSpread, 0.35, 0.3).bipolar(),
        Route::new(Source::Evolution, Dest::Travel, 0.2, 3.0),
        Route::new(Source::Rms, Dest::Exposure, 0.12, 0.3),
    ];
    if detail {
        // Spectral complexity sets the recursion's depth / flights' steps.
        r.push(Route::new(Source::ChromaSpread, Dest::Detail, 0.35, 0.6));
    }
    r
}
/// Kaleidoscopic Infinity routes: bass expands the pattern and the travel
/// (in the engine), chord changes step the order N and recolour the layers,
/// peaks light their own layers (direct), transients send ripples.
fn r_kaleido() -> Vec<Route> {
    vec![
        Route::new(Source::Bass, Dest::Scale, -0.25, 0.25),
        Route::new(Source::MusicalChange, Dest::Travel, 0.5, 0.05).curve(Curve::Linear),
        Route::new(Source::Dynamics, Dest::Pulse, 0.9, 0.05).curve(Curve::Linear),
        Route::new(Source::HighAttack, Dest::Ripple, 0.5, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
        Route::new(Source::Register, Dest::Deformation, 0.3, 0.4).bipolar(),
        Route::new(Source::Width, Dest::Rotation, 0.3, 1.5),
        Route::new(Source::ChromaSpread, Dest::Detail, 0.3, 0.6),
    ]
}
/// Cosmic Odyssey routes: the engine itself accelerates the flight with
/// fast level, bass and its attacks and surges on musical changes; these
/// push the Travel control on musical changes, and add glow on accents, ripples on high transients, longer streaks on
/// onsets, nebula volume from the low mids and colour from the spectrum.
fn r_cosmic() -> Vec<Route> {
    vec![
        Route::new(Source::MusicalChange, Dest::Travel, 0.3, 0.05).curve(Curve::Linear),
        Route::new(Source::Dynamics, Dest::Pulse, 0.9, 0.05).curve(Curve::Linear),
        Route::new(Source::HighAttack, Dest::Ripple, 0.5, 0.05).curve(Curve::Linear),
        Route::new(Source::Onset, Dest::Deformation, 0.3, 0.15).curve(Curve::Linear),
        Route::new(Source::LowMid, Dest::Density, 0.3, 1.0),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
        Route::new(Source::Register, Dest::ColorSpread, 0.35, 0.3).bipolar(),
        Route::new(Source::Rms, Dest::Exposure, 0.1, 0.3),
    ]
}
fn r_paradox_detail() -> Vec<Route> {
    r_paradox(true)
}
fn r_paradox_flat() -> Vec<Route> {
    r_paradox(false)
}
fn r_attractor() -> Vec<Route> {
    vec![
        Route::new(Source::Bass, Dest::Scale, 0.20, 3.0),
        Route::new(Source::Rms, Dest::Deformation, 0.30, 1.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.45, 2.0).bipolar(),
        Route::new(Source::LowMid, Dest::Density, 0.30, 1.5),
        Route::new(Source::Width, Dest::Rotation, 0.30, 2.0),
        Route::new(Source::Onset, Dest::Exposure, 0.15, 0.4),
        // Revised in 0.2: a chord change moves the system's parameter
        // (within its chaotic intervals): the orbit reshapes.
        Route::new(Source::MusicalChange, Dest::Scale, 0.2, 0.05).curve(Curve::Linear),
    ]
}
fn r_ocean() -> Vec<Route> {
    vec![
        Route::new(Source::Rms, Dest::Exposure, 0.30, 0.6),
        // Revised in 0.2: the stereo balance tilts the view (the gyroid has
        // no left/right field; the release route did nothing here).
        Route::new(Source::Balance, Dest::Rotation, 0.40, 1.5).bipolar(),
        Route::new(Source::Sub, Dest::Scale, 0.25, 2.0),
        Route::new(Source::LowMid, Dest::Density, 0.35, 1.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.40, 2.0).bipolar(),
        Route::new(Source::Evolution, Dest::Deformation, 0.30, 3.0),
    ]
}
fn r_silence() -> Vec<Route> {
    vec![
        Route::new(Source::Centroid, Dest::Warmth, 0.35, 4.0).bipolar(),
        Route::new(Source::Rms, Dest::Density, 0.20, 2.0),
        Route::new(Source::Harmonicity, Dest::Symmetry, 0.30, 3.0),
        Route::new(Source::Evolution, Dest::Deformation, 0.25, 4.0),
    ]
}
fn r_well() -> Vec<Route> {
    vec![
        Route::new(Source::Bass, Dest::Deformation, 0.40, 1.5),
        Route::new(Source::Sub, Dest::Scale, 0.25, 2.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.40, 2.0).bipolar(),
        Route::new(Source::Rms, Dest::Exposure, 0.20, 0.8),
        // Revised in 0.2: the release route to the left/right field did
        // nothing in this engine; the balance tilts the view instead.
        Route::new(Source::Balance, Dest::Rotation, 0.40, 2.0).bipolar(),
        Route::new(Source::HighMid, Dest::Density, 0.25, 1.0),
        // Revised in 0.2: a chord change widens the Einstein ring.
        Route::new(Source::MusicalChange, Dest::Scale, 0.35, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_before() -> Vec<Route> {
    vec![
        Route::new(Source::Rms, Dest::Exposure, 0.35, 2.0),
        Route::new(Source::Width, Dest::Density, 0.45, 2.0),
        Route::new(Source::Balance, Dest::Asymmetry, 0.50, 2.0).bipolar(),
        Route::new(Source::Evolution, Dest::Travel, 0.20, 5.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.30, 4.0).bipolar(),
        // Revised in 0.2: a chord change displaces the planes.
        Route::new(Source::MusicalChange, Dest::Deformation, 0.35, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}
fn r_liturgy() -> Vec<Route> {
    vec![
        Route::new(Source::Sub, Dest::Curvature, 0.25, 6.0),
        Route::new(Source::Evolution, Dest::Travel, 0.35, 6.0),
        Route::new(Source::LowMid, Dest::Deformation, 0.30, 6.0),
        Route::new(Source::Centroid, Dest::Warmth, 0.40, 6.0).bipolar(),
        Route::new(Source::Rms, Dest::Exposure, 0.20, 6.0),
        Route::new(Source::Harmonicity, Dest::Symmetry, 0.25, 6.0),
        // Revised in 0.2: a chord change bends the plane itself.
        Route::new(Source::MusicalChange, Dest::Curvature, 0.25, 0.05).curve(Curve::Linear),
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.5, 0.1),
    ]
}

fn r_consciousness() -> Vec<Route> {
    vec![
        // Musical structure: a chord or note change surges the travel and
        // breathes the sheets; the register sets the cell spacing.
        Route::new(Source::MusicalChange, Dest::Travel, 0.55, 0.05).curve(Curve::Linear),
        Route::new(Source::MusicalChange, Dest::Deformation, 0.6, 0.05).curve(Curve::Linear),
        Route::new(Source::Bass, Dest::Scale, 0.3, 0.2),
        Route::new(Source::Mid, Dest::Density, 0.35, 0.2),
        // Colour flow and local accents.
        Route::new(Source::SpectralChange, Dest::ColorPhase, 0.6, 0.1),
        Route::new(Source::Dynamics, Dest::Pulse, 0.9, 0.05).curve(Curve::Linear),
        Route::new(Source::HighAttack, Dest::Ripple, 0.4, 0.05).curve(Curve::Linear),
        Route::new(Source::Rms, Dest::Exposure, 0.15, 0.2),
        // Slow layer.
        Route::new(Source::Evolution, Dest::Travel, 0.2, 3.0),
    ]
}

/// The factory presets, in display order: the sixteen of release 0.2.0
/// (names kept; values revised where noted in the character) followed by
/// the 0.2 additions.
pub static FACTORY: [FactoryPreset; 30] = [
    FactoryPreset {
        name: "Beyond the Infinite",
        scene: S::SlitGate,
        variant: 0,
        character: "Indigo/gold ribbons, low speed, sub and centroid, endless forward travel; chords displace the planes and colour the ribbons (revised 0.2)",
        set: &[(P::Palette, 0.0), (P::Motion, 0.3), (P::Travel, 0.3), (P::Hue, 215.0), (P::Density, 50.0), (P::SpectralColor, 45.0)],
        routes: r_beyond,
    },
    FactoryPreset {
        name: "Signal from Europa",
        scene: S::JuliaAbyss,
        variant: 0,
        character: "Icy orbit traps, slow c variation, pitch-confidence hue; attacks shiver the set and ripple the traps (revised 0.2)",
        set: &[(P::Palette, 2.0), (P::Motion, 0.25), (P::Symmetry, 60.0), (P::Hue, 190.0), (P::Detail, 60.0)],
        routes: r_europa,
    },
    FactoryPreset {
        name: "Recursive Revelation",
        scene: S::Mandelbulb,
        variant: 0,
        character: "Softly lit branching volumes, detail from entropy, bass to scale; chords twist the angles and colour the branches (revised 0.2)",
        set: &[(P::Palette, 5.0), (P::Motion, 0.25), (P::Detail, 55.0), (P::Exposure, -0.3), (P::Density, 30.0), (P::SpectralColor, 45.0)],
        routes: r_bulb,
    },
    FactoryPreset {
        name: "Impossible Cathedral",
        scene: S::IfsCathedral,
        variant: 0,
        character: "Arch-like mirrored chambers, slow FOV-safe drift; chords reshape the folds and colour the stone (revised 0.2)",
        set: &[
            (P::Palette, 6.0),
            (P::ResponseProfile, 2.0),
            (P::SpectralColor, 40.0),
            (P::Motion, 0.25),
            (P::Travel, 0.15),
            (P::Detail, 55.0),
            (P::Density, 35.0),
            (P::Bloom, 30.0),
        ],
        routes: r_cathedral,
    },
    FactoryPreset {
        name: "Euclid Was Wrong",
        scene: S::HyperbolicLabyrinth,
        variant: 0,
        character: "Tessellated arches, audio to R and deformation, gentle geodesic travel; chords bend the plane and colour the rooms (revised 0.2)",
        set: &[(P::Palette, 0.0), (P::Travel, 0.2), (P::CurvatureRadius, 1.0), (P::Deformation, 30.0), (P::Hue, 230.0), (P::SpectralColor, 45.0)],
        routes: r_euclid,
    },
    FactoryPreset {
        name: "No End to the Horizon",
        scene: S::SphericalContinuum,
        variant: 0,
        character: "Great-circle navigation, curved-light repeat, warm soft glow; chords change the radius of the space (revised 0.2)",
        set: &[(P::Palette, 6.0), (P::Travel, 0.18), (P::CurvatureRadius, 1.5), (P::Hue, 30.0), (P::Bloom, 30.0)],
        routes: r_horizon,
    },
    FactoryPreset {
        name: "The Fourth Coordinate",
        scene: S::Hyperspace,
        variant: 0,
        character: "Tesseract with selectable higher polytopes, XW/YW rotation; chords move the 4D eye, spin the w-planes and colour the edges (revised 0.2)",
        set: &[(P::Palette, 3.0), (P::DimensionRotation, 0.35), (P::Motion, 0.3), (P::Symmetry, 20.0), (P::Density, 60.0), (P::SpectralColor, 65.0)],
        routes: r_fourth,
    },
    FactoryPreset {
        name: "The Non-Orientable Universe",
        scene: S::OneSidedUniverse,
        variant: 0,
        character: "Travelling coloured markers on a Möbius strip, low-mid to thickness; chords ripple and colour the surface (revised 0.2)",
        set: &[(P::Palette, 1.0), (P::Motion, 0.3), (P::Symmetry, 40.0), (P::Density, 70.0), (P::SpectralColor, 45.0)],
        routes: r_mobius,
    },
    FactoryPreset {
        name: "Klein Paradox",
        scene: S::OneSidedUniverse,
        variant: 1,
        character: "Immersed Klein bottle, visible continuity and self-intersection; chords ripple and colour the surface (revised 0.2)",
        set: &[(P::Palette, 5.0), (P::Motion, 0.25), (P::Symmetry, 30.0), (P::Density, 55.0), (P::Hue, 260.0), (P::SpectralColor, 45.0)],
        routes: r_klein,
    },
    FactoryPreset {
        name: "Stairway to Nowhere",
        scene: S::Paradox,
        variant: 0,
        character: "The Penrose staircase circuit in warm Inferno tones; each chord change surges the climb (revised 0.2)",
        set: &[
            (P::PaletteExtension, 4.0),
            (P::ResponseProfile, 2.0),
            (P::SpectralColor, 65.0),
            (P::Travel, 0.3),
            (P::Bloom, 20.0),
            (P::Deformation, 50.0),
            (P::Detail, 70.0),
            (P::Exposure, -0.3),
        ],
        routes: r_stairway,
    },
    FactoryPreset {
        name: "A Strange Attractor Called Home",
        scene: S::ChaoticAttractor,
        variant: 0,
        character: "Slowly flowing Lorenz trails, stable integration; chords reshape the orbit within its chaotic range (revised 0.2)",
        set: &[(P::Palette, 1.0), (P::Motion, 0.4), (P::Density, 70.0), (P::Detail, 60.0), (P::Feedback, 20.0)],
        routes: r_attractor,
    },
    FactoryPreset {
        name: "Alien Ocean",
        scene: S::GyroidOcean,
        variant: 0,
        character: "Slow drifting gyroid labyrinth in deep green; the drone's chords tint the ribbons (Drone; revised 0.2)",
        set: &[(P::Palette, 7.0), (P::ResponseProfile, 1.0), (P::SpectralColor, 25.0), (P::Travel, 0.15), (P::Density, 40.0), (P::Hue, 160.0)],
        routes: r_ocean,
    },
    FactoryPreset {
        name: "The Geometry of Silence",
        scene: S::Quasicrystal,
        variant: 0,
        character: "Penrose rhombs, minimal motion, soft centroid tint (Drone; deliberately calm)",
        set: &[(P::Palette, 4.0), (P::ResponseProfile, 1.0), (P::Motion, 0.08), (P::Travel, 0.03), (P::Bloom, 15.0), (P::Exposure, -0.8)],
        routes: r_silence,
    },
    FactoryPreset {
        name: "Well of Eternity",
        scene: S::CurvatureWell,
        variant: 0,
        character: "Warped rings, finite lens near the centre, bass deflection; chords widen the ring and colour the disk (revised 0.2)",
        set: &[(P::Palette, 6.0), (P::Motion, 0.25), (P::Deformation, 40.0), (P::Density, 50.0), (P::SpectralColor, 45.0)],
        routes: r_well,
    },
    FactoryPreset {
        name: "Before Creation",
        scene: S::SlitGate,
        variant: 1,
        character: "Nearly dark palette, very slow emergence, wide stereo ribbons; chords colour the ribbons (Drone; revised 0.2)",
        set: &[
            (P::Palette, 4.0),
            (P::Motion, 0.1),
            (P::Travel, 0.06),
            (P::Exposure, -1.6),
            (P::StereoInfluence, 80.0),
            (P::Responsiveness, 6.0),
            (P::ResponseProfile, 1.0),
            (P::SpectralColor, 45.0),
        ],
        routes: r_before,
    },
    FactoryPreset {
        name: "Interstellar Liturgy",
        scene: S::HyperbolicLabyrinth,
        variant: 1,
        character: "Sustained ambient tail, 6 s response, violet/gold arches and depth; chords bend the plane (Drone; revised 0.2)",
        set: &[
            (P::Palette, 5.0),
            (P::ResponseProfile, 1.0),
            (P::Responsiveness, 6.0),
            (P::Travel, 0.12),
            (P::CurvatureRadius, 1.8),
            (P::Hue, 280.0),
            (P::SpectralColor, 45.0),
        ],
        routes: r_liturgy,
    },
    FactoryPreset {
        name: "Ocean of Consciousness",
        scene: S::GyroidOcean,
        variant: 0,
        character:
            "Iridescent gyroid labyrinth; chord changes surge the travel, re-orient the light ribbons and recolour the cells (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 5.0),
            (P::SpectralColor, 55.0),
            (P::ColorCycle, 0.04),
            (P::Travel, 0.6),
            (P::Motion, 0.5),
            (P::Density, 15.0),
            (P::Symmetry, 80.0),
            (P::Zoom, 0.8),
            (P::Bloom, 30.0),
            (P::Exposure, -0.3),
            (P::Feedback, 8.0),
        ],
        routes: r_consciousness,
    },
    FactoryPreset {
        name: "Crystalline Apocalypse",
        scene: S::Quasicrystal,
        variant: 0,
        character: "Penrose crystal city gliding from rooftops to the aperiodic overview; chords redistribute the towers, colour waves sweep each orientation (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 7.0),
            (P::SpectralColor, 50.0),
            (P::Deformation, 85.0),
            (P::Symmetry, 60.0),
            (P::Density, 55.0),
            (P::Travel, 0.4),
            (P::Motion, 0.5),
            (P::Detail, 60.0),
            (P::Bloom, 35.0),
            (P::Exposure, -0.2),
        ],
        routes: r_crystal,
    },
    FactoryPreset {
        name: "Eternal Ascent",
        scene: S::Paradox,
        variant: 0,
        character: "A Penrose staircase circuit in the void, climbing forever; the camera pulls back to show the loop that cannot close (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 1.0),
            (P::SpectralColor, 60.0),
            (P::Travel, 0.4),
            (P::Motion, 0.5),
            (P::Deformation, 60.0),
            (P::Detail, 60.0),
            (P::Density, 35.0),
            (P::Bloom, 35.0),
        ],
        routes: r_paradox_detail,
    },
    FactoryPreset {
        name: "Gravity Has No Authority",
        scene: S::Paradox,
        variant: 2,
        character: "An open frame whose every doorway rolls gravity a quarter turn; floating structures with their own up-axes turn when the chords change (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 5.0),
            (P::SpectralColor, 70.0),
            (P::Travel, 0.45),
            (P::Motion, 0.6),
            (P::Symmetry, 45.0),
            (P::Density, 30.0),
            (P::Bloom, 35.0),
        ],
        routes: r_paradox_flat,
    },
    FactoryPreset {
        name: "The Architecture of Madness",
        scene: S::Paradox,
        variant: 1,
        character: "Walkways closed by a half turn, a tribar that only closes from one place, structures pointing every way; fast and full-spectrum (Performance)",
        set: &[
            (P::ResponseProfile, 3.0),
            (P::PaletteExtension, 7.0),
            (P::SpectralColor, 60.0),
            (P::ColorCycle, 0.05),
            (P::Travel, 0.55),
            (P::Motion, 0.8),
            (P::Density, 25.0),
            (P::Bloom, 40.0),
        ],
        routes: r_paradox_flat,
    },
    FactoryPreset {
        name: "The Recursive Universe",
        scene: S::Paradox,
        variant: 3,
        character: "A spiral through a megastructure that contains smaller copies of itself, level after level, re-expressed without end (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 6.0),
            (P::SpectralColor, 55.0),
            (P::Travel, 0.45),
            (P::Motion, 0.5),
            (P::Detail, 70.0),
            (P::Density, 20.0),
            (P::Bloom, 35.0),
        ],
        routes: r_paradox_detail,
    },
    FactoryPreset {
        name: "Beyond Spatial Intuition",
        scene: S::Paradox,
        variant: 1,
        character: "The half-turn walkways at drone pace: long pull-backs where the tribar lines up and the structures slowly turn (Drone)",
        set: &[
            (P::ResponseProfile, 1.0),
            (P::PaletteExtension, 2.0),
            (P::SpectralColor, 45.0),
            (P::Travel, 0.25),
            (P::Motion, 0.3),
            (P::Density, 40.0),
            (P::Bloom, 30.0),
        ],
        routes: r_paradox_flat,
    },
    FactoryPreset {
        name: "Chromatic Revelation",
        scene: S::KaleidoscopicInfinity,
        variant: 0,
        character: "A full-spectrum mandala of nested mirrored rings; each spectral peak lights its own layer, chords step the symmetry (Performance)",
        set: &[
            (P::ResponseProfile, 3.0),
            (P::PaletteExtension, 1.0),
            (P::SpectralColor, 65.0),
            (P::Symmetry, 40.0),
            (P::Detail, 70.0),
            (P::Travel, 0.4),
            (P::Motion, 0.6),
            (P::DimensionRotation, 0.15),
            (P::Bloom, 40.0),
        ],
        routes: r_kaleido,
    },
    FactoryPreset {
        name: "The Universe Folding",
        scene: S::KaleidoscopicInfinity,
        variant: 2,
        character: "A Julia field folded by the mirrors into a prism of nested colour (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 7.0),
            (P::SpectralColor, 50.0),
            (P::Symmetry, 25.0),
            (P::Travel, 0.3),
            (P::Motion, 0.5),
            (P::DimensionRotation, -0.1),
            (P::Bloom, 35.0),
        ],
        routes: r_kaleido,
    },
    FactoryPreset {
        name: "Through the Looking Glass",
        scene: S::KaleidoscopicInfinity,
        variant: 1,
        character: "An endless tunnel of mirrored chambers rushing past in log depth (Performance)",
        set: &[
            (P::ResponseProfile, 3.0),
            (P::PaletteExtension, 5.0),
            (P::SpectralColor, 55.0),
            (P::Symmetry, 20.0),
            (P::Travel, 0.6),
            (P::Motion, 0.6),
            (P::DimensionRotation, 0.25),
            (P::Bloom, 35.0),
        ],
        routes: r_kaleido,
    },
    FactoryPreset {
        name: "Beyond Andromeda",
        scene: S::CosmicOdyssey,
        variant: 2,
        character: "A galaxy-scale journey through spiral star clouds, nebulae and voids toward a great spiral (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 6.0),
            (P::SpectralColor, 50.0),
            (P::Travel, 0.35),
            (P::Motion, 0.5),
            (P::Symmetry, 60.0),
            (P::Deformation, 30.0),
            (P::Density, 55.0),
            (P::Bloom, 40.0),
        ],
        routes: r_cosmic,
    },
    FactoryPreset {
        name: "Warp Drive",
        scene: S::CosmicOdyssey,
        variant: 1,
        character: "Cinematic faster-than-light flight: long streaks, the sky crowding forward, worlds flashing past; attacks push the drive (Performance)",
        set: &[
            (P::ResponseProfile, 3.0),
            (P::PaletteExtension, 1.0),
            (P::SpectralColor, 60.0),
            (P::Travel, 0.6),
            (P::Motion, 0.6),
            (P::Symmetry, 40.0),
            (P::Deformation, 70.0),
            (P::Density, 35.0),
            (P::Bloom, 45.0),
        ],
        routes: r_cosmic,
    },
    FactoryPreset {
        name: "The Last Star",
        scene: S::CosmicOdyssey,
        variant: 0,
        character: "A slow luminous drift past stars, ringed worlds and their moons (Drone)",
        set: &[
            (P::ResponseProfile, 1.0),
            (P::PaletteExtension, 4.0),
            (P::SpectralColor, 40.0),
            (P::Travel, 0.3),
            (P::Motion, 0.3),
            (P::Symmetry, 70.0),
            (P::Deformation, 15.0),
            (P::Density, 45.0),
            (P::Bloom, 35.0),
        ],
        routes: r_cosmic,
    },
    FactoryPreset {
        name: "Through the Singularity",
        scene: S::CosmicOdyssey,
        variant: 3,
        character: "Toward a dark body ringed by its burning disk, through the throat and out into the next region (Balanced)",
        set: &[
            (P::ResponseProfile, 2.0),
            (P::PaletteExtension, 2.0),
            (P::SpectralColor, 50.0),
            (P::Travel, 0.4),
            (P::Motion, 0.5),
            (P::Symmetry, 50.0),
            (P::Deformation, 35.0),
            (P::Density, 50.0),
            (P::Bloom, 40.0),
        ],
        routes: r_cosmic,
    },
];

pub fn find(name: &str) -> Option<&'static FactoryPreset> {
    FACTORY.iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modulation::validate_routes;

    #[test]
    fn every_engine_has_a_preset_and_routes_are_valid() {
        for s in SceneId::ALL {
            assert!(FACTORY.iter().any(|p| p.scene == s), "{s:?} has no preset");
        }
        for p in FACTORY.iter() {
            let routes = (p.routes)();
            assert!((4..=10).contains(&routes.len()), "{}", p.name);
            validate_routes(&routes).unwrap();
            assert!(p.variant < p.scene.variant_count());
            let v = p.values();
            assert_eq!(v.scene(), p.scene);
            assert_eq!(v.effective_variant(), p.variant);
        }
        let mut names: Vec<_> = FACTORY.iter().map(|p| p.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), FACTORY.len());
        // The sixteen release names stay, in their order.
        let release = [
            "Beyond the Infinite",
            "Signal from Europa",
            "Recursive Revelation",
            "Impossible Cathedral",
            "Euclid Was Wrong",
            "No End to the Horizon",
            "The Fourth Coordinate",
            "The Non-Orientable Universe",
            "Klein Paradox",
            "Stairway to Nowhere",
            "A Strange Attractor Called Home",
            "Alien Ocean",
            "The Geometry of Silence",
            "Well of Eternity",
            "Before Creation",
            "Interstellar Liturgy",
        ];
        for (i, n) in release.iter().enumerate() {
            assert_eq!(FACTORY[i].name, *n);
        }
        validate_routes(&default_routes()).unwrap();
    }
}
