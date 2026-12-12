//! One open view of an instance: the GPU device, window surface, scene
//! renderer, egui painter, simulation and analysis worker. Created when the
//! editor window is created (never at scan, init or activation), owned by
//! the window's thread, dropped when the window closes: the worker is
//! stopped and joined, then GPU objects are released in order (surface,
//! renderers, device).

use crate::port::EditorContext;
use crate::ui::{UiAction, UiEnv, UiState};
use sg_core::analysis::FeatureFrame;
use sg_core::params::ParamId;
use sg_core::sim::{Simulation, StepInput, VisualState};
use sg_core::worker::AnalysisWorker;
use sg_geometry::engines::QualityLimits;
use sg_render::gpu::{AdapterRequest, GpuContext};
use sg_render::Renderer;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Features older than this (wall time) count as "no input".
pub const STALE_AFTER: Duration = Duration::from_millis(500);
/// Bounded renderer recreation attempts after a device loss.
pub const MAX_GPU_RETRIES: u32 = 3;

/// Window-surface state.
struct SurfaceState {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

/// GPU side (absent when the GPU failed; the UI then cannot be drawn and
/// the window reports the failure).
struct Graphics {
    gpu: Arc<GpuContext>,
    surface: SurfaceState,
    renderer: Option<Renderer>,
    egui: egui_wgpu::Renderer,
    viewport_tex: Option<(egui::TextureId, (u32, u32))>,
}

pub struct Session {
    ctx: EditorContext,
    worker: Option<AnalysisWorker>,
    sim: Simulation,
    gfx: Option<Graphics>,
    egui: egui::Context,
    pub ui: UiState,
    start: Instant,
    last_frame: Option<Instant>,
    last_seq: u64,
    last_seq_at: Instant,
    latest: Option<FeatureFrame>,
    retries: u32,
    visible: bool,
    last_vs: Option<VisualState>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("visible", &self.visible).finish()
    }
}

fn choose_format(caps: &wgpu::SurfaceCapabilities) -> Option<wgpu::TextureFormat> {
    // egui paints gamma-encoded colours: prefer a non-sRGB surface.
    let pref = [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm];
    pref.iter().copied().find(|f| caps.formats.contains(f)).or_else(|| caps.formats.first().copied())
}

fn choose_present_mode(caps: &wgpu::SurfaceCapabilities) -> wgpu::PresentMode {
    // Never block the host's UI thread on vsync where avoidable: pacing is
    // done with timers; Mailbox avoids tearing.
    for m in [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate, wgpu::PresentMode::Fifo] {
        if caps.present_modes.contains(&m) {
            return m;
        }
    }
    wgpu::PresentMode::Fifo
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

impl Session {
    /// Creates the GPU device and surface for `window` (any window and
    /// display handle that stays valid for the session) and starts the
    /// analysis worker. Hardware adapters are tried first, then a software
    /// adapter. Errors leave nothing running.
    pub fn new<W>(ctx: EditorContext, window: W, size: (u32, u32), pixels_per_point: f32) -> Result<Session, String>
    where
        W: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + Clone + Send + Sync + std::fmt::Debug + 'static,
    {
        let gfx = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Session::create_graphics(&ctx, window, size)))
            .map_err(|p| format!("graphics stack panicked: {}", panic_text(p)))??;
        let worker = AnalysisWorker::start(ctx.inst.clone()).map_err(|e| format!("analysis worker: {e}"))?;
        let egui = egui::Context::default();
        egui.set_visuals(crate::ui::visuals());
        egui.set_pixels_per_point(pixels_per_point.max(0.5));
        let params = ctx.inst.params.snapshot();
        *ctx.status.adapter.lock().unwrap_or_else(|p| p.into_inner()) = gfx.gpu.summary.line();
        ctx.status.state.store(1, Ordering::Release);
        Ok(Session {
            sim: Simulation::with_params(&params),
            worker: Some(worker),
            gfx: Some(gfx),
            egui,
            ui: UiState::default(),
            start: Instant::now(),
            last_frame: None,
            last_seq: 0,
            last_seq_at: Instant::now(),
            latest: None,
            retries: 0,
            visible: true,
            last_vs: None,
            ctx,
        })
    }

    fn create_graphics<W>(ctx: &EditorContext, window: W, size: (u32, u32)) -> Result<Graphics, String>
    where
        W: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + Clone + Send + Sync + std::fmt::Debug + 'static,
    {
        let base = AdapterRequest::from_env();
        let mut last_err = String::new();
        let mut attempts = Vec::new();
        for software in [base.software, true] {
            for backend in base.backend_order() {
                attempts.push(AdapterRequest { backends: Some(backend), software, ..base.clone() });
            }
        }
        for req in attempts {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: req.backends(),
                ..wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window.clone()))
            });
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    last_err = format!("surface: {e}");
                    continue;
                }
            };
            let gpu = match GpuContext::create(instance, &req, Some(&surface)) {
                Ok(g) => Arc::new(g),
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };
            let caps = surface.get_capabilities(&gpu.adapter);
            let Some(format) = choose_format(&caps) else {
                last_err = "the surface supports no colour format".into();
                continue;
            };
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: size.0.max(1),
                height: size.1.max(1),
                present_mode: choose_present_mode(&caps),
                desired_maximum_frame_latency: 2,
                alpha_mode: caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto),
                view_formats: vec![],
                color_space: wgpu::SurfaceColorSpace::Auto,
            };
            surface.configure(&gpu.device, &config);
            if let Err(e) = gpu.check() {
                last_err = e.to_string();
                continue;
            }
            let renderer = match Renderer::new(gpu.clone()) {
                Ok(r) => Some(r),
                Err(e) => {
                    ctx.status.set_error(format!("scene renderer unavailable: {e}"));
                    None
                }
            };
            let egui = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
            return Ok(Graphics { gpu, surface: SurfaceState { surface, config }, renderer, egui, viewport_tex: None });
        }
        Err(format!("no GPU could drive the editor window ({last_err})"))
    }

    pub fn egui(&self) -> &egui::Context {
        &self.egui
    }

    /// Hidden or minimized: stop drawing and capturing; shown again:
    /// resume with a fresh snapshot and no catch-up.
    pub fn set_visible(&mut self, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.ctx.inst.ring.set_active(visible && self.worker.is_some());
        self.last_frame = None;
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    fn features(&mut self, now: Instant) -> Option<FeatureFrame> {
        if let Some((f, seq)) = self.ctx.inst.mailbox.latest() {
            if seq != self.last_seq {
                self.last_seq = seq;
                self.last_seq_at = now;
                self.latest = Some(f);
            }
        }
        // No new analysis for a while (host stopped processing, bypass):
        // the scene decays to its autonomous motion.
        if now.duration_since(self.last_seq_at) > STALE_AFTER {
            return None;
        }
        self.latest
    }

    /// Draws one frame into a surface of `size` physical pixels. Returns
    /// the time until the next frame should be drawn.
    pub fn frame(&mut self, raw: egui::RawInput, size: (u32, u32), toggle_pause: bool, escape: bool) -> Duration {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.frame_inner(raw, size, toggle_pause, escape)));
        match result {
            Ok(d) => d,
            Err(p) => {
                // A panic in the graphics stack: drop the GPU side entirely.
                self.ctx.status.set_error(format!("graphics stack failure: {}", panic_text(p)));
                self.ctx.status.state.store(2, Ordering::Release);
                self.gfx = None;
                Duration::from_millis(250)
            }
        }
    }

    fn frame_inner(&mut self, raw: egui::RawInput, size: (u32, u32), toggle_pause: bool, escape: bool) -> Duration {
        let now = Instant::now();
        let extra = self.ctx.inst.extra();
        let interval = Duration::from_secs_f64(1.0 / extra.prefs.fps.clamp(15, 60) as f64);
        if !self.visible || size.0 == 0 || size.1 == 0 {
            self.last_frame = None;
            return Duration::from_millis(100);
        }
        if toggle_pause {
            let paused = self.ctx.inst.params.get(ParamId::PauseVisual) >= 0.5;
            self.ctx.port.begin(ParamId::PauseVisual);
            self.ctx.port.set(ParamId::PauseVisual, if paused { 0.0 } else { 1.0 });
            self.ctx.port.end(ParamId::PauseVisual);
        }
        if escape {
            self.ui.presentation_requested = false;
        }
        let dt = self.last_frame.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.0);
        self.last_frame = Some(now);
        let params = self.ctx.inst.params.snapshot();
        let features = self.features(now);
        let vs = self.sim.step(&StepInput {
            params: &params,
            routes: &extra.routes,
            prefs: &extra.prefs,
            features: features.as_ref(),
            dt,
            view: self.ui.view,
        });
        self.last_vs = Some(vs);

        let Some(gfx) = self.gfx.as_mut() else { return Duration::from_millis(250) };
        // Recreate the surface configuration on resize.
        if gfx.surface.config.width != size.0 || gfx.surface.config.height != size.1 {
            gfx.surface.config.width = size.0;
            gfx.surface.config.height = size.1;
            gfx.surface.surface.configure(&gfx.gpu.device, &gfx.surface.config);
        }
        self.ctx.status.surface_size.store((size.0 as u64) << 32 | size.1 as u64, Ordering::Release);

        // UI first: it decides the viewport rectangle.
        let env = UiEnv {
            ctx: &self.ctx,
            features: features.as_ref(),
            sim: &self.sim,
            vs: &vs,
            viewport: gfx.viewport_tex.map(|(id, _)| id),
            renderer_error: if gfx.renderer.is_none() { Some(self.ctx.status.error()) } else { None },
        };
        let mut actions = Vec::new();
        let output = self.egui.run_ui(raw, |ctx| actions = crate::ui::draw(ctx, &mut self.ui, &env));
        for a in actions {
            match a {
                UiAction::ResetView => {
                    self.ui.view = [0.0, 0.0];
                    self.sim.reset_scene();
                    if let Some(r) = gfx.renderer.as_mut() {
                        r.reset_feedback();
                    }
                }
                UiAction::RetryGpu => {
                    self.retries = 0;
                    if gfx.renderer.is_none() {
                        match Renderer::new(gfx.gpu.clone()) {
                            Ok(r) => {
                                gfx.renderer = Some(r);
                                self.ctx.status.set_error("");
                            }
                            Err(e) => self.ctx.status.set_error(format!("scene renderer unavailable: {e}")),
                        }
                    }
                }
            }
        }

        // Scene into the viewport texture.
        let ppp = self.egui.pixels_per_point();
        let vp = self.ui.viewport_rect;
        let vw = ((vp.width() * ppp).round() as u32).max(1);
        let vh = ((vp.height() * ppp).round() as u32).max(1);
        let limits = QualityLimits::for_tier(extra.prefs.quality);
        if let Some(r) = gfx.renderer.as_mut() {
            match r.render(&vs, &limits, vw, vh) {
                Ok(info) => {
                    if info.drawn {
                        self.ctx.status.scene_frames.fetch_add(1, Ordering::Relaxed);
                        self.ctx.inst.telemetry.render_frames.fetch_add(1, Ordering::Relaxed);
                    }
                    let u = r.last_uniforms();
                    let bytes: &[u8] = sg_geometry::bytemuck::bytes_of(u);
                    let h = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
                    self.ctx.status.uniforms_hash.store(h, Ordering::Relaxed);
                    let out = r.output_size().unwrap_or((vw, vh));
                    if let Some(view) = r.output_view() {
                        match gfx.viewport_tex {
                            Some((id, s)) if s == out => {
                                let _ = id;
                            }
                            Some((id, _)) => {
                                gfx.egui.update_egui_texture_from_wgpu_texture(&gfx.gpu.device, view, wgpu::FilterMode::Linear, id);
                                gfx.viewport_tex = Some((id, out));
                            }
                            None => {
                                let id = gfx.egui.register_native_texture(&gfx.gpu.device, view, wgpu::FilterMode::Linear);
                                gfx.viewport_tex = Some((id, out));
                            }
                        }
                    }
                }
                Err(e) => {
                    self.ctx.status.set_error(format!("scene renderer: {e}"));
                    gfx.renderer = None;
                    gfx.viewport_tex = None;
                    if self.retries < MAX_GPU_RETRIES && !gfx.gpu.errors.is_lost() {
                        self.retries += 1;
                        if let Ok(r) = Renderer::new(gfx.gpu.clone()) {
                            gfx.renderer = Some(r);
                        }
                    }
                }
            }
        }

        // Texture updates are applied every frame, whether or not the
        // surface can be painted this time (a skipped update would lose the
        // font atlas or the viewport binding).
        let mut output = output;
        let mut textures = std::mem::take(&mut output.textures_delta);
        {
            let device = &gfx.gpu.device;
            let queue = &gfx.gpu.queue;
            for (id, deltas) in &textures.set {
                for delta in deltas.iter() {
                    gfx.egui.update_texture(device, queue, *id, delta);
                }
            }
        }
        let free: Vec<egui::TextureId> = textures.free.iter().copied().collect();
        textures.clear();

        // Paint egui onto the window surface.
        let frame = match gfx.surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gfx.surface.surface.configure(&gfx.gpu.device, &gfx.surface.config);
                None
            }
            _ => None,
        };
        let Some(frame) = frame else {
            for id in &free {
                gfx.egui.free_texture(id);
            }
            return interval;
        };
        let jobs = self.egui.tessellate(output.shapes, output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [size.0, size.1], pixels_per_point: output.pixels_per_point };
        let device = &gfx.gpu.device;
        let queue = &gfx.gpu.queue;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("editor") });
        let user = gfx.egui.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        {
            let view = frame.texture.create_view(&Default::default());
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.01, g: 0.01, b: 0.02, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            gfx.egui.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        for id in &free {
            gfx.egui.free_texture(id);
        }
        queue.submit(user.into_iter().chain([encoder.finish()]));
        queue.present(frame);
        self.ctx.status.presented.fetch_add(1, Ordering::Relaxed);
        if let Err(e) = gfx.gpu.check() {
            self.ctx.status.set_error(e.to_string());
        }
        let spent = now.elapsed();
        interval.saturating_sub(spent).max(Duration::from_millis(1))
    }

    /// The most recent visual state (diagnostics, tests).
    pub fn last_visual(&self) -> Option<&VisualState> {
        self.last_vs.as_ref()
    }

    pub fn has_gpu(&self) -> bool {
        self.gfx.is_some()
    }

    /// Time since the session started.
    pub fn age(&self) -> Duration {
        self.start.elapsed()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Opt-in diagnostics for hosts and tests that cannot see the
        // editor's status (never on the audio thread).
        if std::env::var_os("SG_EDITOR_LOG").is_some() {
            let st = &self.ctx.status;
            eprintln!(
                "stargate editor: adapter '{}', scene frames {}, presented {}, surface {:?}, visible {}, error '{}'",
                st.adapter(),
                st.scene_frames.load(Ordering::Relaxed),
                st.presented.load(Ordering::Relaxed),
                st.surface_size(),
                self.visible,
                st.error()
            );
        }
        // Worker first (it only needs the instance), then GPU objects.
        if let Some(w) = self.worker.take() {
            w.stop(&self.ctx.inst.ring);
        }
        if let Some(gfx) = self.gfx.take() {
            let Graphics { gpu, surface, renderer, egui, viewport_tex: _ } = gfx;
            drop(surface);
            drop(renderer);
            drop(egui);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            drop(gpu);
        }
        self.ctx.status.state.store(0, Ordering::Release);
    }
}
