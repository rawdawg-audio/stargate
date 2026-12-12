//! Drives the engine of the scene on screen: recreates it deterministically
//! when the scene, variant, seed or `scene_epoch` changes, advances it and
//! produces the frame's uniforms. CPU only, so the uniforms of a whole
//! sequence can be recorded and checked without a GPU.

use crate::engines::{create, fill_common, Engine, QualityLimits};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;

type Key = (SceneId, usize, u32, u64);

#[derive(Default)]
pub struct SceneDriver {
    engine: Option<Box<dyn Engine>>,
    key: Option<Key>,
    uniforms: FrameUniforms,
}

impl std::fmt::Debug for SceneDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneDriver").field("key", &self.key).finish()
    }
}

impl SceneDriver {
    pub fn new() -> SceneDriver {
        SceneDriver::default()
    }

    /// Advances the engine for `vs` and computes the uniforms for a render
    /// target of `width`×`height`. Returns `None` when the scene has no
    /// engine in this build.
    pub fn update(&mut self, vs: &VisualState, limits: &QualityLimits, width: u32, height: u32) -> Option<(&dyn Engine, &FrameUniforms)> {
        let key = (vs.scene, vs.variant, vs.seed, vs.scene_epoch);
        if self.key != Some(key) {
            self.engine = create(vs.scene, vs.variant, vs.seed);
            self.key = Some(key);
        }
        let engine = self.engine.as_mut()?;
        engine.advance(vs, limits);
        let mut u = FrameUniforms::default();
        fill_common(vs, limits, width, height, &mut u);
        engine.uniforms(vs, limits, &mut u);
        u.sanitize();
        self.uniforms = u;
        Some((self.engine.as_deref()?, &self.uniforms))
    }

    pub fn engine(&self) -> Option<&dyn Engine> {
        self.engine.as_deref()
    }

    pub fn uniforms(&self) -> &FrameUniforms {
        &self.uniforms
    }
}
