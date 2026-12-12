//! The uniform block shared by every engine's WGSL (`struct Frame` in
//! `shaders/prelude.wgsl`). Only `vec4`/`mat4x4` members, so the Rust and
//! WGSL layouts agree without padding rules; the size is checked at compile
//! time and against naga's layout in the render crate's tests.

use bytemuck::{Pod, Zeroable};

/// Number of engine-specific `vec4` slots.
pub const EXTRA_SLOTS: usize = 16;
/// Slot reserved for the probe switch.
pub const PROBE_SLOT: usize = 15;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
pub struct FrameUniforms {
    /// width, height, 1/width, 1/height (internal render target).
    pub resolution: [f32; 4],
    /// wrapped time (s, mod 3600), dt, frame index (mod 2^24), fade.
    pub time: [f32; 4],
    /// scale, detail, curvature radius, symmetry.
    pub ctrl0: [f32; 4],
    /// deformation, dimension rotation, density, travel.
    pub ctrl1: [f32; 4],
    /// zoom, hue offset (rad), warmth, complexity.
    pub ctrl2: [f32; 4],
    /// ripple, asymmetry, view roll, motion.
    pub ctrl3: [f32; 4],
    /// Bands 0–3 (after master amount and reactive gain).
    pub bands0: [f32; 4],
    /// Bands 4–6, RMS.
    pub bands1: [f32; 4],
    /// centroid, onset, flux, entropy.
    pub feat0: [f32; 4],
    /// pitch (−1…1), width, balance, evolution.
    pub feat1: [f32; 4],
    /// max ray steps, max iterations, variant, seed.
    pub quality: [f32; 4],
    /// user view yaw, pitch (radians), reactive gain, comfort flag.
    pub view: [f32; 4],
    /// Four linear-RGB palette stops.
    pub palette: [[f32; 4]; 4],
    /// Engine camera position (meaning per engine).
    pub cam_pos: [f32; 4],
    /// Engine camera frame, column-major (meaning per engine).
    pub cam: [[f32; 4]; 4],
    /// Engine 4×4 (4D rotation, portal transform, …), column-major.
    pub aux: [[f32; 4]; 4],
    /// Engine-specific values. `extra[PROBE_SLOT].x = 1` switches kernels
    /// to probe output (tests only).
    pub extra: [[f32; 4]; EXTRA_SLOTS],
}

/// Size in bytes (also checked against naga in the render crate).
pub const FRAME_UNIFORMS_SIZE: usize = 4 * 4 * (12 + 4 + 1 + 4 + 4 + EXTRA_SLOTS);
const _: () = assert!(std::mem::size_of::<FrameUniforms>() == FRAME_UNIFORMS_SIZE);
const _: () = assert!(FRAME_UNIFORMS_SIZE % 16 == 0);

impl Default for FrameUniforms {
    fn default() -> Self {
        Zeroable::zeroed()
    }
}

impl FrameUniforms {
    /// Replaces every non-finite value by 0, so no NaN or infinity ever
    /// reaches a shader.
    pub fn sanitize(&mut self) {
        let words: &mut [f32] = bytemuck::cast_slice_mut(std::slice::from_mut(self));
        for w in words {
            if !w.is_finite() {
                *w = 0.0;
            }
        }
    }

    pub fn all_finite(&self) -> bool {
        let words: &[f32] = bytemuck::cast_slice(std::slice::from_ref(self));
        words.iter().all(|w| w.is_finite())
    }
}
