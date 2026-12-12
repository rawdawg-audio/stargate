//! The editor's connection to its plugin instance.

use sg_core::instance::InstanceShared;
use sg_core::params::ParamId;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// What the editor may ask of the plugin it belongs to. Every method may be
/// called from the editor's UI thread (on X11 not the host's main thread),
/// so implementations only *enqueue* work with thread requirements.
pub trait HostPort: Send + Sync {
    /// The user starts changing `id`.
    fn begin(&self, id: ParamId);
    /// New plain value from the editor. Implementations store it in the
    /// instance's shared parameters at once (hosts that ignore output
    /// events still read it back) and queue it for the host.
    fn set(&self, id: ParamId, plain: f64);
    /// The change is complete.
    fn end(&self, id: ParamId);
    /// Routes or preferences changed: the host should consider the session
    /// modified.
    fn state_changed(&self);
    /// The editor finished a frame and holds no lock.
    fn frame_done(&self) {}
}

/// Recorded gesture (tests and the loopback port).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Begin(ParamId),
    Set(ParamId, f64),
    End(ParamId),
}

/// In-memory port used by the editor's own tests and the standalone
/// harness: values go straight to the instance, gestures are recorded.
#[derive(Debug)]
pub struct LoopbackPort {
    pub inst: Arc<InstanceShared>,
    pub gestures: Mutex<Vec<Gesture>>,
    pub dirty: AtomicU32,
}

impl LoopbackPort {
    pub fn new(inst: Arc<InstanceShared>) -> Self {
        LoopbackPort { inst, gestures: Mutex::new(Vec::new()), dirty: AtomicU32::new(0) }
    }

    pub fn take(&self) -> Vec<Gesture> {
        std::mem::take(&mut *self.gestures.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

impl HostPort for LoopbackPort {
    fn begin(&self, id: ParamId) {
        self.gestures.lock().unwrap_or_else(|p| p.into_inner()).push(Gesture::Begin(id));
    }
    fn set(&self, id: ParamId, plain: f64) {
        if let Some(v) = id.desc().sanitize_plain(plain) {
            self.inst.params.set(id, v);
            self.gestures.lock().unwrap_or_else(|p| p.into_inner()).push(Gesture::Set(id, v));
        }
    }
    fn end(&self, id: ParamId) {
        self.gestures.lock().unwrap_or_else(|p| p.into_inner()).push(Gesture::End(id));
    }
    fn state_changed(&self) {
        self.dirty.fetch_add(1, Ordering::Relaxed);
    }
}

/// Live status of an open editor, readable from any thread (adapters,
/// tests, diagnostics). Real values only.
#[derive(Debug, Default)]
pub struct EditorStatus {
    /// Scene frames the renderer drew into the viewport.
    pub scene_frames: AtomicU64,
    /// Frames presented to the window surface.
    pub presented: AtomicU64,
    /// Current surface size (width << 32 | height), physical pixels.
    pub surface_size: AtomicU64,
    /// 1 while the editor is open, 2 while it runs without GPU (failure).
    pub state: AtomicU32,
    pub adapter: Mutex<String>,
    pub last_error: Mutex<String>,
    /// Hash of the last frame's FrameUniforms (to show they change).
    pub uniforms_hash: AtomicU64,
}

impl EditorStatus {
    pub fn set_error(&self, e: impl Into<String>) {
        *self.last_error.lock().unwrap_or_else(|p| p.into_inner()) = e.into();
    }
    pub fn error(&self) -> String {
        self.last_error.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    pub fn adapter(&self) -> String {
        self.adapter.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    pub fn surface_size(&self) -> (u32, u32) {
        let v = self.surface_size.load(Ordering::Acquire);
        ((v >> 32) as u32, v as u32)
    }
}

/// Everything an editor window needs from its instance.
#[derive(Clone)]
pub struct EditorContext {
    pub inst: Arc<InstanceShared>,
    pub port: Arc<dyn HostPort>,
    pub status: Arc<EditorStatus>,
}

impl std::fmt::Debug for EditorContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorContext").finish()
    }
}
