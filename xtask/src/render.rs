//! `cargo xtask render` and `cargo xtask visual-smoke`: the headless
//! renderer writing PNG sequences with a provenance manifest.

use crate::fixture;
use serde_json::json;
use sg_core::params::{ParamId, ParamValues};
use sg_core::presets::FACTORY;
use sg_core::scenes::SceneId;
use sg_core::state::{PluginState, Prefs, Quality};
use sg_render::offline::{self, FrameRecord, OfflineAudio, OfflineOptions};
use sg_render::{GpuContext, Renderer};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(rgba).map_err(|e| e.to_string())?;
    wr.finish().map_err(|e| e.to_string())
}

/// Image statistics used to check that frames are real and distinct.
#[derive(Clone, Debug, Default)]
pub struct ImageStats {
    pub mean_luma: f64,
    pub luma_std: f64,
    pub colorfulness: f64,
    pub edge_density: f64,
    pub distinct_colours: usize,
    /// 32×18 luminance thumbnail, normalized (structure without colour).
    pub thumb: Vec<f64>,
}

pub fn stats(w: u32, h: u32, rgba: &[u8]) -> ImageStats {
    let luma = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        0.2126 * rgba[i] as f64 + 0.7152 * rgba[i + 1] as f64 + 0.0722 * rgba[i + 2] as f64
    };
    let (mut sum, mut sum2, mut rg, mut yb, mut edges, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut colours = std::collections::HashSet::new();
    for y in (1..h).step_by(2) {
        for x in (1..w).step_by(2) {
            let l = luma(x, y);
            sum += l;
            sum2 += l * l;
            let i = ((y * w + x) * 4) as usize;
            let (r, g, b) = (rgba[i] as f64, rgba[i + 1] as f64, rgba[i + 2] as f64);
            rg += (r - g).abs();
            yb += (0.5 * (r + g) - b).abs();
            let dx = (l - luma(x - 1, y)).abs();
            let dy = (l - luma(x, y - 1)).abs();
            if dx + dy > 12.0 {
                edges += 1.0;
            }
            colours.insert((rgba[i] / 8, rgba[i + 1] / 8, rgba[i + 2] / 8));
            n += 1.0;
        }
    }
    let mean = sum / n.max(1.0);
    let std = (sum2 / n.max(1.0) - mean * mean).max(0.0).sqrt();
    let mut thumb = vec![0.0; 32 * 18];
    for ty in 0..18 {
        for tx in 0..32 {
            let (x0, x1) = (tx * w / 32, ((tx + 1) * w / 32).max(tx * w / 32 + 1));
            let (y0, y1) = (ty * h / 18, ((ty + 1) * h / 18).max(ty * h / 18 + 1));
            let mut s = 0.0f64;
            let mut c = 0.0f64;
            for y in (y0..y1.min(h)).step_by(2) {
                for x in (x0..x1.min(w)).step_by(2) {
                    s += luma(x, y);
                    c += 1.0;
                }
            }
            thumb[(ty * 32 + tx) as usize] = s / c.max(1.0);
        }
    }
    let tm = thumb.iter().sum::<f64>() / thumb.len() as f64;
    let ts = (thumb.iter().map(|v| (v - tm) * (v - tm)).sum::<f64>() / thumb.len() as f64).sqrt().max(1e-6);
    for v in thumb.iter_mut() {
        *v = (*v - tm) / ts;
    }
    ImageStats {
        mean_luma: mean,
        luma_std: std,
        colorfulness: (rg + yb) / n.max(1.0),
        edge_density: edges / n.max(1.0),
        distinct_colours: colours.len(),
        thumb,
    }
}

/// Structural distance between two frames (1 − correlation of their
/// normalized luminance thumbnails): 0 = same structure, ~1 = unrelated.
pub fn structure_distance(a: &ImageStats, b: &ImageStats) -> f64 {
    let c: f64 = a.thumb.iter().zip(&b.thumb).map(|(x, y)| x * y).sum::<f64>() / a.thumb.len() as f64;
    1.0 - c
}

pub fn quality_of(s: &str) -> Result<Quality, String> {
    Quality::from_key(&s.to_ascii_lowercase()).ok_or_else(|| format!("unknown quality `{s}` (low, medium, high)"))
}

/// `cargo xtask render`.
pub fn render_cmd(args: &crate::Args) -> Result<(), String> {
    let input = PathBuf::from(args.req("input")?);
    let out = PathBuf::from(args.req("out")?);
    let fps: u32 = args.num("fps", 30)?;
    let width: u32 = args.num("width", 1280)?;
    let height: u32 = args.num("height", 720)?;
    let seconds: f64 = args.num("seconds", 10.0)?;
    let quality = quality_of(&args.get("quality").unwrap_or("medium".into()))?;
    if seconds > offline::MAX_SECONDS {
        return Err(format!("--seconds {seconds} exceeds the {} s cap", offline::MAX_SECONDS));
    }
    let (params, routes, label) = if let Some(path) = args.get("state") {
        let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let s = PluginState::from_bytes(&bytes).map_err(|e| e.to_string())?;
        (s.params, s.routes, format!("state {path}"))
    } else {
        let name = args.get("preset").unwrap_or("Beyond the Infinite".into());
        let p = sg_core::presets::find(&name).ok_or_else(|| format!("no factory preset named `{name}`"))?;
        (p.values(), (p.routes)(), format!("preset {}", p.name))
    };
    let mut params = params;
    if let Some(scene) = args.get("scene") {
        let id: usize = scene.parse().map_err(|_| format!("--scene {scene}: expected 0..14"))?;
        let s = SceneId::from_index(id).ok_or_else(|| format!("--scene {scene}: expected 0..14"))?;
        params.select_scene(s);
        params.set(ParamId::Variant, args.num("variant", 0.0)?);
    }
    let (rate, left, right) = fixture::read_wav(&input)?;
    let source = std::fs::read(&input).map_err(|e| e.to_string())?;
    let frames_est = (seconds * fps as f64) as u64;
    let bytes_est = frames_est * width as u64 * height as u64 * 2;
    let cap: u64 = args.num("max-bytes", 8u64 << 30)?;
    if bytes_est > cap {
        return Err(format!("estimated output {} MiB exceeds --max-bytes {} MiB", bytes_est >> 20, cap >> 20));
    }
    if out.exists() && std::fs::read_dir(&out).map(|mut d| d.next().is_some()).unwrap_or(false) && !args.flag("overwrite") {
        return Err(format!("{} exists and is not empty (use --overwrite)", out.display()));
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let gpu = Arc::new(GpuContext::headless().map_err(|e| e.to_string())?);
    let adapter = gpu.summary.clone();
    println!("adapter: {}", adapter.line());
    let mut renderer = Renderer::new(gpu).map_err(|e| e.to_string())?;
    let prefs = Prefs { quality, ..Prefs::default() };
    let state_bytes = PluginState { params, routes: routes.clone(), prefs }.to_bytes();
    let opts = OfflineOptions { width, height, fps, seconds, params, routes, prefs, events: Vec::new() };
    let mut records = Vec::new();
    let started = std::time::Instant::now();
    let frames = offline::render(&mut renderer, &OfflineAudio { rate, left, right }, &opts, |rec: &FrameRecord, px: &[u8]| {
        let name = format!("frame_{:05}.png", rec.index);
        write_png(&out.join(&name), rec.width, rec.height, px)?;
        let st = stats(rec.width, rec.height, px);
        let f = rec.features.unwrap_or_default();
        records.push(json!({
            "index": rec.index, "file": name, "time": rec.time, "sample": rec.sample,
            "image_sha256": sha256_hex(px),
            "uniforms_sha256": sha256_hex(sg_geometry::bytemuck::bytes_of(&rec.uniforms)),
            "scene": rec.visual.scene.name(), "variant": rec.visual.variant,
            "mean_luma": st.mean_luma, "edge_density": st.edge_density,
            "features": { "valid": f.valid, "end_sample": f.sample_index, "rms_db": f.rms_db, "bands_db": f.band_db,
                          "centroid_hz": f.centroid_hz, "onsets": f.onsets, "pitch_hz": f.pitch_hz, "idle": f.idle }
        }));
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    let manifest = json!({
        "tool": "cargo xtask render", "stargate_version": sg_core::VERSION,
        "input": input.display().to_string(), "source_sha256": sha256_hex(&source), "sample_rate": rate,
        "setup": label, "state_sha256": sha256_hex(&state_bytes), "seed": params.seed(),
        "quality": quality.key(), "fps": fps, "width": width, "height": height, "seconds": seconds, "frame_count": frames,
        "adapter": { "name": adapter.name, "backend": adapter.backend, "type": adapter.device_type, "driver": adapter.driver, "driver_info": adapter.driver_info },
        "elapsed_s": started.elapsed().as_secs_f64(),
        "note": "Frame n shows t = n/fps and has seen only audio before floor(n*rate/fps). Same input/state/fps/backend/build give the same features and uniforms; images are compared with a tolerance, not across GPUs.",
        "frames": records,
    });
    std::fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    println!("wrote {frames} frames and manifest.json to {}", out.display());
    println!("optional video (ffmpeg is not required or launched by Stargate):");
    println!(
        "  ffmpeg -framerate {fps} -i {}/frame_%05d.png -i {} -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest out.mp4",
        out.display(),
        input.display()
    );
    Ok(())
}

/// One rendered setup of the visual smoke test.
struct Shot {
    label: String,
    scene: SceneId,
    stats_loud: ImageStats,
    stats_silent: ImageStats,
    png: String,
}

/// `cargo xtask visual-smoke --all-scenes`.
pub fn visual_smoke(args: &crate::Args) -> Result<(), String> {
    let out = PathBuf::from(args.get("out").unwrap_or("artifacts/visual-smoke".into()));
    let width: u32 = args.num("width", 640)?;
    let height: u32 = args.num("height", 360)?;
    let seconds: f64 = args.num("seconds", 3.0)?;
    let fps: u32 = args.num("fps", 30)?;
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let gpu = Arc::new(GpuContext::headless().map_err(|e| e.to_string())?);
    let adapter = gpu.summary.line();
    println!("adapter: {adapter}");
    let mut renderer = Renderer::new(gpu).map_err(|e| e.to_string())?;
    let rate = 48_000;
    let (dl, dr) = fixture::synth("drone", seconds, rate)?;
    let (bl, br) = fixture::synth("dual-band", seconds, rate)?;
    let loud = OfflineAudio {
        rate,
        left: dl.iter().zip(&bl).map(|(a, b)| a + b).collect(),
        right: dr.iter().zip(&br).map(|(a, b)| a + b).collect(),
    };
    let silent = OfflineAudio { rate, left: vec![0.0; loud.left.len()], right: vec![0.0; loud.left.len()] };
    let mut setups: Vec<(String, ParamValues, Vec<sg_core::modulation::Route>)> = Vec::new();
    for s in SceneId::ALL {
        for v in 0..s.variant_count() {
            let mut p = ParamValues::default();
            p.select_scene(s);
            p.set(ParamId::Variant, v as f64);
            setups.push((format!("{} — {}", s.name(), s.info().variants[v]), p, sg_core::presets::default_routes()));
        }
    }
    for p in FACTORY.iter() {
        setups.push((format!("preset: {}", p.name), p.values(), (p.routes)()));
    }
    let mut shots = Vec::new();
    let mut failures = Vec::new();
    for (i, (label, params, routes)) in setups.iter().enumerate() {
        let scene = params.scene();
        if sg_geometry::engines::create(scene, params.effective_variant(), 0).is_none() {
            failures.push(format!("{label}: engine missing from this build"));
            continue;
        }
        let opts = OfflineOptions {
            width,
            height,
            fps,
            seconds,
            params: *params,
            routes: routes.clone(),
            prefs: Prefs { comfort: true, ..Prefs::default() },
            events: Vec::new(),
        };
        let mut last = (Vec::new(), ImageStats::default());
        offline::render(&mut renderer, &loud, &opts, |rec, px| {
            if rec.index + 1 == opts.validate(&loud).unwrap_or(1) {
                last = (px.to_vec(), stats(rec.width, rec.height, px));
            }
            Ok(())
        })
        .map_err(|e| format!("{label}: {e}"))?;
        let mut quiet = ImageStats::default();
        offline::render(&mut renderer, &silent, &opts, |rec, px| {
            if rec.index + 1 == opts.validate(&silent).unwrap_or(1) {
                quiet = stats(rec.width, rec.height, px);
            }
            Ok(())
        })
        .map_err(|e| format!("{label}: {e}"))?;
        let file = format!("{:03}.png", i);
        write_png(&out.join(&file), width, height, &last.0)?;
        if last.1.mean_luma < 1.0 || last.1.distinct_colours < 16 {
            failures
                .push(format!("{label}: blank or near-uniform frame (luma {:.2}, colours {})", last.1.mean_luma, last.1.distinct_colours));
        }
        if quiet.mean_luma < 0.5 {
            failures.push(format!("{label}: silence leaves no coherent structure (luma {:.2})", quiet.mean_luma));
        }
        println!(
            "{file}  {label:<58} luma {:6.2} edges {:.3} colours {:5} | silent luma {:6.2}",
            last.1.mean_luma, last.1.edge_density, last.1.distinct_colours, quiet.mean_luma
        );
        shots.push(Shot { label: label.clone(), scene, stats_loud: last.1, stats_silent: quiet, png: file });
    }
    // Distinctness: every engine's first variant against every other engine.
    let mut pairs = Vec::new();
    for a in 0..shots.len() {
        for b in a + 1..shots.len() {
            if shots[a].scene != shots[b].scene && shots[a].label.contains(" — ") && shots[b].label.contains(" — ") {
                let d = structure_distance(&shots[a].stats_loud, &shots[b].stats_loud);
                pairs.push((d, a, b));
                if d < 0.05 {
                    failures.push(format!("{} and {} have the same structure (distance {d:.3})", shots[a].label, shots[b].label));
                }
            }
        }
    }
    let manifest = json!({
        "tool": "cargo xtask visual-smoke", "stargate_version": sg_core::VERSION, "adapter": adapter,
        "width": width, "height": height, "fps": fps, "seconds": seconds,
        "input": "synthetic drone + dual-band fixture (generated by xtask), and digital silence",
        "shots": shots.iter().map(|s| json!({ "file": s.png, "label": s.label, "scene": s.scene.name(),
            "loud": { "mean_luma": s.stats_loud.mean_luma, "luma_std": s.stats_loud.luma_std, "colorfulness": s.stats_loud.colorfulness, "edge_density": s.stats_loud.edge_density, "distinct_colours": s.stats_loud.distinct_colours },
            "silent": { "mean_luma": s.stats_silent.mean_luma, "edge_density": s.stats_silent.edge_density } })).collect::<Vec<_>>(),
        "min_structure_distance_between_engines": pairs.iter().map(|p| p.0).fold(f64::INFINITY, f64::min),
        "failures": failures,
    });
    std::fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if failures.is_empty() {
        println!("visual smoke: {} setups OK; manifest in {}", shots.len(), out.display());
        Ok(())
    } else {
        Err(format!("visual smoke failed:\n  {}", failures.join("\n  ")))
    }
}

/// `cargo xtask gpu-smoke`: adapter, device, every kernel compiled, one
/// frame per engine. With `SG_REQUIRE_GPU` set a missing adapter fails.
pub fn gpu_smoke(args: &crate::Args) -> Result<(), String> {
    // `--scene N` smokes one engine (CI runs each in its own process, so a
    // kernel that takes the adapter down cannot hide the others).
    let only: Option<usize> = match args.get("scene") {
        Some(v) => Some(v.parse().map_err(|_| format!("--scene {v}: not an engine index"))?),
        None => None,
    };
    if let Some(i) = only {
        if i >= SceneId::ALL.len() {
            return Err(format!("--scene {i}: there are {} engines", SceneId::ALL.len()));
        }
    }
    let req = sg_render::AdapterRequest::from_env();
    for a in sg_render::gpu::list_adapters(&req) {
        println!("visible adapter: {}", a.line());
    }
    let gpu = match GpuContext::headless() {
        Ok(g) => Arc::new(g),
        Err(e) => {
            if std::env::var_os("SG_REQUIRE_GPU").is_some() {
                return Err(format!("SG_REQUIRE_GPU is set but no adapter works: {e}"));
            }
            println!("NOT RUN: no GPU adapter ({e}); set SG_REQUIRE_GPU=1 to make this a failure");
            return Ok(());
        }
    };
    println!("using: {} (HDR format {:?})", gpu.summary.line(), gpu.caps.hdr_format);
    let mut r = Renderer::new(gpu).map_err(|e| e.to_string())?;
    let mut missing = Vec::new();
    for s in SceneId::ALL.into_iter().filter(|s| only.is_none_or(|i| s.index() == i)) {
        // The first frame includes the driver's first-run shader compile
        // (WARP compiles on the GPU timeline, where the D3D12 watchdog
        // watches); the second is warm.
        let tp = std::time::Instant::now();
        let prepared = r.prepare(s);
        let pipeline = tp.elapsed();
        let t0 = std::time::Instant::now();
        match prepared {
            Ok(()) => {
                let mut p = ParamValues::default();
                p.select_scene(s);
                let mut sim = sg_core::sim::Simulation::with_params(&p);
                let vs = sim.step(&sg_core::sim::StepInput {
                    params: &p,
                    routes: &[],
                    prefs: &Prefs::default(),
                    features: None,
                    dt: 0.0,
                    view: [0.0, 0.0],
                });
                let info = r
                    .render(&vs, &sg_geometry::engines::QualityLimits::for_tier(Quality::Low), 320, 180)
                    .map_err(|e| format!("{}: {e}", s.name()))?;
                let (w, h, px) = r.read_output().map_err(|e| e.to_string())?;
                let first = t0.elapsed();
                let t1 = std::time::Instant::now();
                r.render(&vs, &sg_geometry::engines::QualityLimits::for_tier(Quality::Low), 320, 180)
                    .map_err(|e| format!("{}: {e}", s.name()))?;
                r.read_output().map_err(|e| e.to_string())?;
                let warm = t1.elapsed();
                let st = stats(w, h, &px);
                println!(
                    "{:<28} compiled, rendered {}x{} (drawn {}), luma {:.2}; pipelines {:.0} ms, first frame {:.0} ms, warm {:.0} ms",
                    s.name(),
                    info.output.0,
                    info.output.1,
                    info.drawn,
                    st.mean_luma,
                    pipeline.as_secs_f64() * 1000.0,
                    first.as_secs_f64() * 1000.0,
                    warm.as_secs_f64() * 1000.0
                );
            }
            Err(e) => {
                println!("{:<28} NOT AVAILABLE: {e}", s.name());
                missing.push(s.name());
            }
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("{} engine(s) without a working kernel: {}", missing.len(), missing.join(", ")))
    }
}

/// `cargo xtask still --scene N [--variant V] [--audio KIND] [--seconds S] --out FILE`:
/// the last frame of a short headless render (development aid).
pub fn still(args: &crate::Args) -> Result<(), String> {
    let scene: f64 = args.num("scene", 0.0)?;
    let variant: f64 = args.num("variant", 0.0)?;
    let seconds: f64 = args.num("seconds", 3.0)?;
    let width: u32 = args.num("width", 960)?;
    let height: u32 = args.num("height", 540)?;
    let out = PathBuf::from(args.req("out")?);
    let kind = args.get("audio").unwrap_or("drone".into());
    let quality = quality_of(&args.get("quality").unwrap_or("high".into()))?;
    let (left, right) = fixture::synth(&kind, seconds, 48_000)?;
    let (mut params, routes) = match args.get("preset") {
        Some(name) => {
            let p = sg_core::presets::find(&name).ok_or_else(|| format!("no preset `{name}`"))?;
            (p.values(), (p.routes)())
        }
        None => (ParamValues::default(), sg_core::presets::default_routes()),
    };
    if args.get("preset").is_none() {
        params.select_scene(SceneId::from_index(scene as usize).ok_or_else(|| format!("--scene {scene}: expected 0..14"))?);
        params.set(ParamId::Variant, variant);
    }
    for (k, v) in [
        ("travel", ParamId::Travel),
        ("scale", ParamId::Scale),
        ("curvature", ParamId::CurvatureRadius),
        ("detail", ParamId::Detail),
        ("zoom", ParamId::Zoom),
        ("density", ParamId::Density),
        ("symmetry", ParamId::Symmetry),
        ("deformation", ParamId::Deformation),
        ("dimrot", ParamId::DimensionRotation),
        ("seed", ParamId::Seed),
    ] {
        if let Some(x) = args.get(k) {
            params.set(v, x.parse().map_err(|_| format!("--{k}"))?);
        }
    }
    let gpu = Arc::new(GpuContext::headless().map_err(|e| e.to_string())?);
    let mut r = Renderer::new(gpu).map_err(|e| e.to_string())?;
    let opts = OfflineOptions {
        width,
        height,
        fps: 30,
        seconds,
        params,
        routes,
        prefs: Prefs { quality, ..Prefs::default() },
        events: Vec::new(),
    };
    let total = opts.validate(&OfflineAudio { rate: 48_000, left: left.clone(), right: right.clone() }).map_err(|e| e.to_string())?;
    let mut last = Vec::new();
    let t = std::time::Instant::now();
    offline::render(&mut r, &OfflineAudio { rate: 48_000, left, right }, &opts, |rec, px| {
        if rec.index + 1 == total {
            last = px.to_vec();
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    write_png(&out, width, height, &last)?;
    let st = stats(width, height, &last);
    println!(
        "{}: luma {:.1} edges {:.3} colours {} ({:.1} ms/frame)",
        out.display(),
        st.mean_luma,
        st.edge_density,
        st.distinct_colours,
        t.elapsed().as_secs_f64() * 1000.0 / total as f64
    );
    Ok(())
}
