//! SG-11 (GPU): render sizes from 1×1 to the caps, rapid resizing, a
//! destroyed device (an error, never a panic, and a fresh device works),
//! a missing adapter, and a paused frame that does not change. Needs a GPU
//! adapter.

#[path = "../../../test-support/probes.rs"]
mod probes;

use probes::{gpu, state};
use sg_core::scenes::SceneId;
use sg_core::state::Quality;
use sg_geometry::engines::QualityLimits;
use sg_render::renderer::{MAX_HEIGHT, MAX_WIDTH};
use sg_render::{AdapterRequest, GpuContext, Renderer};
use std::sync::Arc;

/// One engine of each drawing kind: full-screen ray march, mesh with depth,
/// sky + instanced prisms with depth, instanced lines.
const KINDS: [SceneId; 4] = [SceneId::SlitGate, SceneId::OneSidedUniverse, SceneId::Quasicrystal, SceneId::ChaoticAttractor];

#[test]
fn every_size_from_one_pixel_to_the_cap_renders_finite_frames() {
    let Some(g) = gpu() else { return };
    let cap = g.caps.max_texture;
    let mut r = Renderer::new(g).unwrap();
    let limits = QualityLimits::for_tier(Quality::Medium);
    for scene in KINDS {
        let vs = state(scene, 0, None, 0.3, &[]);
        for (w, h) in [(1, 1), (2, 3), (3, 2), (1, 2160), (3840, 1), (0, 0), (100_000, 100_000), (1280, 720)] {
            let info = r.render(&vs, &limits, w, h).unwrap_or_else(|e| panic!("{} at {w}×{h}: {e}", scene.name()));
            let (ow, oh) = info.output;
            assert!(ow >= 1 && oh >= 1 && ow <= MAX_WIDTH.min(cap) && oh <= MAX_HEIGHT.min(cap), "{} {w}×{h} → {ow}×{oh}", scene.name());
            assert!(info.internal.0 <= ow && info.internal.1 <= oh);
            let (_, _, hdr) = r.read_hdr().unwrap();
            assert!(hdr.iter().all(|x| x.is_finite()), "{} at {w}×{h}: non-finite pixels", scene.name());
            let (rw, rh, px) = r.read_output().unwrap();
            assert_eq!(((rw, rh), px.len()), ((ow, oh), (ow * oh * 4) as usize));
        }
    }
}

#[test]
fn rapid_resizing_stays_valid() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g.clone()).unwrap();
    let limits = QualityLimits::for_tier(Quality::Low);
    let mut s = 12345u64;
    for i in 0..300 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let (w, h) = (1 + (s >> 33) as u32 % 700, 1 + (s >> 13) as u32 % 500);
        let scene = KINDS[i % KINDS.len()];
        let vs = state(scene, 0, None, 0.1, &[]);
        r.render(&vs, &limits, w, h).unwrap_or_else(|e| panic!("resize {i} to {w}×{h}: {e}"));
    }
    g.check().unwrap();
}

#[test]
fn a_destroyed_device_is_an_error_not_a_panic_and_a_new_device_works() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g.clone()).unwrap();
    let limits = QualityLimits::for_tier(Quality::Low);
    let vs = state(SceneId::GyroidOcean, 0, None, 0.2, &[]);
    r.render(&vs, &limits, 64, 36).unwrap();
    // wgpu loses an explicitly destroyed device once its queue has drained
    // (a real loss is reported at once); let it drain, as time would.
    g.device.destroy();
    let _ = g.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(5)) });
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut errors = 0;
        for _ in 0..5 {
            if r.render(&vs, &limits, 64, 36).is_err() {
                errors += 1;
            }
        }
        errors
    }));
    let errors = outcome.expect("rendering on a destroyed device panicked");
    assert_eq!(errors, 5, "a lost device went unnoticed");
    // Retry: a fresh device renders again.
    let fresh = Arc::new(GpuContext::headless().expect("a new device"));
    let mut r2 = Renderer::new(fresh.clone()).unwrap();
    r2.render(&vs, &limits, 64, 36).unwrap();
    fresh.check().unwrap();
}

#[test]
fn a_missing_adapter_is_reported() {
    let req = AdapterRequest { backends: None, software: false, name_hint: Some("no-such-adapter-anywhere".into()) };
    let inst = GpuContext::instance(&req);
    match GpuContext::create(inst, &req, None) {
        Err(e) => assert!(e.to_string().contains("no-such-adapter-anywhere"), "{e}"),
        Ok(_) => panic!("an adapter matched an impossible name"),
    }
}

#[test]
fn a_paused_frame_does_not_change() {
    let Some(g) = gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let limits = QualityLimits::for_tier(Quality::Low);
    for scene in KINDS {
        let mut vs = state(scene, 0, None, 1.0, &[]);
        r.render(&vs, &limits, 96, 54).unwrap();
        // Paused: the simulation hands the renderer dt = 0 and the same frame.
        vs.dt = 0.0;
        r.reset_feedback();
        r.render(&vs, &limits, 96, 54).unwrap();
        let a = r.read_output().unwrap().2;
        r.reset_feedback();
        r.render(&vs, &limits, 96, 54).unwrap();
        let b = r.read_output().unwrap().2;
        assert!(a == b, "{}: a paused frame changed", scene.name());
    }
}
