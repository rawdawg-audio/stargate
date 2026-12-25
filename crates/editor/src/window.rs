//! Embedding the editor in a host-provided native parent window (X11 child
//! window on Linux, including XWayland; Win32 child `HWND` on Windows) with
//! baseview, and drawing it with wgpu.
//!
//! Threads: on Windows the window lives on the host's UI thread; on X11
//! baseview services the child window's own X connection on a plugin-owned
//! thread, which also owns the GPU session. Calls the host must receive on
//! its main thread are marshalled through [`HostHooks::call_main_thread`].
//! Nothing here runs on, waits for or locks against the audio thread.

use crate::port::EditorContext;
use crate::session::Session;
use crate::{input::InputState, INITIAL_SIZE};
use baseview::dpi::{LogicalSize, PhysicalSize, Size};
use baseview::host::{Host, HostCallbacks, HostMainThreadCaller};
use baseview::{Event, EventStatus, HandlerError, Window, WindowContext, WindowHandler, WindowSize};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use std::cell::{Cell, RefCell};
use std::num::{NonZeroIsize, NonZeroU32};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Period of the frame timer (the frame-rate cap is applied in `draw`).
const FRAME_TIMER: Duration = Duration::from_millis(8);

/// A native parent window supplied by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentWindow {
    /// X11 window ID (also what XWayland provides).
    X11(u32),
    /// Win32 `HWND`.
    Win32(isize),
}

impl HasWindowHandle for ParentWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = match *self {
            ParentWindow::X11(id) => {
                RawWindowHandle::Xcb(raw_window_handle::XcbWindowHandle::new(NonZeroU32::new(id).ok_or(HandleError::Unavailable)?))
            }
            ParentWindow::Win32(h) => {
                RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(NonZeroIsize::new(h).ok_or(HandleError::Unavailable)?))
            }
        };
        // SAFETY: the handle is a plain identifier supplied by the host for
        // the duration of the editor; the host keeps the parent alive until
        // it has closed the editor (CLAP `gui.destroy`, VST3 `removed`).
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl ParentWindow {
    /// `true` if this kind of parent can be embedded into on this OS.
    pub fn is_supported(&self) -> bool {
        match self {
            ParentWindow::X11(id) => cfg!(target_os = "linux") && *id != 0,
            ParentWindow::Win32(h) => cfg!(target_os = "windows") && *h != 0,
        }
    }
}

/// Callbacks from the editor window to the plugin adapter.
#[derive(Default)]
pub struct HostHooks {
    /// The window (on X11: its own thread) needs
    /// [`EditorWindow::host_main_thread_callback`] to be called on the
    /// host's main thread soon.
    pub call_main_thread: Option<Box<dyn FnMut() + Send>>,
    /// The editor wants a new size (physical pixels). Return `false` if the
    /// host refused.
    pub request_resize: Option<Box<dyn FnMut(u32, u32) -> bool>>,
    /// The window was destroyed from outside the plugin's control.
    pub destroyed: Option<Box<dyn FnMut()>>,
}

struct MainThread(Box<dyn FnMut() + Send>);

impl HostMainThreadCaller for MainThread {
    fn call_main_thread(&mut self) {
        (self.0)();
    }
}

struct Callbacks {
    resize: Option<Box<dyn FnMut(u32, u32) -> bool>>,
    destroyed: Option<Box<dyn FnMut()>>,
}

impl HostCallbacks for Callbacks {
    fn request_resize(&mut self, new_size: WindowSize) -> Result<(), HandlerError> {
        match &mut self.resize {
            Some(f) => {
                if f(new_size.physical.width, new_size.physical.height) {
                    Ok(())
                } else {
                    Err(HandlerError::from_boxed("host refused the resize".into()))
                }
            }
            None => Ok(()),
        }
    }

    fn destroyed(&mut self) {
        if let Some(f) = &mut self.destroyed {
            f();
        }
    }
}

struct Inner {
    session: Option<Session>,
    /// Earliest time of the next frame (frame-rate cap).
    next_frame: Instant,
    input: InputState,
    size: (u32, u32),
    scale: f64,
    start: Instant,
    wants_keyboard: bool,
    #[cfg(target_os = "linux")]
    loaded_before: Vec<std::ffi::CString>,
    frames: u32,
}

struct Handler {
    /// Kept alive: on X11 baseview's timer only holds a weak reference to
    /// its handle and stops calling back once the handle is dropped.
    _frame_timer: baseview::TimerHandle,
    ctx: WindowContext,
    inner: RefCell<Inner>,
    visible: Arc<AtomicBool>,
    close_requested: Arc<AtomicBool>,
    /// `draw` has been called at least once.
    drawn: Cell<bool>,
}

impl Handler {
    /// Asks for a redraw, except on X11 before the first one. There,
    /// baseview 0.4.2 draws when the X server answers its Present request,
    /// but listens for answers only once the window is mapped. A request
    /// made while the window is still hidden (a host that takes a moment
    /// between CLAP `set_parent` and `show`) loses its answer, and baseview
    /// waits for it forever: the editor stays black. It requests the first
    /// frame itself when the window is mapped.
    fn request_redraw(&self) {
        if cfg!(target_os = "linux") && !self.drawn.get() {
            return;
        }
        self.ctx.request_redraw();
    }
}

impl WindowHandler for Handler {
    fn draw(&self) -> Result<(), HandlerError> {
        self.drawn.set(true);
        let Ok(mut inner) = self.inner.try_borrow_mut() else { return Ok(()) };
        let inner = &mut *inner;
        let Some(session) = inner.session.as_mut() else { return Ok(()) };
        session.set_visible(self.visible.load(Ordering::Acquire));
        // The frame timer drives redraws; this caps the rate without spinning.
        let now = Instant::now();
        if now < inner.next_frame {
            return Ok(());
        }
        let raw = inner.input.take_raw(inner.size, inner.start.elapsed().as_secs_f64());
        let pause = std::mem::take(&mut inner.input.toggle_pause);
        let escape = std::mem::take(&mut inner.input.escape);
        let next = session.frame(raw, inner.size, pause, escape);
        inner.wants_keyboard = session.egui().egui_wants_keyboard_input();
        // Pin what the graphics stack loaded while creating the device and
        // drawing the first frames (Linux).
        #[cfg(target_os = "linux")]
        if inner.frames < 4 {
            crate::pin::pin_new(&inner.loaded_before);
            inner.loaded_before = crate::pin::loaded();
        }
        inner.frames = inner.frames.saturating_add(1);
        inner.next_frame = now + next;
        Ok(())
    }

    fn on_timer(&self, _timer: &baseview::TimerHandle) {
        if self.close_requested.load(Ordering::Acquire) {
            self.ctx.request_close();
            return;
        }
        // A fixed timer (not a chain of redraw requests) keeps the editor
        // alive across hide/show and host focus changes.
        self.request_redraw();
    }

    fn resized(&self, new_size: WindowSize) -> Result<(), HandlerError> {
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            inner.size = (new_size.physical.width, new_size.physical.height);
            inner.scale = new_size.scale_factor;
            inner.input.pixels_per_point = new_size.scale_factor as f32;
            if let Some(s) = inner.session.as_mut() {
                s.egui().set_pixels_per_point(new_size.scale_factor as f32);
            }
        }
        self.request_redraw();
        Ok(())
    }

    fn on_event(&self, event: Event) -> EventStatus {
        let Ok(mut inner) = self.inner.try_borrow_mut() else { return EventStatus::Ignored };
        let wants = inner.wants_keyboard;
        let status = inner.input.on_event(&event, wants);
        drop(inner);
        self.request_redraw();
        status
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        // Session drop: worker joined, GPU released, on this thread.
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            inner.session = None;
        }
    }
}

/// An open editor window. Not `Send`: it lives on the thread that opened it
/// (the host's main thread).
pub struct EditorWindow {
    window: Option<Window>,
    visible: Arc<AtomicBool>,
    close_requested: Arc<AtomicBool>,
    inst: Arc<sg_core::instance::InstanceShared>,
}

impl std::fmt::Debug for EditorWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorWindow").field("open", &self.window.is_some()).finish()
    }
}

impl EditorWindow {
    /// Creates the editor as a child of `parent`. `size` is in physical
    /// pixels. Creates the GPU session on the window's thread; if no GPU
    /// can drive the window, fails and leaves nothing behind (audio,
    /// parameters and state are unaffected; the host can show its generic
    /// controls).
    pub fn open(
        parent: ParentWindow,
        size: (u32, u32),
        visible: bool,
        fallback_scale: Option<f64>,
        ctx: EditorContext,
        hooks: HostHooks,
    ) -> Result<EditorWindow, String> {
        if !parent.is_supported() {
            return Err("this kind of parent window is not supported on this platform".into());
        }
        let settings = baseview::WindowSettings::default()
            .with_title(sg_core::PRODUCT_NAME)
            .with_size(Size::Physical(PhysicalSize::new(size.0.max(1), size.1.max(1))))
            .with_min_size::<Size>(Size::Logical(LogicalSize::new(crate::MIN_SIZE.0 as f64, crate::MIN_SIZE.1 as f64)))
            .with_resizable(true)
            .with_parent(&parent)
            .with_fallback_scale_factor(fallback_scale);
        let mut host = Host::new();
        if let Some(f) = hooks.call_main_thread {
            host = host.with_main_thread(MainThread(f));
        }
        host = host.with_callbacks(Callbacks { resize: hooks.request_resize, destroyed: hooks.destroyed });
        let visible_flag = Arc::new(AtomicBool::new(visible));
        let handler_visible = visible_flag.clone();
        let close_flag = Arc::new(AtomicBool::new(false));
        let handler_close = close_flag.clone();
        let inst = ctx.inst.clone();
        let window = Window::create_with_host(
            settings,
            move |wctx: WindowContext| {
                #[cfg(target_os = "linux")]
                let loaded_before = crate::pin::loaded();
                let ws = wctx.size();
                let physical = (ws.physical.width.max(1), ws.physical.height.max(1));
                let scale = ws.scale_factor;
                let session =
                    Session::new(ctx, wctx.platform_handle(), physical, scale as f32).map_err(|e| HandlerError::from_boxed(e.into()))?;
                #[cfg(target_os = "linux")]
                crate::pin::pin_new(&loaded_before);
                let input = InputState { pixels_per_point: scale as f32, ..InputState::default() };
                let frame_timer =
                    wctx.create_timer(FRAME_TIMER).map_err(|e| HandlerError::from_boxed(format!("frame timer: {e}").into()))?;
                // X11: not before the window is mapped (see `Handler::request_redraw`).
                if !cfg!(target_os = "linux") {
                    wctx.request_redraw();
                }
                Ok(Handler {
                    _frame_timer: frame_timer,
                    inner: RefCell::new(Inner {
                        session: Some(session),
                        next_frame: Instant::now(),
                        input,
                        size: physical,
                        scale,
                        start: Instant::now(),
                        wants_keyboard: false,
                        #[cfg(target_os = "linux")]
                        loaded_before: crate::pin::loaded(),
                        frames: 0,
                    }),
                    ctx: wctx,
                    visible: handler_visible,
                    close_requested: handler_close,
                    drawn: Cell::new(false),
                })
            },
            Some(host),
        )
        .map_err(|e| e.to_string())?;
        if visible {
            window.show().map_err(|e| e.to_string())?;
        }
        Ok(EditorWindow { window: Some(window), visible: visible_flag, close_requested: close_flag, inst })
    }

    fn win(&self) -> Option<&Window> {
        self.window.as_ref()
    }

    /// Current size in physical pixels.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.win().map(|w| {
            let s = w.size();
            (s.physical.width, s.physical.height)
        })
    }

    pub fn scale(&self) -> f64 {
        self.win().map(|w| w.size().scale_factor).unwrap_or(1.0)
    }

    /// Host-driven resize (physical pixels).
    pub fn resize(&self, width: u32, height: u32) -> Result<(), String> {
        match self.win() {
            Some(w) => w.resize(Size::Physical(PhysicalSize::new(width.max(1), height.max(1)))).map_err(|e| e.to_string()),
            None => Err("editor is closed".into()),
        }
    }

    pub fn show(&self) -> Result<(), String> {
        self.visible.store(true, Ordering::Release);
        self.win().ok_or("editor is closed")?.show().map_err(|e| e.to_string())
    }

    /// Hides the window: drawing and capture stop until it is shown again.
    pub fn hide(&self) -> Result<(), String> {
        self.visible.store(false, Ordering::Release);
        self.inst.ring.set_active(false);
        self.win().ok_or("editor is closed")?.hide().map_err(|e| e.to_string())
    }

    pub fn is_open(&self) -> bool {
        self.win().is_some_and(|w| w.is_open())
    }

    /// Runs window work that must happen on the host's main thread (X11).
    pub fn host_main_thread_callback(&self) {
        if let Some(w) = self.win() {
            w.host_main_thread_callback();
        }
    }

    /// Closes the window and releases every resource tied to it (the GPU
    /// session and the analysis worker are gone when this returns).
    pub fn close(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        let Some(w) = self.window.take() else { return };
        // X11: baseview 0.4.2 joins its window thread on drop only if the
        // thread has not just stopped (a racing "show" request makes it
        // return early without joining). Ask the window to close from its
        // own thread first and wait, bounded, until it reports closed; the
        // drop then joins. Windows closes synchronously on this thread.
        if cfg!(target_os = "linux") {
            self.close_requested.store(true, Ordering::Release);
            let deadline = Instant::now() + CLOSE_TIMEOUT;
            while w.is_open() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        w.close();
    }
}

/// Longest wait for the editor's window thread to finish closing.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);

impl Drop for EditorWindow {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// The default editor size in physical pixels for a host scale factor.
pub fn default_size(scale: f64) -> (u32, u32) {
    ((INITIAL_SIZE.0 as f64 * scale).round() as u32, (INITIAL_SIZE.1 as f64 * scale).round() as u32)
}
