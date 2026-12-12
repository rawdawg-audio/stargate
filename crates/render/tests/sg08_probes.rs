//! SG-08 (GPU): the Gyroid Ocean kernel against the CPU march, ray by ray,
//! from the same frame's uniforms. Needs a GPU adapter.

#[path = "../../../test-support/probes.rs"]
mod common;

use sg_core::scenes::SceneId;
use sg_core::state::Quality;
use sg_geometry::engines::QualityLimits;
use sg_geometry::math::{add3, norm3, scale3, V3};
use sg_geometry::periodic::{march, Field};
use sg_render::Renderer;

fn screen(px: u32, py: u32, w: u32, h: u32) -> [f64; 2] {
    [(2.0 * (px as f64 + 0.5) - w as f64) / h as f64, -(2.0 * (py as f64 + 0.5) - h as f64) / h as f64]
}

fn v3(a: [f32; 4]) -> V3 {
    [a[0] as f64, a[1] as f64, a[2] as f64]
}

#[test]
fn gyroid_kernel_hits_where_the_cpu_march_hits() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::High) };
    let (w, h) = (64u32, 36u32);
    for variant in 0..4 {
        let field = Field::of_variant(variant);
        let vs = common::state(SceneId::GyroidOcean, variant, None, 0.5, &[]);
        r.render(&vs, &limits, w, h).unwrap();
        let (_, _, px) = r.read_hdr().unwrap();
        let u = *r.last_uniforms();
        let (eye, right, up, fwd) = (v3(u.cam_pos), v3(u.cam[0]), v3(u.cam[1]), v3(u.cam[2]));
        let focal = 1.6 * (u.ctrl2[0] as f64).max(0.05);
        let k = u.extra[0][0] as f64;
        let (c, t) = (u.extra[0][1] as f64, u.extra[0][2] as f64);
        let (steps, max_dist) = (u.extra[1][1] as usize, u.extra[1][2] as f64);
        let (mut agree, mut total, mut errors, mut hits) = (0, 0, Vec::new(), 0);
        for py in 0..h {
            for pxl in 0..w {
                let sp = screen(pxl, py, w, h);
                let rd = norm3(add3(add3(scale3(right, sp[0]), scale3(up, sp[1])), scale3(fwd, focal)));
                let cpu = march(field, scale3(eye, k), rd, c, t, steps, max_dist).map(|m| m.dist / k);
                let gpu = px[((py * w + pxl) * 4) as usize] as f64;
                total += 1;
                hits += cpu.is_some() as usize;
                if (gpu > 0.0) == cpu.is_some() {
                    agree += 1;
                    if let Some(cd) = cpu {
                        errors.push((gpu - cd).abs() / cd.max(0.05));
                    }
                }
            }
        }
        errors.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = errors.get(errors.len() * 95 / 100).copied().unwrap_or(0.0);
        let frac = agree as f64 / total as f64;
        println!(
            "{field:?}: {hits} of {total} rays hit (CPU); GPU agreement {:.1}%, relative depth error p95 {p95:.4}, max {:.4}",
            100.0 * frac,
            errors.last().copied().unwrap_or(0.0)
        );
        assert!(hits * 5 > total, "{field:?}: the view is mostly empty — a weak test");
        assert!(frac > 0.97 && p95 < 0.01, "{field:?}: agreement {frac}, p95 {p95}");
    }
}
