//! GPU device ownership, adapter choice and failure capture.
//!
//! * Device limits are WebGL2-class downlevel limits raised to the
//!   adapter's resolution limits: Stargate uses only vertex and fragment
//!   shaders and uniform/vertex buffers, so it runs on GL 3.3+/GLES 3.0,
//!   Vulkan, DX12, WARP and llvmpipe/lavapipe alike.
//! * wgpu's default for an uncaptured error is to panic. Stargate installs a
//!   handler that records the error instead; a device-lost callback sets a
//!   flag. The renderer checks both every frame and reports, retries a
//!   bounded number of times, or stops drawing. Nothing here can reach the
//!   audio thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// How an adapter is chosen.
#[derive(Clone, Debug, Default)]
pub struct AdapterRequest {
    /// Restrict to backends (`None`: from `WGPU_BACKEND` or all native).
    pub backends: Option<wgpu::Backends>,
    /// Ask for a software/fallback adapter (WARP, llvmpipe, lavapipe).
    pub software: bool,
    /// Prefer an adapter whose name contains this (case-insensitive).
    pub name_hint: Option<String>,
}

impl AdapterRequest {
    /// From environment variables: `SG_BACKEND` (vulkan|dx12|gl),
    /// `SG_SOFTWARE=1`, `SG_ADAPTER=<substring>`.
    pub fn from_env() -> AdapterRequest {
        let backends = std::env::var("SG_BACKEND").ok().and_then(|b| match b.to_ascii_lowercase().as_str() {
            "vulkan" => Some(wgpu::Backends::VULKAN),
            "dx12" => Some(wgpu::Backends::DX12),
            "gl" | "gles" => Some(wgpu::Backends::GL),
            _ => None,
        });
        AdapterRequest {
            backends,
            software: std::env::var_os("SG_SOFTWARE").is_some_and(|v| v == "1"),
            name_hint: std::env::var("SG_ADAPTER").ok().filter(|s| !s.is_empty()),
        }
    }

    pub fn backends(&self) -> wgpu::Backends {
        self.backends.unwrap_or_else(|| wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY | wgpu::Backends::GL))
    }

    /// Backends to try, one at a time, in order of preference (ADR 0004):
    /// DX12, Vulkan, GL on Windows (DX12 is the compositor's native path
    /// and has the WARP software adapter); Vulkan, GL on Linux. An explicit
    /// `SG_BACKEND`/`WGPU_BACKEND` restricts the list.
    pub fn backend_order(&self) -> Vec<wgpu::Backends> {
        let allowed = self.backends();
        let order: &[wgpu::Backends] = if cfg!(windows) {
            &[wgpu::Backends::DX12, wgpu::Backends::VULKAN, wgpu::Backends::GL]
        } else {
            &[wgpu::Backends::VULKAN, wgpu::Backends::GL]
        };
        order.iter().copied().filter(|b| allowed.contains(*b)).collect()
    }
}

/// Human-readable adapter description (shown in the editor and manifests).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterSummary {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
}

impl AdapterSummary {
    pub fn of(info: &wgpu::AdapterInfo) -> AdapterSummary {
        AdapterSummary {
            name: info.name.clone(),
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
        }
    }

    pub fn line(&self) -> String {
        let drv = [self.driver.as_str(), self.driver_info.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        format!(
            "{} · {} · {}{}",
            self.name,
            self.backend,
            self.device_type,
            if drv.is_empty() { String::new() } else { format!(" · {drv}") }
        )
    }
}

/// Errors from setting up or using the GPU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuError {
    NoAdapter(String),
    Device(String),
    Surface(String),
    Lost(String),
    Validation(String),
    /// A panic inside the graphics stack, caught at the renderer boundary.
    Panic(String),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::NoAdapter(s) => write!(f, "no usable GPU adapter: {s}"),
            GpuError::Device(s) => write!(f, "GPU device creation failed: {s}"),
            GpuError::Surface(s) => write!(f, "window surface unavailable: {s}"),
            GpuError::Lost(s) => write!(f, "GPU device lost: {s}"),
            GpuError::Validation(s) => write!(f, "GPU error: {s}"),
            GpuError::Panic(s) => write!(f, "graphics stack failure: {s}"),
        }
    }
}

impl std::error::Error for GpuError {}

/// Error sink shared with wgpu's callbacks.
#[derive(Debug, Default)]
pub struct ErrorSink {
    lost: AtomicBool,
    message: Mutex<Option<String>>,
}

impl ErrorSink {
    fn record(&self, msg: String) {
        let mut m = self.message.lock().unwrap_or_else(|p| p.into_inner());
        if m.is_none() {
            *m = Some(msg);
        }
    }

    /// Takes the first recorded error since the last call.
    pub fn take(&self) -> Option<String> {
        self.message.lock().unwrap_or_else(|p| p.into_inner()).take()
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }
}

/// Texture formats and capabilities the renderer relies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// HDR scene format: `Rgba16Float` where renderable, blendable and
    /// filterable, otherwise `Rgba8Unorm` (reported as reduced range).
    pub hdr_format: wgpu::TextureFormat,
    pub max_texture: u32,
}

/// A device with its queue and diagnostics.
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub summary: AdapterSummary,
    pub caps: Caps,
    pub errors: Arc<ErrorSink>,
}

impl std::fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuContext").field("adapter", &self.summary).finish()
    }
}

/// Blocks on a future without an async runtime.
pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    pollster::block_on(f)
}

fn caps_of(adapter: &wgpu::Adapter) -> Caps {
    let f = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
    let needed = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    let ok = f.allowed_usages.contains(needed)
        && f.flags.contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
        && f.flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE);
    let max_texture = adapter.limits().max_texture_dimension_2d.min(8192);
    Caps { hdr_format: if ok { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba8Unorm }, max_texture }
}

impl GpuContext {
    /// A new instance for the requested backends (no display connection).
    pub fn instance(req: &AdapterRequest) -> wgpu::Instance {
        wgpu::Instance::new(wgpu::InstanceDescriptor { backends: req.backends(), ..wgpu::InstanceDescriptor::new_without_display_handle() })
    }

    /// Picks an adapter (optionally compatible with `surface`) and creates
    /// the device. Never panics on missing hardware: returns an error.
    pub fn create(instance: wgpu::Instance, req: &AdapterRequest, surface: Option<&wgpu::Surface<'_>>) -> Result<GpuContext, GpuError> {
        let adapter = match &req.name_hint {
            Some(hint) => {
                let hint = hint.to_ascii_lowercase();
                block_on(instance.enumerate_adapters(req.backends()))
                    .into_iter()
                    .find(|a| a.get_info().name.to_ascii_lowercase().contains(&hint) && surface.is_none_or(|s| a.is_surface_supported(s)))
                    .ok_or_else(|| GpuError::NoAdapter(format!("no adapter matching `{hint}`")))?
            }
            None => block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: req.software,
                compatible_surface: surface,
                apply_limit_buckets: false,
            }))
            .map_err(|e| GpuError::NoAdapter(e.to_string()))?,
        };
        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()).using_alignment(adapter.limits());
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("stargate"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| GpuError::Device(e.to_string()))?;
        let errors = Arc::new(ErrorSink::default());
        let sink = errors.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| sink.record(e.to_string())));
        let sink = errors.clone();
        device.set_device_lost_callback(move |reason, msg| {
            sink.lost.store(true, Ordering::Release);
            sink.record(format!("device lost ({reason:?}): {msg}"));
        });
        let summary = AdapterSummary::of(&adapter.get_info());
        let caps = caps_of(&adapter);
        Ok(GpuContext { instance, adapter, device, queue, summary, caps, errors })
    }

    /// Headless context from environment preferences: each backend in
    /// order, hardware first.
    pub fn headless() -> Result<GpuContext, GpuError> {
        let base = AdapterRequest::from_env();
        let mut last = GpuError::NoAdapter("no backend enabled".into());
        for backend in base.backend_order() {
            let req = AdapterRequest { backends: Some(backend), ..base.clone() };
            let instance = GpuContext::instance(&req);
            match GpuContext::create(instance, &req, None) {
                Ok(g) => return Ok(g),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Returns the first error recorded since the last check. Polls the
    /// device first (non-blocking) so that pending device-lost callbacks
    /// run: a real loss (driver reset, removal) is reported at once; an
    /// explicit `destroy` only once the device's queue has drained.
    pub fn check(&self) -> Result<(), GpuError> {
        let _ = self.device.poll(wgpu::PollType::Poll);
        if self.errors.is_lost() {
            return Err(GpuError::Lost(self.errors.take().unwrap_or_default()));
        }
        match self.errors.take() {
            Some(e) => Err(GpuError::Validation(e)),
            None => Ok(()),
        }
    }
}

/// Lists every adapter visible to the requested backends (diagnostics).
pub fn list_adapters(req: &AdapterRequest) -> Vec<AdapterSummary> {
    let instance = GpuContext::instance(req);
    block_on(instance.enumerate_adapters(req.backends())).iter().map(|a| AdapterSummary::of(&a.get_info())).collect()
}
