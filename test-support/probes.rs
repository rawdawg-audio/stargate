//! Shared helpers of the GPU probe tests: an adapter (or NOT RUN), visual
//! states driven by synthetic feature frames.
#![allow(dead_code)]

use sg_core::analysis::FeatureFrame;
use sg_core::params::{ParamId, ParamValues};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput, VisualState};
use sg_core::state::Prefs;
use sg_render::GpuContext;
use std::sync::Arc;

pub fn gpu() -> Option<Arc<GpuContext>> {
    match GpuContext::headless() {
        Ok(g) => Some(Arc::new(g)),
        Err(e) => {
            assert!(std::env::var_os("SG_REQUIRE_GPU").is_none(), "SG_REQUIRE_GPU is set but no adapter works: {e}");
            println!("NOT RUN: no GPU adapter ({e})");
            None
        }
    }
}

/// A visual state for `scene`/`variant` after `seconds` of the given input.
pub fn state(scene: SceneId, variant: usize, frame: Option<FeatureFrame>, seconds: f64, set: &[(ParamId, f64)]) -> VisualState {
    let mut p = ParamValues::default();
    p.select_scene(scene);
    p.set(ParamId::Variant, variant as f64);
    for (id, v) in set {
        p.set(*id, *v);
    }
    let routes = sg_core::presets::default_routes();
    let mut sim = Simulation::with_params(&p);
    let prefs = Prefs { comfort: false, ..Prefs::default() };
    let mut vs = sim.step(&StepInput { params: &p, routes: &routes, prefs: &prefs, features: frame.as_ref(), dt: 0.0, view: [0.0, 0.0] });
    let n = (seconds * 30.0) as usize;
    for _ in 0..n {
        vs =
            sim.step(&StepInput { params: &p, routes: &routes, prefs: &prefs, features: frame.as_ref(), dt: 1.0 / 30.0, view: [0.0, 0.0] });
    }
    vs
}

pub fn frame(bands_db: [f32; 7], rms_db: f32) -> FeatureFrame {
    FeatureFrame {
        valid: true,
        idle: false,
        rms_db,
        // The fast level is the same steady level (a default of 0 dBFS
        // would claim a full-scale signal).
        fast_rms_db: rms_db,
        long_rms_db: rms_db,
        register: 0.5,
        peak_db: rms_db + 3.0,
        band_db: bands_db,
        centroid: 0.5,
        sample_rate: 48_000,
        ..FeatureFrame::default()
    }
}
