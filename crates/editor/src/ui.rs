//! The editor's controls (egui). Layout (TDD §8): a toolbar (scene, preset,
//! reset view, pause, presentation, controls toggle), the viewport, a side
//! panel with the simple controls first and the advanced ones behind
//! disclosures, and an optional strip of real analysis telemetry.
//!
//! Every control here changes state that the simulation or renderer reads.
//! A scene-specific control the current scene does not use is shown
//! disabled with the reason; nothing is an inert widget.

use crate::port::EditorContext;
use sg_core::analysis::{FeatureFrame, BAND_NAMES};
use sg_core::modulation::{Curve, Dest, Polarity, Route, Source, MAX_ROUTES};
use sg_core::params::{palette_name, Kind, Mapping, ParamId, ParamValues, PALETTE_COUNT, RESPONSE_PROFILE_NAMES};
use sg_core::presets::FACTORY;
use sg_core::scenes::{Fidelity, SceneControl, SceneId};
use sg_core::sim::{Simulation, VisualState};
use sg_core::state::Quality;
use std::sync::atomic::Ordering;

/// Editor-local UI state (not saved, except where it writes preferences).
#[derive(Debug, Clone)]
pub struct UiState {
    /// Viewport rectangle in points, from the last layout.
    pub viewport_rect: egui::Rect,
    /// User view offset (yaw, pitch) from dragging the viewport.
    pub view: [f64; 2],
    /// The user asked for the presentation (fullscreen) view.
    pub presentation_requested: bool,
    /// Name of the preset last chosen (display only).
    pub preset: Option<String>,
    /// The user's preset library (refreshed on demand, not every frame).
    pub library: Library,
}

/// Editor-side view of the user preset folder (`sg_core::library`).
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub loaded: bool,
    pub entries: Vec<sg_core::library::Entry>,
    pub invalid: usize,
    pub save_name: String,
    pub replace: bool,
    pub message: Option<String>,
}

impl Library {
    pub fn refresh(&mut self) {
        match sg_core::library::user_dir() {
            Some(dir) => {
                let (ok, bad) = sg_core::library::list(&dir);
                self.entries = ok;
                self.invalid = bad.len();
            }
            None => {
                self.entries.clear();
                self.invalid = 0;
                self.message = Some("No user folder for presets on this system".into());
            }
        }
        self.loaded = true;
    }
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            viewport_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 400.0)),
            view: [0.0, 0.0],
            presentation_requested: false,
            preset: None,
            library: Library::default(),
        }
    }
}

/// Requests from the UI that the session carries out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    ResetView,
    RetryGpu,
}

/// What the UI reads.
pub struct UiEnv<'a> {
    pub ctx: &'a EditorContext,
    pub features: Option<&'a FeatureFrame>,
    pub sim: &'a Simulation,
    pub vs: &'a VisualState,
    pub viewport: Option<egui::TextureId>,
    pub renderer_error: Option<String>,
}

/// Dark theme.
pub fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = egui::Color32::from_rgb(12, 12, 20);
    v.window_fill = egui::Color32::from_rgb(14, 14, 24);
    v.extreme_bg_color = egui::Color32::from_rgb(6, 6, 12);
    v.selection.bg_fill = egui::Color32::from_rgb(52, 70, 150);
    v
}

fn fidelity_label(f: Fidelity) -> &'static str {
    match f {
        Fidelity::Exact => "exact geometry, bounded sampling",
        Fidelity::Projection => "exact object, declared projection",
        Fidelity::Immersion => "immersion (self-intersecting by necessity)",
        Fidelity::NonPhysical => "deliberately non-physical identification",
        Fidelity::Artistic => "artistic approximation",
    }
}

/// A parameter slider that reports begin/set/end gestures to the host.
fn param_slider(ui: &mut egui::Ui, env: &UiEnv, id: ParamId, label: &str, enabled: bool, tip: &str) {
    let d = id.desc();
    let port = &env.ctx.port;
    let mut v = env.ctx.inst.params.get(id);
    let slider = egui::Slider::new(&mut v, d.min..=d.max)
        .logarithmic(d.mapping == Mapping::Log)
        .text(label)
        .custom_formatter(|x, _| d.format_plain(x))
        .custom_parser(|t| d.parse_plain(t));
    let slider = if d.kind == Kind::Int { slider.integer() } else { slider };
    let resp = ui.add_enabled(enabled, slider).on_hover_text(tip).on_disabled_hover_text(tip);
    if resp.drag_started() {
        port.begin(id);
    }
    if resp.changed() {
        if resp.dragged() || resp.drag_started() {
            port.set(id, v);
        } else {
            port.begin(id);
            port.set(id, v);
            port.end(id);
        }
    }
    if resp.drag_stopped() {
        port.end(id);
    }
    if resp.double_clicked() {
        port.begin(id);
        port.set(id, d.default);
        port.end(id);
    }
}

fn set_discrete(env: &UiEnv, id: ParamId, v: f64) {
    env.ctx.port.begin(id);
    env.ctx.port.set(id, v);
    env.ctx.port.end(id);
}

/// One semantic edit made of several parameters (a selection that sets a
/// classic value and clears its extension): a host gesture for each value
/// that actually changes, in order.
pub fn apply_edits(ctx: &crate::port::EditorContext, edits: &[(ParamId, f64)]) {
    for (id, v) in edits {
        if ctx.inst.params.get(*id) != *v {
            ctx.port.begin(*id);
            ctx.port.set(*id, *v);
            ctx.port.end(*id);
        }
    }
}

/// The unified scene selection (ADR 0005): classic engines through `scene`
/// with the extension cleared, newer ones through `scene_extension`; the
/// variant restarts at 0.
pub fn select_scene(ctx: &crate::port::EditorContext, scene: SceneId) {
    let mut v = ctx.inst.params.snapshot();
    let [a, b] = v.select_scene(scene);
    apply_edits(ctx, &[a, b, (ParamId::Variant, 0.0)]);
}

/// The unified palette selection (classic 0…7, transfer maps 8…14).
pub fn select_palette(ctx: &crate::port::EditorContext, effective: usize) {
    let mut v = ctx.inst.params.snapshot();
    let edits = v.select_palette(effective);
    apply_edits(ctx, &edits);
}

/// linear → display sRGB byte.
fn srgb8(x: f32) -> u8 {
    let c = x.clamp(0.0, 1.0);
    let e = if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (e * 255.0 + 0.5) as u8
}

/// A gradient strip of the real palette table (what the shader samples).
fn gradient_strip(ui: &mut egui::Ui, effective: usize, size: egui::Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    if let Some((table, _)) = sg_geometry::palette::lut(effective as u32) {
        let n = 48;
        let w = rect.width() / n as f32;
        for k in 0..n {
            let c = table[(k * 255) / (n - 1)];
            let r = egui::Rect::from_min_size(egui::pos2(rect.left() + k as f32 * w, rect.top()), egui::vec2(w + 0.5, rect.height()));
            ui.painter().rect_filled(r, 0.0, egui::Color32::from_rgb(srgb8(c[0]), srgb8(c[1]), srgb8(c[2])));
        }
    }
    resp
}

fn enum_combo(ui: &mut egui::Ui, env: &UiEnv, id: ParamId, label: &str, names: &[&str], tip: &str) {
    let cur = env.ctx.inst.params.get(id).round().clamp(0.0, (names.len() - 1) as f64) as usize;
    ui.horizontal(|ui| {
        ui.label(label).on_hover_text(tip);
        egui::ComboBox::from_id_salt(id.desc().key).width(150.0).selected_text(names[cur]).show_ui(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                if ui.selectable_label(i == cur, *n).clicked() && i != cur {
                    set_discrete(env, id, i as f64);
                }
            }
        });
    });
}

fn toggle_param(ui: &mut egui::Ui, env: &UiEnv, id: ParamId, label: &str, tip: &str) {
    let mut on = env.ctx.inst.params.get(id) >= 0.5;
    if ui.checkbox(&mut on, label).on_hover_text(tip).changed() {
        set_discrete(env, id, if on { 1.0 } else { 0.0 });
    }
}

/// Applies a preset (factory or user): a coherent update of every
/// parameter that differs, each with its own host gesture (bypass and the
/// visual pause belong to the host and the user, not to presets), then the
/// routes, then one state-changed notification.
pub fn apply_preset_values(
    ctx: &crate::port::EditorContext,
    values: &sg_core::params::ParamValues,
    routes: Vec<sg_core::modulation::Route>,
) {
    for id in ParamId::ALL {
        if id == ParamId::Bypass || id == ParamId::PauseVisual {
            continue;
        }
        let v = values.get(id);
        if ctx.inst.params.get(id) != v {
            ctx.port.begin(id);
            ctx.port.set(id, v);
            ctx.port.end(id);
        }
    }
    ctx.inst.update_extra(|e| e.routes = routes);
    ctx.port.state_changed();
}

fn apply_preset(env: &UiEnv, index: usize) {
    let p = &FACTORY[index];
    apply_preset_values(env.ctx, &p.values(), (p.routes)());
}

/// The current parameters and routes as a preset named `name`.
pub fn current_as_preset(ctx: &crate::port::EditorContext, name: &str) -> sg_core::state::Preset {
    sg_core::state::Preset { name: name.trim().to_owned(), params: ctx.inst.params.snapshot(), routes: ctx.inst.extra().routes }
}

fn library_ui(ui: &mut egui::Ui, state: &mut UiState, env: &UiEnv) {
    if !state.library.loaded {
        state.library.refresh();
    }
    let dir = sg_core::library::user_dir();
    match &dir {
        Some(d) => ui.label(egui::RichText::new(format!("Folder: {}", d.display())).small().weak()),
        None => ui.label(egui::RichText::new("No user folder on this system").small().weak()),
    };
    ui.label(
        egui::RichText::new("Presets are .stargatepreset files: copy them into this folder to import, out of it to share.").small().weak(),
    );
    let mut chosen = None;
    for e in &state.library.entries {
        if ui
            .selectable_label(state.preset.as_deref() == Some(e.name.as_str()), &e.name)
            .on_hover_text(e.path.display().to_string())
            .clicked()
        {
            chosen = Some(e.clone());
        }
    }
    if state.library.entries.is_empty() {
        ui.label(egui::RichText::new("No saved presets yet").small().weak());
    }
    if state.library.invalid > 0 {
        ui.label(
            egui::RichText::new(format!("{} file(s) in the folder are not valid presets and were skipped", state.library.invalid)).small(),
        );
    }
    if let Some(e) = chosen {
        match sg_core::library::load(&e.path) {
            Ok(p) => {
                apply_preset_values(env.ctx, &p.params, p.routes);
                state.preset = Some(p.name);
                state.library.message = None;
            }
            Err(err) => state.library.message = Some(format!("Not loaded: {err}")),
        }
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut state.library.save_name).hint_text("Preset name").desired_width(150.0));
        let can = dir.is_some() && sg_core::state::validate_name(&state.library.save_name).is_ok();
        if ui.add_enabled(can, egui::Button::new("Save")).on_hover_text("Save the current scene, controls and routes").clicked() {
            if let Some(d) = &dir {
                let p = current_as_preset(env.ctx, &state.library.save_name);
                match sg_core::library::save(d, &p, state.library.replace) {
                    Ok(path) => {
                        state.library.message = Some(format!("Saved {}", path.display()));
                        state.preset = Some(p.name);
                        state.library.refresh();
                    }
                    Err(err) => state.library.message = Some(format!("Not saved: {err}")),
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut state.library.replace, "Replace an existing file");
        if ui.small_button("Refresh").clicked() {
            state.library.refresh();
        }
    });
    if let Some(m) = &state.library.message {
        ui.label(egui::RichText::new(m).small());
    }
}

fn toolbar(ui: &mut egui::Ui, state: &mut UiState, env: &UiEnv, actions: &mut Vec<UiAction>) {
    let params = env.ctx.inst.params.snapshot();
    ui.horizontal(|ui| {
        let scene = params.scene();
        egui::ComboBox::from_id_salt("scene").width(190.0).selected_text(scene.name()).show_ui(ui, |ui| {
            ui.label(egui::RichText::new("Classic").small().weak());
            for s in SceneId::ALL {
                if s.is_extension() && !SceneId::ALL[s.index() - 1].is_extension() {
                    ui.separator();
                    ui.label(egui::RichText::new("New in 0.2").small().weak());
                }
                if ui.selectable_label(s == scene, s.name()).on_hover_text(s.info().truth).clicked() && s != scene {
                    select_scene(env.ctx, s);
                }
            }
        });
        let preset_text = state.preset.clone().unwrap_or_else(|| "Preset…".into());
        egui::ComboBox::from_id_salt("preset").width(220.0).selected_text(preset_text).show_ui(ui, |ui| {
            for (i, p) in FACTORY.iter().enumerate() {
                if ui.selectable_label(state.preset.as_deref() == Some(p.name), p.name).on_hover_text(p.character).clicked() {
                    apply_preset(env, i);
                    state.preset = Some(p.name.to_owned());
                }
            }
        });
        if ui.button("Reset View").on_hover_text("Restart the camera, time and visual history (audio is untouched)").clicked() {
            actions.push(UiAction::ResetView);
        }
        let paused = params.flag(ParamId::PauseVisual);
        if ui
            .selectable_label(paused, if paused { "Resume" } else { "Pause" })
            .on_hover_text("Freeze the visuals (Space). Audio never pauses.")
            .clicked()
        {
            set_discrete(env, ParamId::PauseVisual, if paused { 0.0 } else { 1.0 });
        }
        if ui.selectable_label(state.presentation_requested, "Present").on_hover_text("Large presentation view; Escape returns").clicked() {
            state.presentation_requested = !state.presentation_requested;
        }
        let extra = env.ctx.inst.extra();
        let mut visible = extra.prefs.controls_visible;
        if ui.selectable_label(visible, "Controls").on_hover_text("Show or hide the control panel").clicked() {
            visible = !visible;
            env.ctx.inst.update_extra(|e| e.prefs.controls_visible = visible);
            env.ctx.port.state_changed();
        }
    });
}

fn scene_controls(ui: &mut egui::Ui, env: &UiEnv) {
    let params = env.ctx.inst.params.snapshot();
    let scene = params.scene();
    let variant = params.effective_variant();
    let stored = params.get(ParamId::Variant).round() as usize;
    ui.horizontal(|ui| {
        ui.label("Variant");
        egui::ComboBox::from_id_salt("variant").width(200.0).selected_text(scene.info().variants[variant]).show_ui(ui, |ui| {
            for (i, name) in scene.info().variants.iter().enumerate() {
                if ui.selectable_label(i == variant, *name).clicked() {
                    set_discrete(env, ParamId::Variant, i as f64);
                }
            }
        });
    });
    if stored != variant {
        ui.colored_label(
            egui::Color32::from_rgb(220, 180, 90),
            format!("Variant {stored} is beyond {}; showing {}", scene.name(), variant),
        );
    }
    let controls = [
        (SceneControl::Scale, ParamId::Scale, "Scale"),
        (SceneControl::Detail, ParamId::Detail, "Complexity"),
        (SceneControl::CurvatureRadius, ParamId::CurvatureRadius, "Curvature R"),
        (SceneControl::Symmetry, ParamId::Symmetry, "Symmetry"),
        (SceneControl::Deformation, ParamId::Deformation, "Deformation"),
        (SceneControl::DimensionRotation, ParamId::DimensionRotation, "4D Rotation"),
        (SceneControl::Density, ParamId::Density, "Density"),
    ];
    for (c, id, label) in controls {
        if c == SceneControl::Detail {
            continue; // in the simple section
        }
        let applies = scene.control_applies(variant, c);
        let tip = match scene.control_meaning(c) {
            Some(m) if applies => m.to_string(),
            Some(m) => format!("{m} — not used by this variant"),
            None => format!("Not used by {}", scene.name()),
        };
        param_slider(ui, env, id, label, applies, &tip);
    }
}

fn routes_ui(ui: &mut egui::Ui, env: &UiEnv) {
    let extra = env.ctx.inst.extra();
    let mut routes = extra.routes.clone();
    let scene = env.vs.scene;
    let variant = env.vs.variant;
    let mut changed = false;
    let mut remove = None;
    for (i, r) in routes.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("src").width(110.0).selected_text(r.source.label()).show_ui(ui, |ui| {
                    for s in Source::ALL {
                        changed |= ui.selectable_value(&mut r.source, s, s.label()).changed();
                    }
                });
                ui.label("→");
                let applies = r.dest.applies(scene, variant);
                let dest_text = if applies { r.dest.label().to_string() } else { format!("{} (n/a)", r.dest.label()) };
                egui::ComboBox::from_id_salt("dst").width(130.0).selected_text(dest_text).show_ui(ui, |ui| {
                    for d in Dest::ALL {
                        changed |= ui.selectable_value(&mut r.dest, d, d.label()).changed();
                    }
                });
                if ui.small_button("✕").on_hover_text("Remove route").clicked() {
                    remove = Some(i);
                }
            });
            ui.horizontal(|ui| {
                changed |= ui.add(egui::Slider::new(&mut r.amount, -1.0..=1.0).text("amt").fixed_decimals(2)).changed();
                changed |=
                    ui.add(egui::Slider::new(&mut r.response_s, 0.05..=20.0).logarithmic(true).text("s").fixed_decimals(2)).changed();
            });
            ui.horizontal(|ui| {
                let bip = r.polarity == Polarity::Bipolar;
                if ui.selectable_label(bip, if bip { "bipolar" } else { "unipolar" }).clicked() {
                    r.polarity = if bip { Polarity::Unipolar } else { Polarity::Bipolar };
                    changed = true;
                }
                for (c, name) in [(Curve::Linear, "lin"), (Curve::Smooth, "smooth"), (Curve::SoftLog, "log")] {
                    changed |= ui.selectable_value(&mut r.curve, c, name).changed();
                }
                let live = env.sim.matrix().route_value(i);
                ui.add(egui::ProgressBar::new(live.abs().min(1.0) as f32).desired_width(60.0).text(format!("{live:+.2}")))
                    .on_hover_text("Live smoothed contribution (real analysis)");
            });
            ui.separator();
        });
    }
    if let Some(i) = remove {
        routes.remove(i);
        changed = true;
    }
    if routes.len() < MAX_ROUTES && ui.button("+ Add route").clicked() {
        routes.push(Route::new(Source::Rms, Dest::Exposure, 0.2, 1.0));
        changed = true;
    }
    if changed && sg_core::modulation::validate_routes(&routes).is_ok() {
        env.ctx.inst.update_extra(|e| e.routes = routes);
        env.ctx.port.state_changed();
    }
}

fn prefs_ui(ui: &mut egui::Ui, env: &UiEnv) {
    let extra = env.ctx.inst.extra();
    let mut prefs = extra.prefs;
    ui.horizontal(|ui| {
        ui.label("Quality");
        for q in Quality::ALL {
            ui.selectable_value(&mut prefs.quality, q, q.label());
        }
    });
    ui.horizontal(|ui| {
        ui.label("Frame cap");
        ui.selectable_value(&mut prefs.fps, 30, "30");
        ui.selectable_value(&mut prefs.fps, 60, "60");
    });
    ui.checkbox(&mut prefs.comfort, "Comfort mode").on_hover_text("Slower transitions, reduced flashes, bloom and ripple");
    ui.checkbox(&mut prefs.debug_strip, "Analysis strip").on_hover_text("Show the real analysis values under the viewport");
    if prefs != extra.prefs {
        env.ctx.inst.update_extra(|e| e.prefs = prefs);
        env.ctx.port.state_changed();
    }
}

fn side_panel(ui: &mut egui::Ui, state: &mut UiState, env: &UiEnv) {
    let params = env.ctx.inst.params.snapshot();
    let scene = params.scene();
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading(scene.name());
        ui.label(egui::RichText::new(format!("{} · {}", scene.info().class, fidelity_label(scene.info().fidelity))).small().weak());
        ui.label(egui::RichText::new(scene.info().truth).small());
        ui.separator();
        enum_combo(ui, env, ParamId::ResponseProfile, "Response", &RESPONSE_PROFILE_NAMES, ParamId::ResponseProfile.desc().tooltip);
        let legacy = params.response_profile() == sg_core::params::ResponseProfile::Legacy;
        let react_tip = if legacy {
            ParamId::Responsiveness.desc().tooltip.to_string()
        } else {
            "Time scale of the response style: 2.5 s = as designed, shorter is faster (×0.25 … ×4)".to_string()
        };
        param_slider(ui, env, ParamId::Responsiveness, "Reactivity", true, &react_tip);
        param_slider(ui, env, ParamId::AudioAmount, "Audio amount", true, ParamId::AudioAmount.desc().tooltip);
        param_slider(ui, env, ParamId::Sensitivity, "Sensitivity", true, ParamId::Sensitivity.desc().tooltip);
        param_slider(ui, env, ParamId::Motion, "Motion", true, ParamId::Motion.desc().tooltip);
        param_slider(ui, env, ParamId::Travel, "Travel", true, ParamId::Travel.desc().tooltip);
        let detail_tip = scene.control_meaning(SceneControl::Detail).unwrap_or("Scene detail");
        param_slider(ui, env, ParamId::Detail, "Complexity", true, detail_tip);
        ui.separator();
        palette_ui(ui, env, &params);
        param_slider(ui, env, ParamId::Exposure, "Exposure", true, ParamId::Exposure.desc().tooltip);
        ui.separator();
        egui::CollapsingHeader::new("Scene").default_open(false).show(ui, |ui| scene_controls(ui, env));
        egui::CollapsingHeader::new("Look and audio").default_open(false).show(ui, |ui| {
            param_slider(ui, env, ParamId::Hue, "Hue", true, ParamId::Hue.desc().tooltip);
            param_slider(ui, env, ParamId::Zoom, "Zoom", true, ParamId::Zoom.desc().tooltip);
            param_slider(ui, env, ParamId::Bloom, "Bloom", true, ParamId::Bloom.desc().tooltip);
            param_slider(ui, env, ParamId::Feedback, "Feedback", true, ParamId::Feedback.desc().tooltip);
            param_slider(ui, env, ParamId::StereoInfluence, "Stereo", true, ParamId::StereoInfluence.desc().tooltip);
            param_slider(ui, env, ParamId::Seed, "Seed", true, ParamId::Seed.desc().tooltip);
            toggle_param(ui, env, ParamId::PauseVisual, "Pause visuals", ParamId::PauseVisual.desc().tooltip);
        });
        egui::CollapsingHeader::new("Modulation").default_open(false).show(ui, |ui| routes_ui(ui, env));
        egui::CollapsingHeader::new("Rendering").default_open(false).show(ui, |ui| prefs_ui(ui, env));
        egui::CollapsingHeader::new("Preset library").default_open(false).show(ui, |ui| library_ui(ui, state, env));
    });
}

/// Palette (one selector for the classic palettes and the transfer maps,
/// each shown as its real gradient) and the colour controls.
fn palette_ui(ui: &mut egui::Ui, env: &UiEnv, params: &ParamValues) {
    let pal = params.palette();
    ui.horizontal(|ui| {
        ui.label("Palette");
        egui::ComboBox::from_id_salt("palette").width(180.0).selected_text(palette_name(pal)).show_ui(ui, |ui| {
            ui.label(egui::RichText::new("Classic").small().weak());
            for i in 0..PALETTE_COUNT {
                if i == sg_geometry::palette::FIRST_MAP as usize {
                    ui.separator();
                    ui.label(egui::RichText::new("Full-spectrum maps").small().weak());
                }
                ui.horizontal(|ui| {
                    gradient_strip(ui, i, egui::vec2(56.0, 12.0));
                    if ui.selectable_label(i == pal, palette_name(i)).clicked() && i != pal {
                        select_palette(env.ctx, i);
                    }
                });
            }
        });
    });
    let w = ui.available_width().min(260.0);
    gradient_strip(ui, pal, egui::vec2(w, 10.0)).on_hover_text("The selected palette as the scene samples it");
    let scene = env.vs.scene;
    let geo = scene.color_geometry_meaning();
    let mapping_tip = format!(
        "{} — in {}: Geometry = {geo}; Depth = distance from the eye; Flow = the native colours travelling with motion and sound; Spectrum = pitch classes and peaks colour separate regions",
        ParamId::ColorMapping.desc().tooltip,
        scene.name()
    );
    enum_combo(ui, env, ParamId::ColorMapping, "Mapping", &sg_core::params::COLOR_MAPPING_NAMES, &mapping_tip);
    param_slider(ui, env, ParamId::ColorCycle, "Color motion", true, ParamId::ColorCycle.desc().tooltip);
    param_slider(ui, env, ParamId::Saturation, "Saturation", true, ParamId::Saturation.desc().tooltip);
    param_slider(ui, env, ParamId::SpectralColor, "Spectral color", true, ParamId::SpectralColor.desc().tooltip);
    toggle_param(ui, env, ParamId::ReversePalette, "Reverse palette", ParamId::ReversePalette.desc().tooltip);
    // The direct pitch-class binding, live (real analysis × master).
    let d = &env.vs.direct;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 14.0), egui::Sense::hover());
    let bw = rect.width() / 12.0;
    let table = sg_geometry::palette::lut(pal as u32).map(|(t, _)| t);
    for k in 0..12 {
        let h = (d.chroma[k] * 3.0).clamp(0.0, 1.0) as f32 * rect.height();
        let c = table.map(|t| t[(k * 255) / 11]).unwrap_or([0.6, 0.6, 0.6, 1.0]);
        let r = egui::Rect::from_min_max(
            egui::pos2(rect.left() + k as f32 * bw + 1.0, rect.bottom() - h.max(1.0)),
            egui::pos2(rect.left() + (k + 1) as f32 * bw - 1.0, rect.bottom()),
        );
        ui.painter().rect_filled(r, 0.0, egui::Color32::from_rgb(srgb8(c[0]), srgb8(c[1]), srgb8(c[2])));
    }
    ui.label(egui::RichText::new("Pitch classes C … B (live)").small().weak());
}

fn meter(ui: &mut egui::Ui, label: &str, v: f32, text: String) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).small());
        ui.add(egui::ProgressBar::new(v.clamp(0.0, 1.0)).desired_width(56.0).text(text));
    });
}

fn debug_strip(ui: &mut egui::Ui, env: &UiEnv) {
    let t = &env.ctx.inst.telemetry;
    ui.horizontal_wrapped(|ui| match env.features {
        Some(f) if f.valid => {
            for (b, name) in BAND_NAMES.iter().enumerate() {
                let n = ((f.band_db[b] + 72.0) / 66.0).clamp(0.0, 1.0);
                meter(ui, name, n, format!("{:.0}", f.band_db[b]));
            }
            meter(ui, "RMS", ((f.rms_db + 72.0) / 66.0).clamp(0.0, 1.0), format!("{:.1} dB", f.rms_db));
            meter(ui, "Centroid", f.centroid, format!("{:.0} Hz", f.centroid_hz));
            let pitch = if f.pitch_hz > 0.0 { format!("{:.1} Hz", f.pitch_hz) } else { "—".into() };
            meter(ui, "Pitch conf.", f.pitch_confidence, pitch);
            meter(ui, "Onset", f.onset, format!("{}", f.onsets));
            meter(ui, "Width", f.width, format!("ρ {:+.2}", f.correlation));
            ui.label(egui::RichText::new(if f.idle { "idle" } else { "live" }).small());
        }
        _ => {
            ui.label("No input analysed (host not processing, bypassed, or silent).");
        }
    });
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!(
                "dropped {} frames · gaps {} · lag {} · frames {} · {}",
                env.ctx.inst.ring.dropped_frames(),
                t.analysis_gaps.load(Ordering::Relaxed),
                t.analysis_lag_frames.load(Ordering::Relaxed),
                env.ctx.status.scene_frames.load(Ordering::Relaxed),
                env.ctx.status.adapter()
            ))
            .small()
            .weak(),
        );
    });
}

/// Builds the UI for one frame and returns the requested actions.
pub fn draw(ui: &mut egui::Ui, state: &mut UiState, env: &UiEnv) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let extra = env.ctx.inst.extra();
    let presenting = state.presentation_requested;
    if !presenting {
        egui::Panel::top("toolbar").show(ui, |ui| toolbar(ui, state, env, &mut actions));
        if extra.prefs.debug_strip {
            egui::Panel::bottom("strip").show(ui, |ui| debug_strip(ui, env));
        }
        if extra.prefs.controls_visible {
            egui::Panel::right("controls").resizable(true).default_size(300.0).min_size(240.0).show(ui, |ui| side_panel(ui, state, env));
        }
    }
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(egui::Color32::BLACK)).show(ui, |ui| {
        let rect = ui.available_rect_before_wrap();
        state.viewport_rect = rect;
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        if let Some(id) = env.viewport {
            ui.painter().image(id, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            state.view[0] = (state.view[0] + d.x as f64 * 0.005).clamp(-std::f64::consts::PI, std::f64::consts::PI);
            state.view[1] = (state.view[1] + d.y as f64 * 0.005).clamp(-1.2, 1.2);
        }
        if resp.double_clicked() {
            actions.push(UiAction::ResetView);
        }
        if presenting {
            resp.on_hover_text("Presentation view — Escape or the button returns");
            let r = egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 8.0), egui::vec2(110.0, 22.0));
            if ui.put(r, egui::Button::new("Leave presentation")).clicked() {
                state.presentation_requested = false;
            }
        }
        if let Some(err) = &env.renderer_error {
            let r = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width().min(460.0), 120.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(egui::RichText::new("The scene cannot be rendered").strong());
                    ui.label(egui::RichText::new(err).small());
                    ui.label(egui::RichText::new("Audio is unaffected. Parameters and saving still work.").small());
                    if ui.button("Retry").clicked() {
                        actions.push(UiAction::RetryGpu);
                    }
                });
            });
        }
    });
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{EditorContext, EditorStatus, Gesture, LoopbackPort};
    use sg_core::instance::InstanceShared;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    fn context() -> (EditorContext, Arc<LoopbackPort>) {
        let inst = InstanceShared::new();
        let port = Arc::new(LoopbackPort::new(inst.clone()));
        (EditorContext { inst, port: port.clone(), status: Arc::new(EditorStatus::default()) }, port)
    }

    #[test]
    fn a_preset_is_one_coherent_update_with_a_gesture_per_changed_parameter() {
        let (ctx, port) = context();
        ctx.inst.params.set(ParamId::Bypass, 1.0);
        ctx.inst.params.set(ParamId::PauseVisual, 1.0);
        let p = sg_core::presets::find("Well of Eternity").unwrap();
        let values = p.values();
        let before = ctx.inst.params.snapshot();
        apply_preset_values(&ctx, &values, (p.routes)());
        let gestures = port.take();
        let changed: Vec<ParamId> = ParamId::ALL
            .iter()
            .copied()
            .filter(|id| *id != ParamId::Bypass && *id != ParamId::PauseVisual && before.get(*id) != values.get(*id))
            .collect();
        assert!(!changed.is_empty());
        // Begin, set, end for each changed parameter, in order; nothing else.
        let expected: Vec<Gesture> =
            changed.iter().flat_map(|id| [Gesture::Begin(*id), Gesture::Set(*id, values.get(*id)), Gesture::End(*id)]).collect();
        assert_eq!(gestures, expected);
        for id in ParamId::ALL {
            if id != ParamId::Bypass && id != ParamId::PauseVisual {
                assert_eq!(ctx.inst.params.get(id), values.get(id), "{id:?}");
            }
        }
        // The host's and the user's switches are untouched.
        assert_eq!((ctx.inst.params.get(ParamId::Bypass), ctx.inst.params.get(ParamId::PauseVisual)), (1.0, 1.0));
        assert_eq!(ctx.inst.extra().routes, (p.routes)());
        assert_eq!(port.dirty.load(Ordering::Relaxed), 1);
        // Applying it again changes nothing and sends no gesture.
        apply_preset_values(&ctx, &values, (p.routes)());
        assert!(port.take().is_empty());
    }

    #[test]
    fn one_selector_sets_or_clears_the_extension_with_one_gesture_per_change() {
        let (ctx, port) = context();
        ctx.inst.params.set(ParamId::Scene, 5.0);
        select_scene(&ctx, SceneId::CosmicOdyssey);
        assert_eq!(ctx.inst.params.snapshot().scene(), SceneId::CosmicOdyssey);
        assert_eq!(ctx.inst.params.get(ParamId::Scene), 5.0, "the classic value stays dormant");
        let g = port.take();
        assert_eq!(
            g,
            vec![
                Gesture::Begin(ParamId::SceneExtension),
                Gesture::Set(ParamId::SceneExtension, 2.0),
                Gesture::End(ParamId::SceneExtension)
            ]
        );
        select_scene(&ctx, SceneId::GyroidOcean);
        let g = port.take();
        assert_eq!(
            g,
            vec![
                Gesture::Begin(ParamId::Scene),
                Gesture::Set(ParamId::Scene, 10.0),
                Gesture::End(ParamId::Scene),
                Gesture::Begin(ParamId::SceneExtension),
                Gesture::Set(ParamId::SceneExtension, 0.0),
                Gesture::End(ParamId::SceneExtension),
            ]
        );
        assert_eq!(ctx.inst.params.snapshot().scene(), SceneId::GyroidOcean);
        select_palette(&ctx, 13);
        assert_eq!(ctx.inst.params.snapshot().palette(), 13);
        port.take();
        select_palette(&ctx, 2);
        assert_eq!((ctx.inst.params.get(ParamId::Palette), ctx.inst.params.get(ParamId::PaletteExtension)), (2.0, 0.0));
    }

    #[test]
    fn a_saved_user_preset_restores_the_state_it_was_saved_from() {
        let (ctx, _port) = context();
        let dir = std::env::temp_dir().join(format!("stargate-ui-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = sg_core::presets::find("Alien Ocean").unwrap();
        apply_preset_values(&ctx, &p.values(), (p.routes)());
        ctx.inst.params.set(ParamId::Hue, 77.5);
        let saved = current_as_preset(&ctx, "My ocean");
        let path = sg_core::library::save(&dir, &saved, false).unwrap();
        // Something else, then the saved one back.
        let q = sg_core::presets::find("Before Creation").unwrap();
        apply_preset_values(&ctx, &q.values(), (q.routes)());
        let loaded = sg_core::library::load(&path).unwrap();
        apply_preset_values(&ctx, &loaded.params, loaded.routes.clone());
        for id in ParamId::ALL {
            if id != ParamId::Bypass && id != ParamId::PauseVisual {
                assert_eq!(ctx.inst.params.get(id), saved.params.get(id), "{id:?}");
            }
        }
        assert_eq!(ctx.inst.extra().routes, saved.routes);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
