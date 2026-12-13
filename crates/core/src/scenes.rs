//! The 15 geometry engines, their variants and what each scene-specific
//! control means in it.
//!
//! Engine IDs are stable and append-only (TDD §3, ADR 0001). Variant indices
//! are stable per engine and append-only. Preset names are not engine IDs.
//! IDs 0…12 are the classic catalogue reachable through the host `scene`
//! parameter; 13 and 14 are reached through `scene_extension` (ADR 0005).

/// Number of engines.
pub const SCENE_COUNT: usize = 15;
/// Engines of release v0.2.0: the range of the host `scene` parameter.
pub const LEGACY_SCENE_COUNT: usize = 13;
/// Engines selected by `scene_extension` values 1, 2, ….
pub const SCENE_EXTENSIONS: [SceneId; 2] = [SceneId::KaleidoscopicInfinity, SceneId::CosmicOdyssey];
/// Upper bound of the `variant` parameter (exclusive). Stable: hosts see a
/// fixed range; each engine accepts only its own [`SceneId::variant_count`].
pub const VARIANT_SLOTS: usize = 16;

/// A geometry engine. The discriminant is the stable engine ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum SceneId {
    SlitGate = 0,
    JuliaAbyss = 1,
    Mandelbulb = 2,
    IfsCathedral = 3,
    HyperbolicLabyrinth = 4,
    SphericalContinuum = 5,
    Hyperspace = 6,
    OneSidedUniverse = 7,
    Paradox = 8,
    ChaoticAttractor = 9,
    GyroidOcean = 10,
    Quasicrystal = 11,
    CurvatureWell = 12,
    KaleidoscopicInfinity = 13,
    CosmicOdyssey = 14,
}

/// How literally the picture shows the named mathematics (shown in the
/// editor's tooltips; TDD: distinguish exact geometry, projection,
/// immersion and artistic approximation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fidelity {
    /// The rendered structure is the named mathematical object, sampled
    /// with bounded numerical methods.
    Exact,
    /// An exact object shown through a declared projection (log-polar,
    /// 4D→3D perspective, Poincaré disk).
    Projection,
    /// An immersion in R³ that self-intersects by necessity.
    Immersion,
    /// Deliberately non-physical identification of space (portal graph).
    NonPhysical,
    /// An artistic approximation with a declared law, not the physical theory.
    Artistic,
}

/// A scene-specific control: one of the universal parameters that only some
/// engines give meaning to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneControl {
    Scale,
    Detail,
    CurvatureRadius,
    Symmetry,
    Deformation,
    DimensionRotation,
    Density,
}

impl SceneControl {
    pub const ALL: [SceneControl; 7] = [
        SceneControl::Scale,
        SceneControl::Detail,
        SceneControl::CurvatureRadius,
        SceneControl::Symmetry,
        SceneControl::Deformation,
        SceneControl::DimensionRotation,
        SceneControl::Density,
    ];
}

/// Static description of one engine.
#[derive(Debug)]
pub struct SceneInfo {
    pub id: SceneId,
    pub name: &'static str,
    /// Mathematical class, e.g. "complex fractal".
    pub class: &'static str,
    pub fidelity: Fidelity,
    /// One-sentence statement of what is rendered and what is approximated.
    pub truth: &'static str,
    pub variants: &'static [&'static str],
    /// Meaning of each scene-specific control in this engine, or `None` when
    /// the control does not apply (the editor disables it and says why).
    /// Order: [`SceneControl::ALL`].
    pub controls: [Option<&'static str>; 7],
}

impl SceneId {
    pub const ALL: [SceneId; SCENE_COUNT] = [
        SceneId::SlitGate,
        SceneId::JuliaAbyss,
        SceneId::Mandelbulb,
        SceneId::IfsCathedral,
        SceneId::HyperbolicLabyrinth,
        SceneId::SphericalContinuum,
        SceneId::Hyperspace,
        SceneId::OneSidedUniverse,
        SceneId::Paradox,
        SceneId::ChaoticAttractor,
        SceneId::GyroidOcean,
        SceneId::Quasicrystal,
        SceneId::CurvatureWell,
        SceneId::KaleidoscopicInfinity,
        SceneId::CosmicOdyssey,
    ];

    /// `true` for engines chosen through `scene_extension`.
    pub fn is_extension(self) -> bool {
        self.index() >= LEGACY_SCENE_COUNT
    }

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Option<SceneId> {
        SceneId::ALL.get(i).copied()
    }

    pub fn info(self) -> &'static SceneInfo {
        &SCENES[self as usize]
    }

    pub fn name(self) -> &'static str {
        self.info().name
    }

    pub fn variant_count(self) -> usize {
        self.info().variants.len()
    }

    /// Clamps a requested variant index into this engine's domain.
    pub fn clamp_variant(self, v: usize) -> usize {
        v.min(self.variant_count() - 1)
    }

    /// Whether a scene-specific control has meaning in this scene and
    /// variant. Per-variant exceptions are listed here explicitly.
    pub fn control_applies(self, variant: usize, c: SceneControl) -> bool {
        let base = self.control_meaning(c).is_some();
        match (self, c) {
            // A phason shift exists only for the cut-and-project tiling; the
            // substitution tiling has no perpendicular space.
            (SceneId::Quasicrystal, SceneControl::DimensionRotation) => base && variant == 1,
            // The Poincaré overview shows the hyperbolic plane only: no
            // height axis to scale.
            (SceneId::HyperbolicLabyrinth, SceneControl::Scale) => base && variant != 3,
            // Only Eternal Ascent has flights with a rise; the recursion's
            // detail is its depth; the others are flat walkways.
            (SceneId::Paradox, SceneControl::Deformation) => base && variant == 0,
            (SceneId::Paradox, SceneControl::Detail) => base && (variant == 0 || variant == 3),
            // The helicoid is a zero set with no level family to offset.
            (SceneId::GyroidOcean, SceneControl::Symmetry) => base && variant != 3,
            // Only the binary lens has a separation.
            (SceneId::CurvatureWell, SceneControl::Symmetry) => base && variant == 1,
            _ => base,
        }
    }

    pub fn control_meaning(self, c: SceneControl) -> Option<&'static str> {
        let i = SceneControl::ALL.iter().position(|x| *x == c).unwrap_or(0);
        self.info().controls[i]
    }

    /// What the Geometry colour mapping follows in this engine (each
    /// kernel passes it to `color_at`).
    pub fn color_geometry_meaning(self) -> &'static str {
        match self {
            SceneId::SlitGate => "position across the ribbons",
            SceneId::JuliaAbyss => "the orbit-trap distance",
            SceneId::Mandelbulb => "azimuth spiralling outward",
            SceneId::IfsCathedral => "orbit-trap bands",
            SceneId::HyperbolicLabyrinth => "arch height and tile parity",
            SceneId::SphericalContinuum => "position along each fibre",
            SceneId::Hyperspace => "the fourth coordinate",
            SceneId::OneSidedUniverse => "position across the strip",
            SceneId::Paradox => "the structural system (each flight, face, cluster or recursion level)",
            SceneId::ChaoticAttractor => "each particle's identity",
            SceneId::GyroidOcean => "position along the cells",
            SceneId::Quasicrystal => "tile kind and orientation",
            SceneId::CurvatureWell => "direction on the sky",
            SceneId::KaleidoscopicInfinity => "radius and wedge angle",
            SceneId::CosmicOdyssey => "body and region identity",
        }
    }

    /// Whether the engine draws the ripple destination (expanding waves).
    pub fn has_ripple(self) -> bool {
        !matches!(self, SceneId::IfsCathedral | SceneId::Hyperspace)
    }

    /// Whether the engine uses the left/right asymmetry destination.
    pub fn has_asymmetry(self) -> bool {
        matches!(self, SceneId::SlitGate | SceneId::JuliaAbyss | SceneId::IfsCathedral)
    }

    /// Whether the engine uses the complexity (disorder) destination.
    pub fn has_complexity(self) -> bool {
        matches!(self, SceneId::SlitGate | SceneId::JuliaAbyss)
    }

    /// Whether the engine's materials carry the local pulse destination.
    pub fn has_pulse(self) -> bool {
        matches!(
            self,
            SceneId::Paradox
                | SceneId::IfsCathedral
                | SceneId::GyroidOcean
                | SceneId::Quasicrystal
                | SceneId::CurvatureWell
                | SceneId::SphericalContinuum
                | SceneId::ChaoticAttractor
                | SceneId::KaleidoscopicInfinity
                | SceneId::CosmicOdyssey
        )
    }

    /// `true` for the two engines whose metric has a curvature radius.
    pub fn is_curved(self) -> bool {
        matches!(self, SceneId::HyperbolicLabyrinth | SceneId::SphericalContinuum)
    }
}

const NA: Option<&str> = None;

/// The catalogue, in engine-ID order.
pub static SCENES: [SceneInfo; SCENE_COUNT] = [
    SceneInfo {
        id: SceneId::SlitGate,
        name: "Slit Gate",
        class: "procedural optics",
        fidelity: Fidelity::Artistic,
        truth: "Virtual light planes integrated along a moving slit (slit-scan optics), generated procedurally; not a physical model.",
        variants: &["Radial slit", "Parallel slit"],
        controls: [
            Some("Spacing of the light planes along the slit"),
            Some("Number of planes sampled along the slit (bounded per quality tier)"),
            NA,
            Some("Mirror symmetry of the ribbon arrangement"),
            Some("Horizon displacement of the planes"),
            NA,
            Some("Ribbon density and width"),
        ],
    },
    SceneInfo {
        id: SceneId::JuliaAbyss,
        name: "Julia Abyss",
        class: "complex fractal",
        fidelity: Fidelity::Projection,
        truth: "Filled Julia sets of z² + c with smooth escape time and orbit traps; the tunnel variant is a log-polar projection, deep zoom is limited by 32-bit floats.",
        variants: &["Escape-time abyss", "Log-polar tunnel"],
        controls: [
            Some("Radius of the path c travels around the main cardioid"),
            Some("Iteration budget (capped per quality tier)"),
            NA,
            Some("Orbit-trap strength"),
            Some("Perturbation of c"),
            NA,
            Some("Width of the orbit-trap glow"),
        ],
    },
    SceneInfo {
        id: SceneId::Mandelbulb,
        name: "Mandelbulb",
        class: "3D fractal",
        fidelity: Fidelity::Exact,
        truth: "Spherical-power recurrence with a derivative distance estimator (an estimate, not an exact distance), marched conservatively.",
        variants: &["Power 8", "Power 2", "Power 3", "Power 4", "Power 5", "Power 6", "Power 7", "Power 9", "Power 10"],
        controls: [
            Some("Field scale"),
            Some("Iterations and hit precision (capped per quality tier)"),
            NA,
            Some("Orbit-trap colouring strength"),
            Some("Phase twist of the spherical angles"),
            NA,
            Some("Depth fog density"),
        ],
    },
    SceneInfo {
        id: SceneId::IfsCathedral,
        name: "Mandelbox / IFS Cathedral",
        class: "recursive geometry",
        fidelity: Fidelity::Exact,
        truth: "Box fold + sphere fold + scale (Mandelbox) or a Menger IFS, depth ≤ 12, rendered through a conservative distance estimate.",
        variants: &["Mandelbox −1.5 (cathedral)", "Mandelbox +2 (citadel)", "Menger sponge IFS"],
        controls: [
            Some("Fold scale magnitude"),
            Some("Fold iterations (≤ 12, changed with hysteresis)"),
            NA,
            Some("Box fold limit"),
            Some("Minimum radius of the sphere fold"),
            NA,
            Some("Depth fog density"),
        ],
    },
    SceneInfo {
        id: SceneId::HyperbolicLabyrinth,
        name: "Hyperbolic Labyrinth",
        class: "negative curvature (H²×R)",
        fidelity: Fidelity::Exact,
        truth: "H²×R with H² on the hyperboloid in R^(2,1): rays follow hyperbolic geodesics in the plane and a straight line in height; only the H² factor has K = −1/R². Not H³.",
        variants: &["(2,3,7) arches", "(2,4,5) arches", "(3,3,4) arches", "Poincaré disk overview (projection)"],
        controls: [
            Some("Height of the extruded arches (R axis)"),
            Some("Ray steps and reflection folds"),
            Some("Curvature radius R of the hyperbolic plane (K = −1/R²)"),
            Some("Width of the tile edges"),
            Some("Arch profile"),
            NA,
            Some("Distance fog"),
        ],
    },
    SceneInfo {
        id: SceneId::SphericalContinuum,
        name: "Spherical Continuum",
        class: "positive curvature (S³)",
        fidelity: Fidelity::Exact,
        truth: "The 3-sphere in R⁴: rays are great circles that return after 2πR, so objects reappear behind you; distances are acos(⟨p,q⟩).",
        variants: &["Hopf fibres", "600-cell vertex lattice", "Clifford torus"],
        controls: [
            Some("Geodesic radius of the objects"),
            Some("Samples along each great circle"),
            Some("Radius R of the 3-sphere (K = +1/R²)"),
            Some("Number of fibres / lattice emphasis"),
            Some("Pulse of the object radii"),
            Some("Rotation of the camera frame through the w-planes"),
            Some("Attenuation of repeated images around the sphere"),
        ],
    },
    SceneInfo {
        id: SceneId::Hyperspace,
        name: "Hyperspace",
        class: "4D polytopes",
        fidelity: Fidelity::Projection,
        truth: "Genuine 4D vertex/edge sets rotated in the six coordinate planes, then projected 4D→3D (perspective/orthographic) with pole clipping.",
        variants: &["Tesseract", "16-cell", "24-cell", "120-cell", "600-cell"],
        controls: [
            Some("Distance of the 4D eye from the polytope"),
            Some("Edge thickness"),
            NA,
            Some("Blend between perspective and orthographic 4D projection"),
            Some("Vertex glow"),
            Some("Speed of the rotations in the w-planes"),
            Some("Edge brightness"),
        ],
    },
    SceneInfo {
        id: SceneId::OneSidedUniverse,
        name: "One-Sided Universe",
        class: "non-orientable topology",
        fidelity: Fidelity::Immersion,
        truth: "Parametric Möbius strip (embedded) and Klein bottle immersions (self-intersecting in R³ by necessity) with the boundary identifications shown by travelling markers.",
        variants: &["Möbius strip", "Klein bottle (figure-8)", "Klein bottle (classic)"],
        controls: [
            Some("Surface size"),
            Some("Tessellation resolution (fixed tiers)"),
            NA,
            Some("Number of travelling markers"),
            Some("Surface ripple"),
            NA,
            Some("Surface opacity"),
        ],
    },
    SceneInfo {
        id: SceneId::Paradox,
        name: "Paradox",
        class: "impossible architecture",
        fidelity: Fidelity::NonPhysical,
        truth: "Abstract structures in a void, glued by a bounded portal graph (rays cross at most 6 doorways, each a rigid transform; every closed walk composes to a non-identity isometry: a rise, a half turn, a quarter roll of gravity) or folded by a similarity (scale 0.45, twisted) under which the recursive levels are self-similar. Not an embedding of impossible stairs.",
        variants: &["Eternal Ascent", "Spatial Contradiction", "Gravity Paradox", "Recursive Megastructure"],
        controls: [
            Some("Size of the space (the walker shrinks as it grows)"),
            Some("Steps per flight (Eternal Ascent) / recursion depth (Recursive Megastructure)"),
            NA,
            Some("Spacing of pylons, platforms and flights"),
            Some("Rise per circuit (Eternal Ascent: the contradiction)"),
            NA,
            Some("Atmospheric depth"),
        ],
    },
    SceneInfo {
        id: SceneId::ChaoticAttractor,
        name: "Chaotic Attractor",
        class: "dynamical systems",
        fidelity: Fidelity::Exact,
        truth: "Seeded particles integrated with fixed-step RK4 on the documented ODEs; trails are their real trajectories.",
        variants: &["Lorenz", "Rössler", "Aizawa", "Thomas"],
        controls: [
            Some("System parameter, through its measured chaotic intervals"),
            Some("Active particles (bounded pool per quality tier)"),
            NA,
            Some("Viewing orbit"),
            Some("Integration speed"),
            NA,
            Some("Trail persistence"),
        ],
    },
    SceneInfo {
        id: SceneId::GyroidOcean,
        name: "Gyroid Ocean",
        class: "implicit periodic surfaces",
        fidelity: Fidelity::Exact,
        truth: "Level sets of the gyroid, Schwarz P and D fields and a helicoid, intersected with Lipschitz-bounded steps and bisection (the fields are not distances).",
        variants: &["Gyroid", "Schwarz P", "Schwarz D", "Helicoid"],
        controls: [
            Some("Cell period"),
            Some("Ray steps"),
            NA,
            Some("Level-set offset (sheet position)"),
            Some("Phase drift"),
            NA,
            Some("Wall thickness"),
        ],
    },
    SceneInfo {
        id: SceneId::Quasicrystal,
        name: "Quasicrystal",
        class: "aperiodic order",
        fidelity: Fidelity::Exact,
        truth: "Penrose P3 rhombs by Robinson-triangle substitution, or an Ammann–Beenker tiling cut and projected from Z⁴ through an octagonal window.",
        variants: &["Penrose P3 substitution", "Ammann–Beenker cut-and-project"],
        controls: [
            Some("Tile size"),
            Some("Substitution depth / patch radius (bounded)"),
            NA,
            Some("Emphasis of the rotational stars"),
            Some("Relief height"),
            Some("Phason shift in perpendicular space (cut-and-project only)"),
            Some("Edge glow"),
        ],
    },
    SceneInfo {
        id: SceneId::CurvatureWell,
        name: "Curvature Well",
        class: "spacetime-inspired optics",
        fidelity: Fidelity::Artistic,
        truth: "Artistic lensing: rays integrated through a softened point-mass field, deflection α(b) = 4kb/(b² + r_c²) ≈ θE²/b away from the core, shadow inside a cutoff radius; the throat glues two flat spaces at a sphere. Not Schwarzschild/Kerr relativity and not a real wormhole.",
        variants: &["Single lens", "Binary lens", "Throat (two-sided)"],
        controls: [
            Some("Einstein radius of the lens"),
            Some("Ray integration steps"),
            NA,
            Some("Separation of the two lenses (binary)"),
            Some("Core sharpness (less softening of the deflection)"),
            NA,
            Some("Background star density"),
        ],
    },
    SceneInfo {
        id: SceneId::KaleidoscopicInfinity,
        name: "Kaleidoscopic Infinity",
        class: "dihedral optics",
        fidelity: Fidelity::Artistic,
        truth: "Procedural fields folded into one wedge and repeated by the dihedral group D_N (N rotations and N mirrors): each frame has exactly that symmetry, except while a change of N cross-fades two exact patterns. The fields are artistic.",
        variants: &["Chromatic Mandala", "Infinite Mirror Tunnel", "Fractal Prism"],
        controls: [
            Some("Field scale"),
            Some("Nested layers (at most 6)"),
            NA,
            Some("Number of mirrors N (3–24)"),
            Some("Twist of the wedge field"),
            Some("Signed rotation of the whole pattern"),
            Some("Layer density"),
        ],
    },
    SceneInfo {
        id: SceneId::CosmicOdyssey,
        name: "Cosmic Odyssey",
        class: "procedural celestial travel",
        fidelity: Fidelity::Artistic,
        truth: "A seeded universe streamed in bounded chunks around the camera: stars, planets, moons, rings, asteroids, nebulae and a dark disk with softened lensing. Scales are compressed and speeds cinematic; not an astrophysical simulation.",
        variants: &["Interstellar Drift", "Relativistic Flight", "Beyond Andromeda", "Singularity Passage"],
        controls: [
            Some("Size of the celestial bodies"),
            Some("Stars and asteroids drawn (bounded per quality tier)"),
            NA,
            Some("How often a body is approached"),
            Some("Length of the star streaks"),
            NA,
            Some("Nebula density"),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_in_id_order_and_bounded() {
        for (i, s) in SCENES.iter().enumerate() {
            assert_eq!(s.id as usize, i);
            assert!(!s.variants.is_empty() && s.variants.len() <= VARIANT_SLOTS);
        }
    }

    #[test]
    fn extension_engines_follow_the_classic_catalogue() {
        assert_eq!(&SceneId::ALL[LEGACY_SCENE_COUNT..], &SCENE_EXTENSIONS);
        assert!(SCENE_EXTENSIONS.iter().all(|s| s.is_extension()));
        assert!(!SceneId::CurvatureWell.is_extension());
    }

    #[test]
    fn curvature_only_in_curved_scenes() {
        for s in SceneId::ALL {
            assert_eq!(s.control_meaning(SceneControl::CurvatureRadius).is_some(), s.is_curved(), "{:?}", s);
        }
    }
}
