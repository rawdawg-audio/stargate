//! Stargate geometry: the mathematics of the 13 engines on the CPU
//! (reference implementations used by tests and by the engines' own state)
//! and their WGSL kernels.
//!
//! The renderer compiles exactly the sources returned by
//! [`shader_source`]; tests validate the same strings.

pub use bytemuck;

pub mod driver;
pub mod engines;
pub mod fractal;
pub mod math;
pub mod palette;
pub mod uniforms;

use sg_core::scenes::SceneId;

/// Shared prelude prepended to every engine kernel.
pub const PRELUDE: &str = include_str!("../shaders/prelude.wgsl");

/// The kernel of one engine (without the prelude), or `None` when the
/// engine is not part of this build.
pub fn kernel(scene: SceneId) -> Option<&'static str> {
    Some(match scene {
        SceneId::SlitGate => include_str!("../shaders/slit_gate.wgsl"),
        SceneId::JuliaAbyss => include_str!("../shaders/julia_abyss.wgsl"),
        SceneId::Mandelbulb => include_str!("../shaders/mandelbulb.wgsl"),
        SceneId::IfsCathedral => include_str!("../shaders/ifs_cathedral.wgsl"),
        _ => return None,
    })
}

/// Complete WGSL of one engine: prelude + kernel.
pub fn shader_source(scene: SceneId) -> Option<String> {
    kernel(scene).map(|k| format!("{PRELUDE}\n{k}"))
}
