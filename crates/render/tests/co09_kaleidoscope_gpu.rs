//! CO-09 (GPU): Kaleidoscopic Infinity's kernel computes the CPU twin's
//! field (`crate::kaleido::field`) from the frame's own uniforms, pixel by
//! pixel, for all three variants — so the GPU picture carries the twin's
//! exact dihedral invariance. Needs a GPU adapter.

#[path = "../../../test-support/probes.rs"]
mod common;

use sg_core::params::ParamId;
use sg_core::scenes::SceneId;
use sg_core::state::Quality;
use sg_geometry::engines::QualityLimits;
use sg_geometry::kaleido::{field, Params};
use sg_render::Renderer;

#[test]
fn the_kernel_draws_the_twins_field_for_every_variant() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (96u32, 54u32);
    for variant in 0..3 {
        for (sym, def) in [(0.3, 0.2), (0.7, 0.6)] {
            let vs = common::state(
                SceneId::KaleidoscopicInfinity,
                variant,
                None,
                0.7,
                &[(ParamId::Symmetry, sym * 100.0), (ParamId::Deformation, def * 100.0)],
            );
            let mut still = vs;
            still.dt = 0.0;
            r.render(&still, &limits, w, h).unwrap();
            let (_, _, px) = r.read_hdr().unwrap();
            let u = *r.last_uniforms();
            let n = u.extra[0][if u.extra[0][2] >= 1.0 { 1 } else { 0 }] as u32;
            let k = Params {
                n,
                layers: u.extra[0][3] as u32,
                twist: u.extra[1][1] as f64,
                density: u.extra[1][3] as f64,
                travel: u.extra[2][0] as f64,
                c: [u.extra[3][0] as f64, u.extra[3][1] as f64],
            };
            let (rot, scale) = (u.extra[1][0] as f64, u.extra[1][2] as f64);
            let (mut agree, mut total) = (0, 0);
            for py in 0..h {
                for pxl in 0..w {
                    let x = (2.0 * (pxl as f64 + 0.5) - w as f64) / h as f64;
                    let y = -(2.0 * (py as f64 + 0.5) - h as f64) / h as f64;
                    let (c, s) = (rot.cos(), rot.sin());
                    // WGSL rot2(a) * v: columns (c, s), (−s, c).
                    let p = [(c * x - s * y) * scale, (s * x + c * y) * scale];
                    let cpu = field(variant, p, &k);
                    let gpu = px[((py * w + pxl) * 4) as usize] as f64;
                    total += 1;
                    // f32 and half-float storage: relative tolerance.
                    if (cpu - gpu).abs() <= 0.02 + 0.02 * cpu.abs() {
                        agree += 1;
                    }
                }
            }
            let frac = agree as f64 / total as f64;
            println!("variant {variant}, N {n}, twist {:.2}: {:.1}% of pixels match the twin", k.twist, 100.0 * frac);
            // Thin contour lines are steep: a few pixels on their flanks may
            // round differently between f32 and f64.
            assert!(frac > 0.97, "variant {variant}: GPU field differs from the twin on {:.1}% of pixels", 100.0 * (1.0 - frac));
        }
    }
}
