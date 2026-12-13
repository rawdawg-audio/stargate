//! SG-07 (GPU): the rendered topology. The rasterized One-Sided surfaces
//! show their orientation reversal at the seam; a camera walk through the
//! Impossible Cathedral's doorway is seamless while the camera's position
//! jumps by the loop's holonomy. Needs a GPU adapter.

#[path = "../../../test-support/probes.rs"]
mod common;

use sg_core::params::{ParamId, ParamValues};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput};
use sg_core::state::{Prefs, Quality};
use sg_geometry::engines::QualityLimits;
use sg_geometry::portals::{rise, S};
use sg_geometry::topology::Surface;
use sg_render::Renderer;

fn limits() -> QualityLimits {
    QualityLimits { render_scale: 1.0, ..QualityLimits::for_tier(Quality::Medium) }
}

/// Circular distance on [0, 1).
fn cdist(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(1.0);
    d.min(1.0 - d)
}

#[test]
fn rasterized_surfaces_flip_orientation_exactly_at_the_seam() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    r.set_probe(true);
    let (w, h) = (480u32, 300u32);
    for variant in 0..3 {
        let s = Surface::of_variant(variant);
        // The identification in texture coordinates (uv.y spans v's range).
        let seam = |y: f32| -> f32 {
            match s {
                Surface::Mobius => 1.0 - y,
                Surface::Klein8 => (1.0 - y).rem_euclid(1.0),
                Surface::KleinBottle => (0.5 - y).rem_euclid(1.0),
            }
        };
        let (mut seam_pairs, mut seam_flipped, mut seam_identified) = (0usize, 0usize, 0usize);
        let (mut inner_pairs, mut inner_same) = (0usize, 0usize);
        // A few moments of the slow orbit, so the seam is seen from several sides.
        // The classic bottle's seam is the neck circle at its bottom: look
        // from below (the user's pitch offset) for that one.
        let pitch = if s == Surface::KleinBottle { -1.1 } else { 0.0 };
        for seconds in [0.5, 4.0, 8.0, 12.0, 16.0] {
            let mut vs = common::state(SceneId::OneSidedUniverse, variant, None, seconds, &[(ParamId::Motion, 1.0)]);
            vs.view = [0.0, pitch];
            r.render(&vs, &limits(), w, h).unwrap();
            let (_, _, px) = r.read_hdr().unwrap();
            let at = |x: i64, y: i64| -> Option<(f32, f32, bool)> {
                if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                    return None;
                }
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                (px[i + 2].abs() > 0.5).then(|| (px[i], px[i + 1], px[i + 2] > 0.0))
            };
            // How far v moves per pixel on one side of the seam: the step
            // from a pixel to the next one further from the seam.
            let rate = |p: (f32, f32, bool), q: Option<(f32, f32, bool)>| -> Option<f32> {
                q.filter(|q| (q.0 - p.0).abs() < 0.05 && q.2 == p.2).map(|q| cdist(p.1, q.1))
            };
            for y in 0..h as i64 - 1 {
                for x in 0..w as i64 - 1 {
                    let Some(a) = at(x, y) else { continue };
                    for (dx, dy) in [(1, 0), (0, 1)] {
                        let Some(b) = at(x + dx, y + dy) else { continue };
                        let across = (a.0 > 0.97 && b.0 < 0.03) || (b.0 > 0.97 && a.0 < 0.03);
                        if across {
                            let (hi, lo) = if a.0 > b.0 { (a, b) } else { (b, a) };
                            // Judge only pairs whose local v rate is measurable
                            // (not at an edge or a silhouette).
                            let (Some(ra), Some(rb)) = (rate(a, at(x - dx, y - dy)), rate(b, at(x + 2 * dx, y + 2 * dy))) else { continue };
                            seam_pairs += 1;
                            // Neighbours on the surface: at the identified v. (The
                            // Klein immersions cross themselves, so some
                            // neighbouring pixels lie on another sheet.)
                            if cdist(lo.1, seam(hi.1)) <= 0.01 + 1.5 * ra.max(rb) {
                                seam_identified += 1;
                                seam_flipped += (hi.2 != lo.2) as usize;
                            }
                        } else if a.0 > 0.05 && a.0 < 0.95 && (a.0 - b.0).abs() < 0.02 && cdist(a.1, b.1) < 0.03 {
                            inner_pairs += 1;
                            inner_same += (a.2 == b.2) as usize;
                        }
                    }
                }
            }
        }
        let flipped = seam_flipped as f64 / seam_identified.max(1) as f64;
        let identified = seam_identified as f64 / seam_pairs.max(1) as f64;
        let same = inner_same as f64 / inner_pairs.max(1) as f64;
        println!(
            "{s:?}: {seam_pairs} neighbouring pixels across the seam, {:.1}% at the identified v, of which {:.1}% change face; \
             {inner_pairs} pairs elsewhere keep their face {:.2}%",
            100.0 * identified,
            100.0 * flipped,
            100.0 * same
        );
        assert!(seam_pairs >= 40, "{s:?}: seam barely visible ({seam_pairs} pairs)");
        assert!(identified > 0.8, "{s:?}: neighbours across the seam are not at the identified v");
        assert!(flipped > 0.97, "{s:?}: the rasterized face does not flip across the seam");
        assert!(inner_pairs > 1000 && same > 0.98, "{s:?}: face changes away from the seam");
    }
}

#[test]
fn walking_through_the_doorway_is_seamless_while_the_camera_jumps_by_the_holonomy() {
    let Some(g) = common::gpu() else { return };
    let mut r = Renderer::new(g).unwrap();
    let (w, h) = (96u32, 54u32);
    for variant in 0..3 {
        let mut p = ParamValues::default();
        p.select_scene(SceneId::Paradox);
        p.set(ParamId::Variant, variant as f64);
        // Walk slowly forwards: the seeded start lies a little before the doorway.
        p.set(ParamId::Travel, 0.3);
        let routes = sg_core::presets::default_routes();
        let prefs = Prefs { comfort: false, ..Prefs::default() };
        let mut sim = Simulation::with_params(&p);
        let mut prev: Option<([f32; 4], Vec<f32>, Vec<f32>)> = None;
        let mut walk: Vec<Step> = Vec::new();
        let mut crossing = None;
        for _ in 0..900 {
            let vs = sim.step(&StepInput { params: &p, routes: &routes, prefs: &prefs, features: None, dt: 1.0 / 30.0, view: [0.0, 0.0] });
            r.set_probe(true);
            r.render(&vs, &limits(), w, h).unwrap();
            let (_, _, probe) = r.read_hdr().unwrap();
            let cam = r.last_uniforms().cam_pos;
            // The same state again (dt 0: the engine does not move), in colour.
            r.set_probe(false);
            r.render(&still(vs), &limits(), w, h).unwrap();
            let (_, _, colour) = r.read_hdr().unwrap();
            if let Some((pcam, pprobe, pcolour)) = &prev {
                let jump = ((cam[0] - pcam[0]).powi(2) + (cam[1] - pcam[1]).powi(2) + (cam[2] - pcam[2]).powi(2)).sqrt();
                let step = Step::between(pprobe, &probe, pcolour, &colour);
                if jump > 1.0 {
                    crossing = Some((*pcam, cam, step));
                    break;
                }
                if std::env::var_os("SG_WALK_TRACE").is_some() {
                    println!(
                        "step {}: cam {cam:?} colour {:.4} depth p90 {:.4} hit {:.3}",
                        walk.len(),
                        step.colour,
                        step.depth_p90,
                        step.hit_agreement
                    );
                }
                walk.push(step);
            }
            prev = Some((cam, probe, colour));
        }
        let (before, after, at) = crossing.unwrap_or_else(|| panic!("variant {variant}: the walk never crossed the doorway"));
        assert!(walk.len() >= 20, "variant {variant}: too short a walk before the doorway");
        // The baseline: the last steps before the doorway, taken inside the
        // same alcove with the same view of the hall.
        let near = &walk[walk.len() - 12..];
        let max = |f: fn(&Step) -> f32| near.iter().map(f).fold(0.0f32, f32::max);
        let min = |f: fn(&Step) -> f32| near.iter().map(f).fold(1.0f32, f32::min);
        let (walk_colour, walk_depth, walk_hit) = (max(|s| s.colour), max(|s| s.depth_p90), min(|s| s.hit_agreement));
        println!(
            "variant {variant}: camera {before:?} → {after:?}; rays through a door {:.1}% → {:.1}%; at the doorway: colour change {:.4}, \
             depth change p90 {:.4}, hit agreement {:.1}% (the 12 steps before it: colour ≤ {walk_colour:.4}, depth p90 ≤ {walk_depth:.4}, \
             hit agreement ≥ {:.1}%)",
            100.0 * at.through.0,
            100.0 * at.through.1,
            at.colour,
            at.depth_p90,
            100.0 * at.hit_agreement,
            100.0 * walk_hit
        );
        // The camera jumped in the chart by the holonomy …
        if variant == 0 {
            let hh = rise(0.2) as f32;
            assert!(((before[1] - after[1]) - hh).abs() < 0.15, "variant 0: fell {} (rise {hh})", before[1] - after[1]);
        } else if variant == 1 {
            assert!(((before[2] - after[2]) - 2.0 * S as f32).abs() < 0.2, "variant 1: z {} → {}", before[2], after[2]);
        } else {
            // Cross halls: back to the start of the nave, rolled a quarter
            // turn about its axis (y → z, z → −y).
            let hl = sg_geometry::portals::HALL_L as f32;
            assert!((before[0] - after[0] - hl).abs() < 0.2, "variant 2: x {} → {}", before[0], after[0]);
            assert!(
                (after[1] + before[2]).abs() < 0.05 && (after[2] - before[1]).abs() < 0.05,
                "variant 2: not rolled: {before:?} → {after:?}"
            );
        }
        // … while before it every ray looked through the door and after it
        // none does …
        assert!(at.through.0 > 0.9 && at.through.1 < 0.1, "variant {variant}: rays did not cross the doorway");
        // … and the picture changes no more than on any ordinary step.
        assert!(at.depth_p90 <= 1.5 * walk_depth + 0.005, "variant {variant}: the depth map jumps at the doorway");
        assert!(at.hit_agreement >= walk_hit - 0.005, "variant {variant}: hits appear or vanish at the doorway");
        assert!(at.colour <= 1.5 * walk_colour + 1e-3, "variant {variant}: visible seam at the doorway");
    }
}

/// Paradox, Recursive Megastructure: when the camera's level reaches 1 it
/// is re-expressed by the similarity's inverse — its coordinates jump by a
/// factor 1/REC_S — and, the scene being self-similar, the picture changes
/// no more than on an ordinary step.
#[test]
fn the_recursive_re_expression_is_seamless_while_the_coordinates_rescale() {
    let Some(g) = common::gpu() else { return };
    let (w, h) = (96u32, 54u32);
    let mut p = ParamValues::default();
    p.select_scene(SceneId::Paradox);
    p.set(ParamId::Variant, 3.0);
    p.set(ParamId::Travel, 0.6);
    let prefs = Prefs { comfort: false, ..Prefs::default() };
    // A deterministic flight: frames of 1/30 s, then (from frame `fine_from`)
    // steps of 1/1500 s. Returns per step the colour change and the
    // camera's coordinate ratio; stops after the re-expression.
    let fly = |fine_from: usize| -> Vec<(f32, f32)> {
        let mut r = Renderer::new(g.clone()).unwrap();
        let mut sim = Simulation::with_params(&p);
        let mut prev: Option<([f32; 4], Vec<f32>)> = None;
        let mut out = Vec::new();
        for i in 0..fine_from + 400 {
            let dt = if i < fine_from { 1.0 / 30.0 } else { 1.0 / 1500.0 };
            let vs = sim.step(&StepInput { params: &p, routes: &[], prefs: &prefs, features: None, dt, view: [0.0, 0.0] });
            r.render(&vs, &limits(), w, h).unwrap();
            let (_, _, colour) = r.read_hdr().unwrap();
            let cam = r.last_uniforms().cam_pos;
            if let Some((pcam, pcol)) = &prev {
                let n = colour.len() / 4;
                let change =
                    colour.chunks(4).zip(pcol.chunks(4)).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>()).sum::<f32>()
                        / n as f32;
                let ratio = (cam[0] * cam[0] + cam[1] * cam[1] + cam[2] * cam[2]).sqrt()
                    / (pcam[0] * pcam[0] + pcam[1] * pcam[1] + pcam[2] * pcam[2]).sqrt();
                out.push((change, ratio));
                if ratio > 1.5 {
                    break;
                }
            }
            prev = Some((cam, colour));
        }
        out
    };
    // First the coarse flight finds the frame of the re-expression…
    let coarse = fly(usize::MAX / 2);
    let seam = coarse.iter().position(|s| s.1 > 1.5).expect("the camera never reached the next level");
    let ratio = coarse[seam].1;
    // …then the same flight again, crossing it in steps of 1/1500 s: the
    // motion between two steps is tiny, so a pop of the levels (weights or
    // colours keyed to the absolute level) would stand out.
    let fine = fly(seam.saturating_sub(2));
    let at = fine.iter().position(|s| s.1 > 1.5).expect("the fine flight did not reach the re-expression");
    let change = fine[at].0;
    let before = &fine[at.saturating_sub(20)..at];
    let ordinary = before.iter().map(|s| s.0).fold(0.0f32, f32::max);
    println!(
        "recursion: coordinates ×{ratio:.3} (1/REC_S = {:.3}); colour change at the re-expression {change:.5}, ordinary 1/1500 s steps ≤ {ordinary:.5}",
        1.0 / sg_geometry::portals::REC_S
    );
    assert!(before.len() >= 10, "too few fine steps before the re-expression");
    assert!((ratio as f64 - 1.0 / sg_geometry::portals::REC_S).abs() < 0.05, "the jump is not the similarity");
    assert!(change <= 3.0 * ordinary + 2e-3, "visible seam at the re-expression");
}

/// How much the picture changed between two consecutive frames.
struct Step {
    /// Mean absolute RGB change per pixel.
    colour: f32,
    /// 90th percentile of the absolute depth change of rays that hit in both.
    depth_p90: f32,
    /// Fraction of rays that hit in both frames or miss in both.
    hit_agreement: f32,
    /// Fraction of rays that crossed a doorway, before and after.
    through: (f32, f32),
}

impl Step {
    fn between(pb: &[f32], pa: &[f32], cb: &[f32], ca: &[f32]) -> Step {
        let n = pb.len() / 4;
        let colour = ca.chunks(4).zip(cb.chunks(4)).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>()).sum::<f32>() / n as f32;
        let mut dt = Vec::new();
        let (mut same, mut tb, mut ta) = (0usize, 0usize, 0usize);
        for i in 0..n {
            let (b, a) = (pb[i * 4], pa[i * 4]);
            same += ((b > 0.0) == (a > 0.0)) as usize;
            if b > 0.0 && a > 0.0 {
                dt.push((b - a).abs());
            }
            tb += (pb[i * 4 + 1] >= 1.0) as usize;
            ta += (pa[i * 4 + 1] >= 1.0) as usize;
        }
        dt.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let depth_p90 = dt.get(dt.len() * 9 / 10).copied().unwrap_or(f32::MAX);
        Step { colour, depth_p90, hit_agreement: same as f32 / n as f32, through: (tb as f32 / n as f32, ta as f32 / n as f32) }
    }
}

/// `vs` with no time step: rendering it again does not advance the engine.
fn still(mut vs: sg_core::sim::VisualState) -> sg_core::sim::VisualState {
    vs.dt = 0.0;
    vs
}
