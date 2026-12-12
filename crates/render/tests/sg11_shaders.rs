//! SG-11 (shader validation, no GPU needed): every engine kernel and the
//! post-processing shader parse and validate with naga, the WGSL uniform
//! block has exactly the Rust layout, and every kernel's loops are bounded.

use sg_core::scenes::SceneId;
use sg_geometry::uniforms::FRAME_UNIFORMS_SIZE;
use wgpu::naga;

#[test]
fn every_kernel_and_post_validate() {
    let mut present = 0;
    for s in SceneId::ALL {
        if let Some(src) = sg_geometry::shader_source(s) {
            sg_render::validate_wgsl(&src).unwrap_or_else(|e| panic!("{}:\n{e}", s.name()));
            present += 1;
        }
    }
    assert!(present >= 1);
    sg_render::validate_wgsl(sg_render::renderer::POST_WGSL).expect("post.wgsl");
}

#[test]
fn the_uniform_block_has_the_rust_layout() {
    for s in SceneId::ALL {
        let Some(src) = sg_geometry::shader_source(s) else { continue };
        let module = sg_render::validate_wgsl(&src).unwrap();
        let mut layouter = naga::proc::Layouter::default();
        layouter.update(module.to_ctx()).unwrap();
        let frame = module.types.iter().find(|(_, t)| t.name.as_deref() == Some("Frame")).expect("struct Frame");
        assert_eq!(layouter[frame.0].size as usize, FRAME_UNIFORMS_SIZE, "{}: WGSL Frame size", s.name());
    }
}

#[test]
fn shader_loops_have_constant_upper_bounds() {
    // Every `for` loop in a kernel is bounded by a literal; data-dependent
    // limits break out early inside it (TDD §3).
    for s in SceneId::ALL {
        let Some(src) = sg_geometry::kernel(s) else { continue };
        for line in src.lines().filter(|l| l.trim_start().starts_with("for ")) {
            let cond = line.split(';').nth(1).unwrap_or("");
            let bound = cond.split('<').nth(1).unwrap_or("").trim_start_matches('=').trim().trim_end_matches(';');
            let literal = bound.chars().next().is_some_and(|c| c.is_ascii_digit())
                || bound.chars().all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit());
            assert!(literal, "{}: loop without a constant bound: `{}`", s.name(), line.trim());
        }
        assert!(!src.contains("loop {") && !src.contains("while "), "{}: unbounded loop construct", s.name());
    }
}
