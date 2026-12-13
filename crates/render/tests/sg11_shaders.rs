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
        let src = sg_geometry::shader_source(s).expect("every engine has a shader");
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
        let src = sg_geometry::kernel(s).expect("every engine has a kernel");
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

fn block_calls(b: &naga::Block, out: &mut Vec<naga::Handle<naga::Function>>) {
    for s in b.iter() {
        match s {
            naga::Statement::Call { function, .. } => out.push(*function),
            naga::Statement::Block(x) => block_calls(x, out),
            naga::Statement::If { accept, reject, .. } => {
                block_calls(accept, out);
                block_calls(reject, out);
            }
            naga::Statement::Loop { body, continuing, .. } => {
                block_calls(body, out);
                block_calls(continuing, out);
            }
            naga::Statement::Switch { cases, .. } => cases.iter().for_each(|c| block_calls(&c.body, out)),
            _ => {}
        }
    }
}

/// IR expressions of a function once every call is inlined, as HLSL
/// compilers do. Loops count once: naga emits them with a runtime bound, so
/// they are not unrolled.
fn inlined_size(m: &naga::Module, f: &naga::Function) -> usize {
    let mut calls = Vec::new();
    block_calls(&f.body, &mut calls);
    f.expressions.len() + calls.iter().map(|h| inlined_size(m, &m.functions[*h])).sum::<usize>()
}

/// Each kernel stays small once inlined. WARP (and some drivers) compile a
/// shader the first time it runs, on the GPU timeline: a kernel that
/// inlined its distance function eight times (5 365 expressions) took
/// 0.5 s on its first frame here and, on a slower CI runner, past the
/// D3D12 watchdog, which reset the adapter. Today's largest is ≈ 2 700.
#[test]
fn kernels_stay_small_after_inlining() {
    const BUDGET: usize = 4000;
    let mut largest = (0, String::new());
    for s in SceneId::ALL {
        let src = sg_geometry::shader_source(s).expect("every engine has a shader");
        let module = sg_render::validate_wgsl(&src).unwrap();
        for ep in &module.entry_points {
            let n = inlined_size(&module, &ep.function);
            if n > largest.0 {
                largest = (n, format!("{} {}", s.name(), ep.name));
            }
            assert!(n <= BUDGET, "{} `{}`: {n} expressions after inlining (budget {BUDGET})", s.name(), ep.name);
        }
    }
    println!("largest kernel after inlining: {} expressions ({})", largest.0, largest.1);
}
