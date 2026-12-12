//! Engine 12 — Curvature Well (`shaders/curvature_well.wgsl`, CPU reference
//! `crate::lensing`): artistic, spacetime-inspired lensing of a procedural
//! sky by one or two softened point lenses, or a two-sided "throat" (two
//! flat spaces glued at a sphere). Declared deflection law, bounded ray
//! integration; not general relativity, not a real wormhole.
//!
//! 0.2: a luminous accretion-like disk in the lens plane, met by the same
//! bounded ray integration (so its far side is bent into view), coloured
//! by temperature and by the music's pitch classes around it, its rings lit
//! by the spectral peaks; an artistic photon ring at the shadow's edge;
//! seeded planet silhouettes in the lensed sky; a camera that approaches
//! and recedes (variants 0, 1) or passes through the throat into the other
//! copy of space (variant 2: a radial path glued exactly at the sphere).

use super::{look_at, orbit, set_camera, Engine, QualityLimits, SeedRng};
use crate::lensing::{Lens, FAR, H_MAX, H_MIN};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// Camera distance from the lens.
pub const DISTANCE: f64 = 9.0;

/// Einstein angle (radians) for the scale control.
pub fn einstein_angle(scale: f64) -> f64 {
    (0.2 * scale.clamp(0.25, 8.0).sqrt()).min(0.5)
}

/// The lens configuration for a variant and controls.
pub fn lens(variant: usize, scale: f64, symmetry: f64, deformation: f64) -> Lens {
    let te = einstein_angle(scale);
    // θE² = 4k/D for a source at infinity.
    let k = te * te * DISTANCE / 4.0;
    let ring = te * DISTANCE;
    // Core sharpness: the softening shrinks as the control rises.
    let core = ring * (0.5 - 0.42 * deformation.clamp(0.0, 1.0));
    match variant {
        1 => {
            let s = ring * (0.2 + 1.2 * symmetry.clamp(0.0, 1.0));
            Lens { masses: [([s * 0.5, 0.0, 0.0], 0.5 * k), ([-s * 0.5, 0.0, 0.0], 0.5 * k)], core, horizon: 0.25 * ring, throat: 0.0 }
        }
        2 => Lens { masses: [([0.0; 3], k), ([0.0; 3], 0.0)], core, horizon: 0.0, throat: 0.55 * ring },
        _ => Lens { masses: [([0.0; 3], k), ([0.0; 3], 0.0)], core, horizon: 0.3 * ring, throat: 0.0 },
    }
}

/// Integration steps for the detail control within the tier's cap.
pub fn steps(limits: &QualityLimits, detail: f64) -> u32 {
    let cap = limits.max_steps.max(48);
    (48.0 + (cap - 48) as f64 * detail.clamp(0.0, 1.0)).round() as u32
}

#[derive(Clone, Debug)]
pub struct CurvatureWell {
    variant: usize,
    yaw: f64,
    drift: f64,
    /// Approach phase (distance cycle, or the path through the throat).
    approach: f64,
}

/// Camera distance from the lens for the approach phase (variants 0, 1):
/// between 0.6 and 1.4 times [`DISTANCE`].
pub fn approach_distance(phase: f64) -> f64 {
    DISTANCE * (1.0 + 0.4 * phase.sin())
}

/// The throat path (variant 2): signed radial parameter `s` (cells beyond
/// the throat sphere, negative on the other copy); the eye is at radius
/// `throat + max(|s|, 0.05)` on copy `s < 0`, never inside the sphere.
pub fn throat_path(phase: f64, throat: f64) -> (f64, bool) {
    let s = 1.6 * DISTANCE * phase.cos();
    (throat + s.abs().max(0.05), s < 0.0)
}

impl CurvatureWell {
    pub fn new(variant: usize, seed: u32) -> CurvatureWell {
        let mut rng = SeedRng::new(seed, 12);
        CurvatureWell { variant: variant.min(2), yaw: rng.range(0.0, TAU), drift: rng.range(0.0, TAU), approach: rng.range(0.0, TAU) }
    }
}

impl Engine for CurvatureWell {
    fn scene(&self) -> SceneId {
        SceneId::CurvatureWell
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        // Loudness speeds the orbit (integrated; zero at master 0).
        self.yaw = (self.yaw + vs.dt * (0.05 * c.travel + 0.25 * vs.audio_speed * super::travel_sign(c.travel))).rem_euclid(TAU);
        self.drift = (self.drift + vs.dt * (0.04 + 0.12 * c.motion)).rem_euclid(TAU);
        self.approach = (self.approach + vs.dt * (0.02 + 0.06 * c.motion + 0.04 * c.travel.abs())).rem_euclid(TAU);
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let l = lens(self.variant, c.scale, c.symmetry, c.deformation);
        let pitch = 0.18 * (0.7 * self.drift).sin() + vs.view[1];
        let (eye, frame, cam_side) = if self.variant == 2 {
            // Through the throat: radially in, then out on the other copy,
            // facing along the motion (inward before, outward after).
            let (r, other) = throat_path(self.approach, l.throat);
            let eye = orbit([0.0; 3], r, self.yaw + vs.view[0], pitch);
            let inward = self.approach.sin() > 0.0;
            let look = if inward != other { [0.0; 3] } else { crate::math::scale3(eye, 2.0) };
            let (e, f) = look_at(eye, look, 0.15 * c.view_roll);
            (e, f, other)
        } else {
            let eye = orbit([0.0; 3], approach_distance(self.approach), self.yaw + vs.view[0], pitch);
            let (e, f) = look_at(eye, [0.0; 3], 0.15 * c.view_roll);
            (e, f, false)
        };
        set_camera(u, eye, &frame);
        let m = l.masses;
        u.extra[0] = [m[0].1 as f32, m[1].1 as f32, l.core as f32, l.horizon as f32];
        u.extra[1] = [m[0].0[0] as f32, m[0].0[1] as f32, m[0].0[2] as f32, l.throat as f32];
        u.extra[2] = [m[1].0[0] as f32, m[1].0[1] as f32, m[1].0[2] as f32, 0.0];
        u.extra[3] = [steps(limits, c.detail) as f32, FAR as f32, H_MIN as f32, H_MAX as f32];
        // The bright source behind the lens drifts slowly across the axis, so
        // arcs and (near alignment) the Einstein ring form and break up.
        let axis = crate::math::norm3([-eye[0], -eye[1], -eye[2]]);
        let te = crate::engines::curvature_well::einstein_angle(c.scale);
        let off = te * 0.9 * (0.5 + 0.5 * self.drift.sin());
        let side = [frame[0][0], frame[0][1], frame[0][2]];
        let upv = [frame[1][0], frame[1][1], frame[1][2]];
        let (sa, ca) = (0.6 * self.drift).sin_cos();
        let dir = crate::math::norm3([
            axis[0] + off * (ca * side[0] + sa * upv[0]),
            axis[1] + off * (ca * side[1] + sa * upv[1]),
            axis[2] + off * (ca * side[2] + sa * upv[2]),
        ]);
        u.extra[4] = [dir[0] as f32, dir[1] as f32, dir[2] as f32, (0.12 * te) as f32];
        u.extra[5] = [self.variant as f32, c.density as f32, cam_side as u8 as f32, 0.0];
        // Disk: inner and outer radius (artistic, around the lens plane y = 0).
        let ring = einstein_angle(c.scale) * DISTANCE;
        u.extra[6] = [(l.horizon * 1.6).max(0.45 * ring) as f32, (3.2 * ring) as f32, ring as f32, 0.0];
    }
}
