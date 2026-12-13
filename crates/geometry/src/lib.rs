//! Stargate geometry: the mathematics of the 15 engines on the CPU
//! (reference implementations used by tests and by the engines' own state)
//! and their WGSL kernels.
//!
//! The renderer compiles exactly the sources returned by
//! [`shader_source`]; tests validate the same strings.

pub use bytemuck;

pub mod attractors;
pub mod cosmos;
pub mod driver;
pub mod engines;
pub mod fractal;
pub mod hyperbolic;
pub mod kaleido;
pub mod lensing;
pub mod math;
pub mod palette;
pub mod periodic;
pub mod polytopes;
pub mod portals;
pub mod quasi;
pub mod spherical;
pub mod topology;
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
        SceneId::HyperbolicLabyrinth => include_str!("../shaders/hyperbolic.wgsl"),
        SceneId::SphericalContinuum => include_str!("../shaders/spherical.wgsl"),
        SceneId::Hyperspace => include_str!("../shaders/hyperspace.wgsl"),
        SceneId::OneSidedUniverse => include_str!("../shaders/one_sided.wgsl"),
        SceneId::Paradox => include_str!("../shaders/paradox.wgsl"),
        SceneId::ChaoticAttractor => include_str!("../shaders/attractor.wgsl"),
        SceneId::GyroidOcean => include_str!("../shaders/gyroid.wgsl"),
        SceneId::Quasicrystal => include_str!("../shaders/quasicrystal.wgsl"),
        SceneId::CurvatureWell => include_str!("../shaders/curvature_well.wgsl"),
        SceneId::KaleidoscopicInfinity => include_str!("../shaders/kaleidoscope.wgsl"),
        SceneId::CosmicOdyssey => include_str!("../shaders/cosmic.wgsl"),
    })
}

/// Constants generated from the CPU geometry and appended to a kernel (the
/// 600-cell's vertices), so CPU and GPU use identical data.
pub fn generated(scene: SceneId) -> String {
    match scene {
        SceneId::SphericalContinuum => {
            let v = polytopes::vertices600();
            let items: Vec<String> = v.iter().map(|p| format!("vec4<f32>({:.9}, {:.9}, {:.9}, {:.9})", p[0], p[1], p[2], p[3])).collect();
            format!("const V600 = array<vec4<f32>, {}>(\n    {}\n);\n", v.len(), items.join(",\n    "))
        }
        _ => String::new(),
    }
}

/// Complete WGSL of one engine: prelude + generated constants + kernel.
pub fn shader_source(scene: SceneId) -> Option<String> {
    kernel(scene).map(|k| format!("{PRELUDE}\n{}\n{k}", generated(scene)))
}
