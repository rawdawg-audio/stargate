//! Engine state on the CPU: camera, deterministic animation and the
//! per-frame uniforms (and, for raster engines, vertex data) of each scene.
//!
//! An engine never sees wall-clock time: it advances by the simulation's
//! `dt` (zero while paused) and is recreated from its seed on every
//! `scene_epoch` change, so a reset is deterministic and a paused scene is
//! frozen. Positions that would grow forever are wrapped by the scene's own
//! period or recentred by an isometry of the space.

use crate::math::{add3, cross, dot3, norm3, scale3, sub3, M4, V3};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use sg_core::state::Quality;

pub mod attractor;
pub mod bulb;
pub mod cathedral;
pub mod cosmic;
pub mod curvature_well;
pub mod gyroid;
pub mod hyperbolic;
pub mod hyperspace;
pub mod julia;
pub mod kaleidoscope;
pub mod one_sided;
pub mod paradox;
pub mod quasicrystal;
pub mod slit_gate;
pub mod spherical;

/// Hard per-tier budgets (TDD §5.1). Engines may use less, never more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualityLimits {
    pub tier: Quality,
    /// Internal render scale relative to the viewport.
    pub render_scale: f32,
    pub max_steps: u32,
    pub max_iterations: u32,
}

impl QualityLimits {
    pub fn for_tier(tier: Quality) -> QualityLimits {
        match tier {
            Quality::Low => QualityLimits { tier, render_scale: 0.5, max_steps: 64, max_iterations: 6 },
            Quality::Medium => QualityLimits { tier, render_scale: 0.75, max_steps: 96, max_iterations: 8 },
            Quality::High => QualityLimits { tier, render_scale: 1.0, max_steps: 160, max_iterations: 12 },
        }
    }
}

/// Primitive assembly of a raster pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topology {
    TriangleList,
}

/// Blending of a pass into the HDR target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Replace,
    Additive,
    Alpha,
}

/// Vertex attribute formats used by the engines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrFormat {
    F32x2,
    F32x3,
    F32x4,
}

impl AttrFormat {
    pub fn size(self) -> u64 {
        match self {
            AttrFormat::F32x2 => 8,
            AttrFormat::F32x3 => 12,
            AttrFormat::F32x4 => 16,
        }
    }
}

/// One attribute: format, byte offset, shader location.
pub type Attr = (AttrFormat, u64, u32);

/// A raster or full-screen pass of an engine. Full-screen passes have no
/// buffers and draw one triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassSpec {
    pub vs_entry: &'static str,
    pub fs_entry: &'static str,
    pub topology: Topology,
    pub blend: Blend,
    pub depth_test: bool,
    pub depth_write: bool,
    /// Data slot holding this pass's buffers (`None`: full-screen).
    pub slot: Option<usize>,
    pub vertex_stride: u64,
    pub vertex_attrs: &'static [Attr],
    pub instance_stride: u64,
    pub instance_attrs: &'static [Attr],
    /// Vertices drawn per instance for instanced passes (quads: 6).
    pub vertices_per_instance: u32,
}

/// The one pass of a full-screen engine.
pub const FULLSCREEN: PassSpec = PassSpec {
    vs_entry: "vs_fullscreen",
    fs_entry: "fs_main",
    topology: Topology::TriangleList,
    blend: Blend::Replace,
    depth_test: false,
    depth_write: false,
    slot: None,
    vertex_stride: 0,
    vertex_attrs: &[],
    instance_stride: 0,
    instance_attrs: &[],
    vertices_per_instance: 3,
};

/// Buffers of one data slot. `version` changes whenever the contents do,
/// so the renderer re-uploads only then.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawData {
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    pub instances: Vec<f32>,
    pub version: u64,
}

/// What every engine implements.
pub trait Engine: Send {
    fn scene(&self) -> SceneId;
    /// Advances the engine's own state by `vs.dt` (in `vs.substeps` steps).
    fn advance(&mut self, vs: &VisualState, limits: &QualityLimits);
    /// Writes the engine-specific part of the uniforms (the common part is
    /// already filled by [`fill_common`]).
    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms);
    /// Passes drawn each frame, in order.
    fn passes(&self) -> &'static [PassSpec] {
        std::slice::from_ref(&FULLSCREEN)
    }
    /// Buffers of data slot `i`.
    fn slot(&self, _i: usize) -> Option<&DrawData> {
        None
    }
}

/// Creates the engine of `scene`/`variant`, deterministically from `seed`.
/// `None` means the engine does not exist in this build: the renderer then
/// draws nothing rather than a stand-in.
pub fn create(scene: SceneId, variant: usize, seed: u32) -> Option<Box<dyn Engine>> {
    let variant = scene.clamp_variant(variant);
    Some(match scene {
        SceneId::SlitGate => Box::new(slit_gate::SlitGate::new(variant, seed)),
        SceneId::JuliaAbyss => Box::new(julia::Julia::new(variant, seed)),
        SceneId::Mandelbulb => Box::new(bulb::Bulb::new(variant, seed)),
        SceneId::IfsCathedral => Box::new(cathedral::Cathedral::new(variant, seed)),
        SceneId::HyperbolicLabyrinth => Box::new(hyperbolic::Hyperbolic::new(variant, seed)),
        SceneId::SphericalContinuum => Box::new(spherical::Spherical::new(variant, seed)),
        SceneId::Hyperspace => Box::new(hyperspace::Hyperspace::new(variant, seed)),
        SceneId::OneSidedUniverse => Box::new(one_sided::OneSided::new(variant, seed)),
        SceneId::Paradox => Box::new(paradox::Paradox::new(variant, seed)),
        SceneId::ChaoticAttractor => Box::new(attractor::Attractor::new(variant, seed)),
        SceneId::GyroidOcean => Box::new(gyroid::GyroidOcean::new(variant, seed)),
        SceneId::Quasicrystal => Box::new(quasicrystal::Quasicrystal::new(variant, seed)),
        SceneId::CurvatureWell => Box::new(curvature_well::CurvatureWell::new(variant, seed)),
        SceneId::KaleidoscopicInfinity => Box::new(kaleidoscope::Kaleidoscope::new(variant, seed)),
        SceneId::CosmicOdyssey => Box::new(cosmic::Cosmic::new(variant, seed)),
    })
}

/// Direction of an audio surge of the travel: along the travel's sign, and
/// none at Travel 0 (a stopped camera stays stopped).
pub fn travel_sign(travel: f64) -> f64 {
    if travel > 1e-9 {
        1.0
    } else if travel < -1e-9 {
        -1.0
    } else {
        0.0
    }
}

/// A look-at camera: returns the eye and the frame (right, up, forward) as
/// the columns of a 4×4 matrix for `FrameUniforms::cam`.
pub fn look_at(eye: V3, target: V3, roll: f64) -> (V3, M4) {
    look_at_up(eye, target, [0.0, 1.0, 0.0], roll)
}

/// [`look_at`] with an explicit up hint (for scenes whose vertical is not +y).
pub fn look_at_up(eye: V3, target: V3, up_hint: V3, roll: f64) -> (V3, M4) {
    let f = norm3(sub3(target, eye));
    let mut up = norm3(up_hint);
    if dot3(f, up).abs() > 0.99 {
        up = if up[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    }
    let r0 = norm3(cross(f, up));
    let u0 = cross(r0, f);
    let (s, c) = roll.sin_cos();
    let r = add3(scale3(r0, c), scale3(u0, s));
    let u = add3(scale3(u0, c), scale3(r0, -s));
    let mut m = [[0.0; 4]; 4];
    m[0] = [r[0], r[1], r[2], 0.0];
    m[1] = [u[0], u[1], u[2], 0.0];
    m[2] = [f[0], f[1], f[2], 0.0];
    m[3] = [0.0, 0.0, 0.0, 1.0];
    (eye, m)
}

/// An eye on a sphere around `target` at `yaw`/`pitch` (radians).
pub fn orbit(target: V3, dist: f64, yaw: f64, pitch: f64) -> V3 {
    let p = pitch.clamp(-1.45, 1.45);
    add3(target, [dist * p.cos() * yaw.sin(), dist * p.sin(), dist * p.cos() * yaw.cos()])
}

/// Writes a Euclidean camera into the uniforms.
pub fn set_camera(u: &mut FrameUniforms, eye: V3, frame: &M4) {
    u.cam_pos = [eye[0] as f32, eye[1] as f32, eye[2] as f32, 1.0];
    u.cam = crate::math::to_f32_m4(frame);
}

/// Splits a seed into a deterministic stream of values in [0, 1).
#[derive(Clone, Debug)]
pub struct SeedRng(u64);

impl SeedRng {
    pub fn new(seed: u32, salt: u32) -> SeedRng {
        SeedRng((seed as u64) << 32 ^ (salt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }

    pub fn next_u64(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

/// Fills the part of the uniforms every engine shares: resolution, time,
/// effective controls, direct features, quality caps and palette.
pub fn fill_common(vs: &VisualState, limits: &QualityLimits, width: u32, height: u32, u: &mut FrameUniforms) {
    let c = &vs.controls;
    let d = &vs.direct;
    let w = width.max(1) as f32;
    let h = height.max(1) as f32;
    u.resolution = [w, h, 1.0 / w, 1.0 / h];
    u.time = [(vs.time % 3600.0) as f32, vs.dt as f32, (vs.frame % (1 << 24)) as f32, vs.fade as f32];
    u.ctrl0 = [c.scale as f32, c.detail as f32, c.curvature_radius as f32, c.symmetry as f32];
    u.ctrl1 = [c.deformation as f32, c.dim_rotation as f32, c.density as f32, c.travel as f32];
    let hue = (c.hue_deg - crate::palette::NATIVE_HUE_DEG).to_radians();
    let hue_f = hue as f32;
    u.ctrl2 = [c.zoom as f32, hue_f, c.warmth as f32, c.complexity as f32];
    u.ctrl3 = [c.ripple as f32, c.asymmetry as f32, c.view_roll as f32, c.motion as f32];
    u.bands0 = [d.bands[0] as f32, d.bands[1] as f32, d.bands[2] as f32, d.bands[3] as f32];
    u.bands1 = [d.bands[4] as f32, d.bands[5] as f32, d.bands[6] as f32, d.rms as f32];
    u.feat0 = [d.centroid as f32, d.onset as f32, d.flux as f32, d.entropy as f32];
    u.feat1 = [d.pitch as f32, d.width as f32, d.balance as f32, d.evolution as f32];
    u.quality = [limits.max_steps as f32, limits.max_iterations as f32, vs.variant as f32, (vs.seed % 4096) as f32];
    u.view = [vs.view[0] as f32, vs.view[1] as f32, vs.reactive as f32, vs.comfort as u8 as f32];
    u.palette = crate::palette::stops(c.palette);
    u.music0 = [d.fast_rms as f32, d.dynamics as f32, d.change as f32, d.novelty as f32];
    u.music1 = [d.sub_attack as f32, d.bass_attack as f32, d.high_attack as f32, d.register as f32];
    u.music2 = [d.chroma_confidence as f32, d.accent as f32, c.pulse as f32, vs.audio_speed as f32];
    for k in 0..12 {
        u.chroma[k / 4][k % 4] = d.chroma[k] as f32;
    }
    for k in 0..8 {
        u.peaks[k / 2][2 * (k % 2)] = d.peak_pos[k] as f32;
        u.peaks[k / 2][2 * (k % 2) + 1] = d.peak_sal[k] as f32;
    }
    let (bounds, coords, presence) = spectral_partition(d);
    for k in 0..20 {
        u.spec_bound[k / 4][k % 4] = bounds[k] as f32;
        u.spec_coord[k / 4][k % 4] = coords[k] as f32;
    }
    let cyclic = crate::palette::is_cyclic(c.palette);
    u.color0 = [
        (c.palette >= crate::palette::FIRST_MAP) as u8 as f32,
        cyclic as u8 as f32,
        c.saturation as f32,
        if c.reverse_palette { -1.0 } else { 1.0 },
    ];
    u.color1 =
        [(vs.color_phase + c.color_offset).rem_euclid(1.0) as f32, c.color_spread as f32, c.color_mapping as f32, c.spectral_color as f32];
    u.phases = [vs.flow_phase.rem_euclid(64.0) as f32, presence as f32, 0.12, 0.0];
    u.color_mat = crate::palette::color_matrix(hue, c.warmth, c.saturation);
}

/// The spectral partition of the palette axis (addendum §6.1): 12 pitch
/// classes (coordinate k/12, weight = chroma × confidence) followed by the
/// 8 peak slots (coordinate = log-frequency position, weight = salience ×
/// (1 − confidence) × 0.4, so inharmonic input falls back to its peaks).
/// Returns the regions' upper bounds, their coordinates and the presence
/// (how strongly the spectrum colours the scene, 0…1). Everything is
/// already scaled by the master, so it is all zero at Audio Amount 0.
pub fn spectral_partition(d: &sg_core::sim::DirectFeatures) -> ([f64; 20], [f64; 20], f64) {
    let mut w = [0.0f64; 20];
    let mut coord = [0.0f64; 20];
    let conf = d.chroma_confidence.clamp(0.0, 1.0);
    for k in 0..12 {
        w[k] = d.chroma[k].max(0.0);
        coord[k] = k as f64 / 12.0;
    }
    let mut sal_sum = 0.0;
    for j in 0..8 {
        w[12 + j] = d.peak_sal[j].max(0.0) * (1.0 - conf) * 0.4;
        coord[12 + j] = d.peak_pos[j].clamp(0.0, 1.0);
        sal_sum += d.peak_sal[j].max(0.0);
    }
    let total: f64 = w.iter().sum();
    let mut bounds = [0.0f64; 20];
    if total > 1e-9 {
        let mut acc = 0.0;
        for k in 0..20 {
            acc += w[k] / total;
            bounds[k] = acc.min(1.0);
        }
        bounds[19] = 1.0;
    } else {
        for k in 0..20 {
            bounds[k] = (k + 1) as f64 / 20.0;
        }
    }
    let presence = conf.max((sal_sum / 8.0).min(1.0) * (1.0 - conf)).clamp(0.0, 1.0);
    (bounds, coord, presence)
}
