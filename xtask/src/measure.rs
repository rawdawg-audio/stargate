//! `cargo xtask co-measure`: musical causality measured on rendered frames
//! (Chromatic Odyssey addendum §13). Every number comes from the production
//! analyzer → simulation → renderer pipeline over the deterministic PCM
//! fixtures of `test-support/music.rs`.
//!
//! Pairs are rendered with identical seed, start pose, frame clock and
//! state; only the input differs, and the two inputs are bit-identical up to
//! the change, so a matched-time difference is caused by the input alone
//! (autonomous motion cancels exactly). Metrics:
//!
//! * colour: OKLab ΔE per pixel (L in 0…1); fractions of the *visible*
//!   pixels (L ≥ 0.05 in either frame) over 0.03, split into the chromatic
//!   part `√(Δa²+Δb²)` and the lightness part `|ΔL|`;
//! * structure: 12×12-block matching on OKLab L (±10 px search); the share of
//!   textured blocks displaced by ≥ 4 % of the frame width;
//! * controls: the largest change of an effective control in its normalized
//!   range, and the camera displacement;
//! * hue: OKLCh hue sectors (12 × 30°) holding ≥ 1 % of the saturated pixels;
//! * latency: first frame of a paired run that differs from its control
//!   (any pixel; and "meaningful": ≥ 0.5 % of pixels with ΔE ≥ 0.02), minus
//!   the event time.

#[path = "../../test-support/music.rs"]
pub mod music;

use music::{Fixture, Segment};
use serde_json::{json, Value};
use sg_core::modulation::Route;
use sg_core::params::{ParamId, ParamValues};
use sg_core::sim::Controls;
use sg_core::state::{Prefs, Quality};
use sg_render::offline::{self, OfflineAudio, OfflineOptions};
use sg_render::{GpuContext, Renderer};
use std::sync::Arc;

/// One frame reduced to what the metrics need.
#[derive(Clone)]
pub struct Shot {
    pub time: f64,
    pub w: usize,
    pub h: usize,
    pub lab: Vec<[f32; 3]>,
    pub controls: Controls,
    pub cam: [f32; 3],
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// OKLab of a linear-sRGB colour (Ottosson 2020).
pub fn oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let l = 0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_99 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l, m, s) = (l.max(0.0).cbrt(), m.max(0.0).cbrt(), s.max(0.0).cbrt());
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

pub fn lab_image(w: u32, h: u32, rgba: &[u8]) -> Vec<[f32; 3]> {
    let lut: Vec<f32> = (0..=255u8).map(srgb_to_linear).collect();
    (0..(w * h) as usize).map(|i| oklab(lut[rgba[4 * i] as usize], lut[rgba[4 * i + 1] as usize], lut[rgba[4 * i + 2] as usize])).collect()
}

/// Colour and structure differences of two frames of the same size.
#[derive(Clone, Copy, Debug, Default)]
pub struct Diff {
    pub visible: f64,
    /// Share of visible pixels with ΔE ≥ 0.03.
    pub de: f64,
    pub chroma: f64,
    pub light: f64,
    pub de_mean: f64,
    /// Share of all pixels with ΔE ≥ 0.02 (latency criterion).
    pub de02_all: f64,
    pub any: bool,
    /// Share of textured blocks displaced ≥ 4 % of the width.
    pub moved4: f64,
    /// 90th percentile block displacement, fraction of the width.
    pub disp_p90: f64,
    pub ctrl: f64,
    pub cam: f64,
}

pub fn diff(a: &Shot, b: &Shot, structure: bool) -> Diff {
    let n = a.lab.len().min(b.lab.len());
    let (mut vis, mut de, mut ch, mut li, mut sum, mut de02) = (0usize, 0usize, 0usize, 0usize, 0.0f64, 0usize);
    let mut any = false;
    for i in 0..n {
        let (p, q) = (a.lab[i], b.lab[i]);
        let (dl, da, db) = (p[0] - q[0], p[1] - q[1], p[2] - q[2]);
        let e = (dl * dl + da * da + db * db).sqrt();
        any |= e > 0.0;
        if e >= 0.02 {
            de02 += 1;
        }
        if p[0] >= 0.05 || q[0] >= 0.05 {
            vis += 1;
            sum += e as f64;
            if e >= 0.03 {
                de += 1;
            }
            if (da * da + db * db).sqrt() >= 0.03 {
                ch += 1;
            }
            if dl.abs() >= 0.03 {
                li += 1;
            }
        }
    }
    let v = vis.max(1) as f64;
    let (moved4, disp_p90) = if structure { displacement(a, b) } else { (0.0, 0.0) };
    Diff {
        visible: vis as f64 / n.max(1) as f64,
        de: de as f64 / v,
        chroma: ch as f64 / v,
        light: li as f64 / v,
        de_mean: sum / v,
        de02_all: de02 as f64 / n.max(1) as f64,
        any,
        moved4,
        disp_p90,
        ctrl: control_change(&a.controls, &b.controls),
        cam: ((a.cam[0] - b.cam[0]).powi(2) + (a.cam[1] - b.cam[1]).powi(2) + (a.cam[2] - b.cam[2]).powi(2)).sqrt() as f64,
    }
}

/// Block matching of OKLab lightness.
fn displacement(a: &Shot, b: &Shot) -> (f64, f64) {
    let (w, h) = (a.w as i64, a.h as i64);
    let bs = 12i64;
    let r = 10i64;
    let l = |s: &Shot, x: i64, y: i64| s.lab[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize][0];
    let mut disps = Vec::new();
    let mut by = r;
    while by + bs + r <= h {
        let mut bx = r;
        while bx + bs + r <= w {
            let (mut m, mut m2) = (0.0f32, 0.0f32);
            for y in by..by + bs {
                for x in bx..bx + bs {
                    let v = l(a, x, y);
                    m += v;
                    m2 += v * v;
                }
            }
            let cnt = (bs * bs) as f32;
            let var = m2 / cnt - (m / cnt).powi(2);
            if var.sqrt() >= 0.03 {
                let ssd = |dx: i64, dy: i64| {
                    let mut s = 0.0f32;
                    for y in by..by + bs {
                        for x in bx..bx + bs {
                            let d = l(a, x, y) - l(b, x + dx, y + dy);
                            s += d * d;
                        }
                    }
                    s
                };
                let zero = ssd(0, 0);
                let mut best = (zero, 0i64, 0i64);
                for dy in -r..=r {
                    for dx in -r..=r {
                        let s = ssd(dx, dy);
                        if s < best.0 {
                            best = (s, dx, dy);
                        }
                    }
                }
                // A shift counts only if it explains the block clearly better
                // than staying put (brightness changes are not motion).
                let d = if best.0 < 0.5 * zero && zero > 1e-4 * cnt { ((best.1 * best.1 + best.2 * best.2) as f64).sqrt() } else { 0.0 };
                disps.push(d / w as f64);
            }
            bx += bs;
        }
        by += bs;
    }
    if disps.is_empty() {
        return (0.0, 0.0);
    }
    let moved = disps.iter().filter(|d| **d >= 0.04).count() as f64 / disps.len() as f64;
    disps.sort_by(|x, y| x.partial_cmp(y).unwrap());
    (moved, disps[(0.9 * (disps.len() - 1) as f64).round() as usize])
}

/// Largest change of an effective control, in units of its range.
pub fn control_change(a: &Controls, b: &Controls) -> f64 {
    let log = |x: f64, lo: f64, hi: f64| (x.max(lo) / lo).ln() / (hi / lo).ln();
    let v = |c: &Controls| {
        [
            log(c.scale, 0.25, 8.0),
            c.detail,
            log(c.curvature_radius, 0.5, 8.0),
            c.symmetry,
            c.deformation,
            0.5 * c.dim_rotation,
            c.density,
            0.5 * c.travel,
            c.complexity,
            c.ripple,
            0.5 * c.asymmetry,
            0.5 * c.view_roll,
        ]
    };
    v(a).iter().zip(v(b).iter()).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}

/// Hue sectors (12 × 30° in OKLCh) holding ≥ 1 % of the saturated pixels,
/// the covered arc (360° minus the largest empty gap) and the share of
/// clipped-white pixels.
pub fn hue_coverage(shot: &Shot, rgba_white: f64) -> Value {
    let mut bins = [0usize; 12];
    let mut sat = 0usize;
    for p in &shot.lab {
        let c = (p[1] * p[1] + p[2] * p[2]).sqrt();
        if c >= 0.06 && (0.15..=0.97).contains(&p[0]) {
            let h = p[2].atan2(p[1]).to_degrees().rem_euclid(360.0);
            bins[((h / 30.0) as usize).min(11)] += 1;
            sat += 1;
        }
    }
    let on: Vec<bool> = bins.iter().map(|b| sat > 0 && *b as f64 >= 0.01 * sat as f64).collect();
    let sectors = on.iter().filter(|x| **x).count();
    let mut gap = 0;
    let mut best_gap = if sectors == 0 { 12 } else { 0 };
    for i in 0..24 {
        if on[i % 12] {
            gap = 0;
        } else {
            gap += 1;
            best_gap = best_gap.max(gap.min(12));
        }
    }
    json!({ "saturated_share": sat as f64 / shot.lab.len().max(1) as f64, "sectors": sectors,
            "covered_arc_deg": 360 - 30 * best_gap, "white_clipped_share": rgba_white })
}

struct Rig {
    renderer: Renderer,
    width: u32,
    height: u32,
    quality: Quality,
}

impl Rig {
    fn run(
        &mut self,
        fx: &Fixture,
        params: &ParamValues,
        routes: &[Route],
        fps: u32,
        seconds: f64,
    ) -> Result<(Vec<Shot>, Vec<f64>), String> {
        let prefs = Prefs { quality: self.quality, ..Prefs::default() };
        let opts = OfflineOptions {
            width: self.width,
            height: self.height,
            fps,
            seconds,
            params: *params,
            routes: routes.to_vec(),
            prefs,
            events: vec![],
        };
        let audio = OfflineAudio { rate: fx.rate, left: fx.left.clone(), right: fx.right.clone() };
        let mut shots = Vec::new();
        let mut whites = Vec::new();
        offline::render(&mut self.renderer, &audio, &opts, |rec, px| {
            let lab = lab_image(rec.width, rec.height, px);
            let white = px.chunks(4).filter(|p| p[0] >= 250 && p[1] >= 250 && p[2] >= 250).count() as f64 / (px.len() / 4) as f64;
            let c = rec.uniforms.cam_pos;
            shots.push(Shot {
                time: rec.time,
                w: rec.width as usize,
                h: rec.height as usize,
                lab,
                controls: rec.visual.controls,
                cam: [c[0], c[1], c[2]],
            });
            whites.push(white);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        Ok((shots, whites))
    }
}

/// Summary of a matched-time pair over `[t0, t1]`.
fn pair_summary(a: &[Shot], b: &[Shot], t0: f64, t1: f64) -> Value {
    let mut peak = Diff::default();
    let mut mean = Diff::default();
    let mut n = 0.0;
    for (x, y) in a.iter().zip(b) {
        if x.time < t0 || x.time > t1 {
            continue;
        }
        let d = diff(x, y, true);
        peak.de = peak.de.max(d.de);
        peak.chroma = peak.chroma.max(d.chroma);
        peak.light = peak.light.max(d.light);
        peak.moved4 = peak.moved4.max(d.moved4);
        peak.disp_p90 = peak.disp_p90.max(d.disp_p90);
        peak.ctrl = peak.ctrl.max(d.ctrl);
        peak.cam = peak.cam.max(d.cam);
        peak.de_mean = peak.de_mean.max(d.de_mean);
        mean.de += d.de;
        mean.chroma += d.chroma;
        mean.light += d.light;
        mean.moved4 += d.moved4;
        mean.ctrl += d.ctrl;
        mean.de_mean += d.de_mean;
        mean.visible += d.visible;
        n += 1.0;
    }
    let n = f64::max(n, 1.0);
    let colour = peak.de >= 0.20 || peak.chroma >= 0.20;
    let structure = peak.ctrl >= 0.03 && peak.moved4 > 0.0;
    json!({
        "window_s": [t0, t1],
        "peak": { "de_share": peak.de, "chroma_share": peak.chroma, "light_share": peak.light, "de_mean": peak.de_mean,
                  "moved4_share": peak.moved4, "disp_p90_width": peak.disp_p90, "control_change": peak.ctrl, "camera_change": peak.cam },
        "mean": { "de_share": mean.de / n, "chroma_share": mean.chroma / n, "light_share": mean.light / n,
                  "moved4_share": mean.moved4 / n, "control_change": mean.ctrl / n, "de_mean": mean.de_mean / n, "visible_share": mean.visible / n },
        "meets_colour_target": colour, "meets_structure_target": structure,
    })
}

/// Latency of paired event runs against one control run.
fn latency(
    rig: &mut Rig,
    control: &Fixture,
    variants: &[(Fixture, f64)],
    params: &ParamValues,
    routes: &[Route],
    fps: u32,
) -> Result<Value, String> {
    let end = variants.iter().map(|(_, t)| *t).fold(0.0, f64::max) + 0.7;
    let (base, _) = rig.run(control, params, routes, fps, end)?;
    let mut any = Vec::new();
    let mut meaningful = Vec::new();
    for (fx, t) in variants {
        let (q, _) = rig.run(fx, params, routes, fps, t + 0.7)?;
        let mut first_any = None;
        let mut first_meaningful = None;
        for (x, y) in base.iter().zip(&q) {
            let d = diff(x, y, false);
            if first_any.is_none() && d.any {
                first_any = Some(x.time - t);
            }
            if first_meaningful.is_none() && d.de02_all >= 0.005 {
                first_meaningful = Some(x.time - t);
            }
        }
        any.push(first_any);
        meaningful.push(first_meaningful);
    }
    let stats = |v: &[Option<f64>]| {
        let mut s: Vec<f64> = v.iter().flatten().copied().collect();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let pct = |p: f64| if s.is_empty() { Value::Null } else { json!(s[((p * (s.len() - 1) as f64).round()) as usize]) };
        json!({ "responded": s.len(), "events": v.len(), "p50_s": pct(0.5), "p95_s": pct(0.95), "values_s": v })
    };
    Ok(json!({ "fps": fps, "first_difference": stats(&any), "first_meaningful": stats(&meaningful),
               "meaningful_rule": "≥ 0.5 % of pixels with OKLab ΔE ≥ 0.02" }))
}

/// Everything measured for one setup.
pub fn measure_setup(
    rig_size: (u32, u32),
    gpu: &Arc<GpuContext>,
    label: &str,
    params: ParamValues,
    routes: Vec<Route>,
    with_latency: bool,
) -> Result<Value, String> {
    let mut rig = Rig {
        renderer: Renderer::new(gpu.clone()).map_err(|e| e.to_string())?,
        width: rig_size.0,
        height: rig_size.1,
        quality: Quality::Medium,
    };
    let rate = music::RATE;
    let fps = 30;
    let secs = 4.5;
    let seg = |n: &[&str], d: f64| Segment::notes(n, d);
    let mut out = serde_json::Map::new();
    out.insert("setup".into(), json!(label));

    // Silence against music (does audio change the picture at all?).
    let chords_hold = music::held("Cm-hold", seg(&["C4", "Eb4", "G4"], secs), -24.0, rate);
    let silence = music::silence(secs, rate);
    let (s_sil, _) = rig.run(&silence, &params, &routes, fps, secs)?;
    let (s_hold, w_hold) = rig.run(&chords_hold, &params, &routes, fps, secs)?;
    out.insert("silence_vs_chord".into(), pair_summary(&s_sil, &s_hold, 1.0, secs));
    let last = s_hold.len() - 1;
    out.insert("hue_coverage_last_frame".into(), hue_coverage(&s_hold[last], w_hold[last]));

    // Equal-RMS chord change Cm → Eb major at 1.5 s.
    let chord_b = music::switched(&chords_hold, 1.5, &seg(&["Eb4", "G4", "Bb4"], 1.0));
    let (s_b, _) = rig.run(&chord_b, &params, &routes, fps, secs)?;
    out.insert("equal_rms_chord_change".into(), pair_summary(&s_hold, &s_b, 1.5, secs));

    // Equal-RMS note change A3 → D4.
    let note_hold = music::held("A3-hold", seg(&["A3"], secs), -24.0, rate);
    let note_b = music::switched(&note_hold, 1.5, &seg(&["D4"], 1.0));
    let (s_na, _) = rig.run(&note_hold, &params, &routes, fps, secs)?;
    let (s_nb, _) = rig.run(&note_b, &params, &routes, fps, secs)?;
    out.insert("equal_rms_note_change".into(), pair_summary(&s_na, &s_nb, 1.5, secs));

    // Equal-energy inharmonic dyad → cluster.
    let bell = |n: &[&str], d: f64| Segment {
        hz: n.iter().map(|x| music::hz(x)).collect(),
        seconds: d,
        timbre: music::Timbre::Inharmonic(music::BELL),
    };
    let inh_hold = music::held("bell-dyad", bell(&["D4", "A4"], secs), -24.0, rate);
    let inh_b = music::switched(&inh_hold, 1.5, &bell(&["D4", "E4", "F4", "G#4"], 1.0));
    let (s_ia, _) = rig.run(&inh_hold, &params, &routes, fps, secs)?;
    let (s_ib, _) = rig.run(&inh_b, &params, &routes, fps, secs)?;
    out.insert("equal_energy_inharmonic_change".into(), pair_summary(&s_ia, &s_ib, 1.5, secs));

    // +12 dB dynamics step.
    let dyn_a = music::held("Dm-36", seg(&["D3", "A3", "F4"], secs), -36.0, rate);
    let mut dyn_b = dyn_a.clone();
    music::step_gain(&mut dyn_b, 1.5, 12.0);
    let (s_da, _) = rig.run(&dyn_a, &params, &routes, fps, secs)?;
    let (s_db, w_db) = rig.run(&dyn_b, &params, &routes, fps, secs)?;
    out.insert("dynamics_plus_12db".into(), pair_summary(&s_da, &s_db, 1.5, secs));
    out.insert("white_clipped_share_loud".into(), json!(w_db.iter().cloned().fold(0.0, f64::max)));

    // Audio Amount 0: the chord change must change nothing.
    let mut p0 = params;
    p0.set(ParamId::AudioAmount, 0.0);
    let (z_a, _) = rig.run(&chords_hold, &p0, &routes, fps, secs)?;
    let (z_b, _) = rig.run(&chord_b, &p0, &routes, fps, secs)?;
    let identical = z_a.iter().zip(&z_b).all(|(x, y)| x.lab == y.lab);
    out.insert(
        "audio_amount_zero".into(),
        json!({ "chord_change_frames_identical": identical, "summary": pair_summary(&z_a, &z_b, 1.5, secs) }),
    );

    if with_latency {
        let lfps = 60;
        let drone = music::held("drone", seg(&["D2", "A2", "D3"], 2.6), -30.0, rate);
        let onsets: Vec<(Fixture, f64)> = (0..8)
            .map(|k| {
                let t = 1.2 + 0.0371 * k as f64;
                let mut f = drone.clone();
                music::add_bursts(&mut f, &[t], -10.0);
                (f, t)
            })
            .collect();
        out.insert("latency_onset".into(), latency(&mut rig, &drone, &onsets, &params, &routes, lfps)?);
        let cm = music::held("Cm", seg(&["C4", "Eb4", "G4"], 2.6), -24.0, rate);
        let changes: Vec<(Fixture, f64)> = (0..8)
            .map(|k| {
                let t = 1.2 + 0.0371 * k as f64;
                (music::switched(&cm, t, &seg(&["Eb4", "G4", "Bb4"], 1.0)), t)
            })
            .collect();
        out.insert("latency_equal_rms_chord".into(), latency(&mut rig, &cm, &changes, &params, &routes, lfps)?);
    }
    Ok(Value::Object(out))
}

/// `cargo xtask co-measure`.
pub fn co_measure(args: &crate::Args) -> Result<(), String> {
    let out = std::path::PathBuf::from(args.get("out").unwrap_or("artifacts/co-measure.json".into()));
    let width: u32 = args.num("width", 192)?;
    let height: u32 = args.num("height", 108)?;
    let with_latency = !args.flag("no-latency");
    let names: Vec<String> = match args.get("presets") {
        Some(list) => list.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect(),
        None => sg_core::presets::FACTORY.iter().map(|p| p.name.to_owned()).collect(),
    };
    let gpu = Arc::new(GpuContext::headless().map_err(|e| e.to_string())?);
    let adapter = gpu.summary.clone();
    println!("adapter: {}", adapter.line());
    let started = std::time::Instant::now();
    let mut results = Vec::new();
    for name in &names {
        let p = sg_core::presets::find(name).ok_or_else(|| format!("no factory preset named `{name}`"))?;
        let t = std::time::Instant::now();
        let r = measure_setup((width, height), &gpu, p.name, p.values(), (p.routes)(), with_latency)?;
        println!(
            "{:<34} {:>6.1} s  chord ΔE share {:.3}  dyn ΔE share {:.3}",
            p.name,
            t.elapsed().as_secs_f64(),
            r["equal_rms_chord_change"]["peak"]["de_share"].as_f64().unwrap_or(0.0),
            r["dynamics_plus_12db"]["peak"]["de_share"].as_f64().unwrap_or(0.0)
        );
        results.push(r);
    }
    let doc = json!({
        "tool": "cargo xtask co-measure", "stargate_version": sg_core::VERSION,
        "commit": std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).output().ok()
            .and_then(|o| String::from_utf8(o.stdout).ok()).map(|s| s.trim().to_owned()),
        "adapter": { "name": adapter.name, "backend": adapter.backend, "type": adapter.device_type, "driver": adapter.driver },
        "size": [width, height], "quality": "medium", "fps": 30, "fixture_rate": music::RATE,
        "targets": "colour: ΔE ≥ 0.03 on ≥ 20 % of visible pixels (peak frame); structure: control change ≥ 0.03 of its range and ≥ 1 textured block displaced ≥ 4 % of the width",
        "elapsed_s": started.elapsed().as_secs_f64(),
        "setups": results,
    });
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    println!("wrote {}", out.display());
    Ok(())
}
