//! SG-06/07 (GPU): the curved-space and 4D kernels against CPU references
//! computed from the same frame's uniforms. Needs a GPU adapter.

#[path = "../../../test-support/probes.rs"]
mod common;

use sg_core::params::ParamId;
use sg_core::scenes::SceneId;
use sg_core::state::Quality;
use sg_geometry::engines::QualityLimits;
use sg_geometry::hyperbolic::{self as hy, L3};
use sg_geometry::math::{dot4, mul_mv, V4};
use sg_geometry::polytopes::vertices600;
use sg_render::Renderer;

fn screen(px: u32, py: u32, w: u32, h: u32) -> [f64; 2] {
    [(2.0 * (px as f64 + 0.5) - w as f64) / h as f64, -(2.0 * (py as f64 + 0.5) - h as f64) / h as f64]
}

fn v3(a: [f32; 4]) -> L3 {
    [a[0] as f64, a[1] as f64, a[2] as f64]
}

/// CPU twin of the hyperbolic kernel's `scene_de` (f64).
fn hyper_de(u: &sg_geometry::uniforms::FrameUniforms, x: L3, h: f64) -> f64 {
    let n = [v3(u.extra[0]), v3(u.extra[1]), v3(u.extra[2])];
    let mut x = x;
    for _ in 0..64 {
        let mut done = true;
        for k in &n {
            let d = hy::lorentz(x, *k);
            if d < 0.0 {
                x = hy::add(x, hy::scale(*k, -2.0 * d));
                done = false;
            }
        }
        if done {
            break;
        }
        x = hy::reproject(x);
    }
    let r = u.extra[3][0] as f64;
    let (thick, arch_w, wall_h) = (u.extra[3][1] as f64, u.extra[3][2] as f64, u.extra[3][3] as f64);
    let dw = r * hy::lorentz(x, n[2]).abs().asinh();
    let foot = hy::reproject(hy::add(x, hy::scale(n[2], -hy::lorentz(x, n[2]))));
    let along = r * (-hy::lorentz(foot, v3(u.extra[5]))).max(1.0).acosh();
    let k = (along / arch_w.max(1e-3)).clamp(0.0, 1.0);
    let open_top = if along <= arch_w { 0.72 * wall_h * (1.0 - k * k).max(0.0).sqrt() } else { 0.0 };
    let dh = (dw - thick).max(0.0);
    let dv = if h > wall_h {
        h - wall_h
    } else if h < open_top {
        open_top - h
    } else {
        0.0
    };
    (dh * dh + dv * dv).sqrt().min(h.max(0.0))
}

#[test]
fn hyperbolic_kernel_traces_the_same_product_geodesics_as_the_cpu_at_two_radii() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (64u32, 36u32);
    let mut maps: Vec<Vec<f64>> = Vec::new();
    for radius in [1.0, 3.0] {
        let vs = common::state(SceneId::HyperbolicLabyrinth, 0, None, 0.5, &[(ParamId::CurvatureRadius, radius), (ParamId::Travel, 0.0)]);
        r.render(&vs, &limits, w, h).unwrap();
        let (_, _, hdr) = r.read_hdr().unwrap();
        let u = *r.last_uniforms();
        let p = v3(u.cam[0]);
        let (fwd, right) = (v3(u.cam[1]), v3(u.cam[2]));
        let (h0, pitch) = (u.cam_pos[1] as f64, u.cam_pos[2] as f64);
        let rr = u.extra[3][0] as f64;
        let focal = 1.5 * u.ctrl2[0] as f64;
        let (mut agree, mut total, mut errors, mut map) = (0, 0, Vec::new(), Vec::new());
        for py in 0..h {
            for px in 0..w {
                let sp = screen(px, py, w, h);
                let n = (sp[0] * sp[0] + sp[1] * sp[1] + focal * focal).sqrt();
                let d = [sp[0] / n, sp[1] / n, focal / n];
                let (cp, spp) = (pitch.cos(), pitch.sin());
                let d = [d[0], d[1] * cp + d[2] * spp, -d[1] * spp + d[2] * cp];
                let horiz = (d[0] * d[0] + d[2] * d[2]).sqrt();
                let uu = hy::scale(hy::add(hy::scale(right, d[0]), hy::scale(fwd, d[2])), 1.0 / horiz.max(1e-6));
                let max_s = (6.5 * rr / horiz.max(0.05)).min(40.0) * u.extra[4][1] as f64;
                let mut s = 0.0;
                let mut hit = None;
                for _ in 0..(u.extra[4][0] as usize).min(160) {
                    let a = s * horiz / rr;
                    let x = hy::reproject(hy::add(hy::scale(p, a.cosh()), hy::scale(uu, a.sinh())));
                    let de = hyper_de(&u, x, h0 + s * d[1]);
                    if de < 0.002 * (1.0 + s) {
                        hit = Some(s);
                        break;
                    }
                    s += 0.85 * de;
                    if s > max_s {
                        break;
                    }
                }
                let i = ((py * w + px) * 4) as usize;
                let gs = hdr[i] as f64;
                total += 1;
                map.push(hit.unwrap_or(-1.0));
                if (gs > 0.0) == hit.is_some() {
                    agree += 1;
                    if let Some(cs) = hit {
                        errors.push((gs - cs).abs() / cs.max(0.05));
                    }
                }
            }
        }
        let frac = agree as f64 / total as f64;
        errors.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = errors.get(errors.len() * 95 / 100).copied().unwrap_or(0.0);
        let worst = errors.last().copied().unwrap_or(0.0);
        println!("H²×R probe R = {radius}: agreement {:.1}%, relative depth error p95 {p95:.4}, max {worst:.4}", 100.0 * frac);
        assert!(frac > 0.95, "R {radius}: GPU and CPU disagree on {:.1}% of rays", 100.0 * (1.0 - frac));
        assert!(p95 < 0.02, "R {radius}: depth error p95 {p95}");
        maps.push(map);
    }
    // Same camera, same FOV, same tiling angles: only R differs, and the
    // traced depths differ pixel by pixel (the geometry changed).
    let changed = maps[0].iter().zip(&maps[1]).filter(|(a, b)| (*a - *b).abs() > 0.1 * a.abs().max(b.abs()).max(0.05)).count();
    println!("pixels whose depth changed by more than 10% between R = 1 and R = 3: {changed} of {}", maps[0].len());
    assert!(changed * 4 > maps[0].len(), "the curvature radius barely changed the traced geometry");
}

#[test]
fn spherical_kernel_finds_the_600_cell_balls_the_cpu_finds() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let limits = QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) };
    let (w, h) = (48u32, 27u32);
    let verts = vertices600();
    for radius in [1.0, 2.5] {
        let vs = common::state(SceneId::SphericalContinuum, 1, None, 0.5, &[(ParamId::CurvatureRadius, radius)]);
        r.render(&vs, &limits, w, h).unwrap();
        let (_, _, hdr) = r.read_hdr().unwrap();
        let u = *r.last_uniforms();
        let col = |k: usize| -> V4 { std::array::from_fn(|i| u.cam[k][i] as f64) };
        let (p, f, rt, up) = (col(0), col(1), col(2), col(3));
        let aux: sg_geometry::math::M4 = std::array::from_fn(|c| std::array::from_fn(|k| u.aux[c][k] as f64));
        let rr = u.extra[0][0] as f64;
        // The kernel's radius pulse: radius · (1 + 0.4 · deformation · sin(0.7 t)).
        let ball = u.extra[0][1] as f64 * (1.0 + 0.4 * u.ctrl1[0] as f64 * (u.time[0] as f64 * 0.7).sin());
        let focal = 1.5 * u.ctrl2[0] as f64;
        let (mut agree, mut total, mut errors) = (0, 0, Vec::new());
        for py in 0..h {
            for px in 0..w {
                let sp = screen(px, py, w, h);
                let n = (sp[0] * sp[0] + sp[1] * sp[1] + focal * focal).sqrt();
                let mut d: V4 = std::array::from_fn(|i| (rt[i] * sp[0] + up[i] * sp[1] + f[i] * focal) / n);
                let dl = dot4(d, d).sqrt();
                d = d.map(|x| x / dl);
                let mut s = 0.0;
                let mut hit = None;
                for _ in 0..(u.extra[0][3] as usize).min(160) {
                    let a = s / rr;
                    let x: V4 = std::array::from_fn(|i| a.cos() * p[i] + a.sin() * d[i]);
                    let x = mul_mv(&aux, x);
                    let best = verts.iter().map(|v| dot4(x, *v)).fold(-1.0, f64::max);
                    let dm = best.clamp(-1.0, 1.0).acos() * rr - ball;
                    if dm < 0.002 * (1.0 + s) {
                        hit = Some(s);
                        break;
                    }
                    s += dm.max(0.001);
                    if s > 3.0 * std::f64::consts::PI * rr * u.extra[1][3] as f64 {
                        break;
                    }
                }
                let i = ((py * w + px) * 4) as usize;
                let gs = hdr[i] as f64;
                total += 1;
                if (gs > 0.0) == hit.is_some() {
                    agree += 1;
                    if let Some(cs) = hit {
                        errors.push((gs - cs).abs() / cs.max(0.05));
                    }
                }
            }
        }
        let frac = agree as f64 / total as f64;
        errors.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = errors.get(errors.len() * 95 / 100).copied().unwrap_or(0.0);
        // Silhouette rays can graze one ball in f32 and miss it in f64 and
        // hit the next one along the same great circle: reported, bounded by p95.
        println!(
            "S³ probe R = {radius}: agreement {:.1}%, relative depth error p95 {p95:.4}, max {:.4}",
            100.0 * frac,
            errors.last().copied().unwrap_or(0.0)
        );
        assert!(frac > 0.95 && p95 < 0.02, "R {radius}: agreement {frac}, p95 error {p95}");
    }
}
