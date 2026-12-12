//! SG-08 (GPU): the Gyroid Ocean kernel against the CPU march and the
//! Curvature Well kernel against the CPU ray integration, ray by ray, and
//! the rasterized quasicrystal against the CPU tiling, pixel by pixel, all
//! from the same frame's uniforms. Needs a GPU adapter.

#[path = "../../../test-support/probes.rs"]
mod common;

use sg_core::params::ParamId;
use sg_core::scenes::SceneId;
use sg_core::state::Quality;
use sg_geometry::engines::quasicrystal::Quasicrystal;
use sg_geometry::engines::{Engine, QualityLimits};
use sg_geometry::lensing::{angle, Lens};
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

#[test]
fn the_rasterized_tiling_is_the_cpu_tiling() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (160u32, 90u32);
    for variant in 0..2 {
        let vs = common::state(SceneId::Quasicrystal, variant, None, 0.5, &[]);
        r.render(&vs, &limits, w, h).unwrap();
        let (_, _, px) = r.read_hdr().unwrap();
        let u = *r.last_uniforms();
        // The same engine on the CPU, advanced once with the same state, has
        // the tiles the renderer uploaded.
        let mut twin = Quasicrystal::new(variant, vs.seed);
        twin.advance(&vs, &limits);
        let inst = &twin.slot(0).unwrap().instances;
        let tris: Vec<([f64; 2], [f64; 2], [f64; 2], f32, f32)> = inst
            .chunks(sg_geometry::engines::quasicrystal::INSTANCE_FLOATS)
            .map(|c| ([c[0] as f64, c[1] as f64], [c[2] as f64, c[3] as f64], [c[4] as f64, c[5] as f64], c[6], c[7]))
            .collect();
        let edge = u.extra[0][0] as f64;
        let cell = 2.0 * edge;
        let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            let (lo, hi) = (
                [t.0[0].min(t.1[0]).min(t.2[0]), t.0[1].min(t.1[1]).min(t.2[1])],
                [t.0[0].max(t.1[0]).max(t.2[0]), t.0[1].max(t.1[1]).max(t.2[1])],
            );
            for gx in (lo[0] / cell).floor() as i64..=(hi[0] / cell).floor() as i64 {
                for gy in (lo[1] / cell).floor() as i64..=(hi[1] / cell).floor() as i64 {
                    grid.entry((gx, gy)).or_default().push(i);
                }
            }
        }
        let (eye, right, up, fwd) = (v3(u.cam_pos), v3(u.cam[0]), v3(u.cam[1]), v3(u.cam[2]));
        let focal = 1.6 * (u.ctrl2[0] as f64).max(0.05);
        let (mut total, mut kind_ok, mut star_ok, mut edge_err) = (0, 0, 0, Vec::new());
        for py in 0..h {
            for pxl in 0..w {
                let sp = screen(pxl, py, w, h);
                let rd = norm3(add3(add3(scale3(right, sp[0]), scale3(up, sp[1])), scale3(fwd, focal)));
                if rd[1] > -1e-3 {
                    continue;
                }
                let t = -eye[1] / rd[1];
                let gp = [eye[0] + t * rd[0], eye[2] + t * rd[2]];
                let cands = grid.get(&((gp[0] / cell).floor() as i64, (gp[1] / cell).floor() as i64));
                let Some(i) = cands.into_iter().flatten().copied().find(|&i| inside(&tris[i], gp)) else { continue };
                let tr = &tris[i];
                let de = seg(gp, tr.0, tr.1).min(seg(gp, tr.0, tr.2));
                let near_any = seg(gp, tr.1, tr.2).min(de) < 0.02 * edge;
                if near_any {
                    continue; // ambiguous at a tile boundary
                }
                let o = ((py * w + pxl) * 4) as usize;
                total += 1;
                kind_ok += (px[o] == tr.3) as usize;
                star_ok += ((px[o + 1] - tr.4).abs() < 2e-3) as usize;
                edge_err.push(((px[o + 2] as f64) - de).abs() / edge);
            }
        }
        edge_err.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = edge_err[edge_err.len() * 95 / 100];
        println!(
            "variant {variant}: {total} ground pixels; tile kind agrees {:.2}%, star weight {:.2}%, edge distance error p95 {p95:.4} edges",
            100.0 * kind_ok as f64 / total as f64,
            100.0 * star_ok as f64 / total as f64
        );
        assert!(total > (w * h / 3) as usize, "variant {variant}: too little ground in view");
        assert!(kind_ok * 1000 >= total * 995 && star_ok * 1000 >= total * 995, "variant {variant}: the GPU drew another tiling");
        assert!(p95 < 0.01, "variant {variant}: edge distances off ({p95})");
    }
}

fn inside(t: &([f64; 2], [f64; 2], [f64; 2], f32, f32), p: [f64; 2]) -> bool {
    let s = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let (d1, d2, d3) = (s(t.0, t.1), s(t.1, t.2), s(t.2, t.0));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

fn seg(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((ab[0] * ap[0] + ab[1] * ap[1]) / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0);
    ((p[0] - a[0] - t * ab[0]).powi(2) + (p[1] - a[1] - t * ab[1]).powi(2)).sqrt()
}

/// Edge glow lights the tile edges only: between renders at 0 % and 100 %
/// edge glow, pixels away from every tile edge — including those on the
/// internal diagonal of each rhomb — are identical. (A barycentric-sign
/// test once made the glow's anti-aliasing width explode along the
/// diagonals.)
#[test]
fn edge_glow_lights_only_tile_edges() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (320u32, 180u32);
    for variant in 0..2 {
        let mut images = Vec::new();
        let mut last = None;
        for density in [0.0, 100.0] {
            let mut vs =
                common::state(SceneId::Quasicrystal, variant, None, 0.5, &[(ParamId::Density, density), (ParamId::Deformation, 0.0)]);
            // Look down over the tiles (the gliding camera otherwise faces the
            // horizon, where tiles are a few pixels across).
            vs.view = [0.0, -0.7];
            // A still frame: the engine must not move between the two renders.
            vs.dt = 0.0;
            r.render(&vs, &limits, w, h).unwrap();
            images.push(r.read_hdr().unwrap().2);
            last = Some(vs);
        }
        let vs = last.unwrap();
        let u = *r.last_uniforms();
        let mut twin = Quasicrystal::new(variant, vs.seed);
        twin.advance(&vs, &limits);
        let tris: Vec<([f64; 2], [f64; 2], [f64; 2], f32, f32)> = twin
            .slot(0)
            .unwrap()
            .instances
            .chunks(sg_geometry::engines::quasicrystal::INSTANCE_FLOATS)
            .map(|c| ([c[0] as f64, c[1] as f64], [c[2] as f64, c[3] as f64], [c[4] as f64, c[5] as f64], c[6], c[7]))
            .collect();
        let edge = u.extra[0][0] as f64;
        let (eye, right, up, fwd) = (v3(u.cam_pos), v3(u.cam[0]), v3(u.cam[1]), v3(u.cam[2]));
        let focal = 1.6 * (u.ctrl2[0] as f64).max(0.05);
        let (mut away, mut away_same, mut near_diag, mut on_edge, mut on_edge_lit) = (0, 0, 0, 0, 0);
        for py in 0..h {
            for pxl in 0..w {
                let sp = screen(pxl, py, w, h);
                let rd = norm3(add3(add3(scale3(right, sp[0]), scale3(up, sp[1])), scale3(fwd, focal)));
                if rd[1] > -0.05 {
                    continue;
                }
                let t = -eye[1] / rd[1];
                let gp = [eye[0] + t * rd[0], eye[2] + t * rd[2]];
                let Some(tr) = tris.iter().find(|tr| inside(tr, gp)) else { continue };
                // Screen footprint of a pixel on the ground, in world units.
                let foot = t * 2.0 / h as f64 / focal / (-rd[1]).max(0.05);
                let de = seg(gp, tr.0, tr.1).min(seg(gp, tr.0, tr.2));
                let o = ((py * w + pxl) * 4) as usize;
                let diff: f32 = (0..3).map(|k| (images[0][o + k] - images[1][o + k]).abs()).sum();
                if de > 0.06 * edge + 3.0 * foot {
                    away += 1;
                    away_same += (diff < 2e-3) as usize;
                    if diff >= 2e-3 && std::env::var_os("SG_GLOW_TRACE").is_some() {
                        println!(
                            "px {pxl},{py}: de/edge {:.3} foot/edge {:.4} diag/foot {:.2} diff {diff:.4} rd.y {:.3}",
                            de / edge,
                            foot / edge,
                            seg(gp, tr.1, tr.2) / foot,
                            rd[1]
                        );
                    }
                    near_diag += (seg(gp, tr.1, tr.2) < 2.0 * foot) as usize;
                } else if de < 0.005 * edge {
                    on_edge += 1;
                    on_edge_lit += (diff > 1e-2) as usize;
                }
            }
        }
        println!(
            "variant {variant}: {away} pixels away from tile edges ({near_diag} on a rhomb diagonal), {:.2}% unchanged by the glow; \
             {on_edge} on an edge, {:.1}% lit",
            100.0 * away_same as f64 / away as f64,
            100.0 * on_edge_lit as f64 / on_edge.max(1) as f64
        );
        assert!(near_diag > 50, "variant {variant}: no diagonal pixels examined");
        assert!(away_same * 1000 >= away * 998, "variant {variant}: glow away from the tile edges");
        assert!(on_edge > 20 && on_edge_lit * 10 >= on_edge * 9, "variant {variant}: edges not lit");
    }
}

#[test]
fn curvature_well_kernel_bends_rays_as_the_cpu_does() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::High) };
    let (w, h) = (64u32, 36u32);
    for variant in 0..3 {
        let vs = common::state(SceneId::CurvatureWell, variant, None, 0.5, &[]);
        r.render(&vs, &limits, w, h).unwrap();
        let (_, _, px) = r.read_hdr().unwrap();
        let u = *r.last_uniforms();
        let e = |i: usize| u.extra[i].map(|x| x as f64);
        let lens = Lens {
            masses: [([e(1)[0], e(1)[1], e(1)[2]], e(0)[0]), ([e(2)[0], e(2)[1], e(2)[2]], e(0)[1])],
            core: e(0)[2],
            horizon: e(0)[3],
            throat: e(1)[3],
        };
        let steps = e(3)[0] as usize;
        let (eye, right, up, fwd) = (v3(u.cam_pos), v3(u.cam[0]), v3(u.cam[1]), v3(u.cam[2]));
        let focal = 1.6 * (u.ctrl2[0] as f64).max(0.05);
        let (mut agree, mut total, mut errors, mut bent) = (0, 0, Vec::new(), 0);
        for py in 0..h {
            for pxl in 0..w {
                let sp = screen(pxl, py, w, h);
                let rd = norm3(add3(add3(scale3(right, sp[0]), scale3(up, sp[1])), scale3(fwd, focal)));
                let t = lens.trace_from(eye, rd, steps, sg_geometry::lensing::STEP_FACTOR, u.extra[5][2] as u8);
                let o = ((py * w + pxl) * 4) as usize;
                let gpu_dir = [px[o] as f64, px[o + 1] as f64, px[o + 2] as f64];
                let flag = px[o + 3].round() as i32;
                let cpu_flag = t.side as i32 + if t.absorbed { 2 } else { 0 };
                total += 1;
                bent += (angle(t.dir, rd) > 0.01) as usize;
                if flag == cpu_flag {
                    agree += 1;
                    if !t.absorbed {
                        errors.push(angle(gpu_dir, t.dir));
                    }
                }
            }
        }
        errors.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = errors.get(errors.len() * 95 / 100).copied().unwrap_or(0.0);
        println!(
            "variant {variant}: {bent} of {total} rays bent by > 0.01 rad (CPU); GPU outcome agreement {:.1}%, direction error p95 {p95:.2e} rad",
            100.0 * agree as f64 / total as f64
        );
        assert!(bent * 10 > total, "variant {variant}: hardly any lensing in view — a weak test");
        assert!(agree * 100 >= total * 99 && p95 < 2e-3, "variant {variant}: GPU and CPU disagree");
    }
}
