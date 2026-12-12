//! SG-13 (VST3): the editor view embedded in a real native parent window
//! (X11 on Linux, an `HWND` on Windows) through `IPlugView`, loaded from the
//! built module's `GetPluginFactory`. Checks: a view created and released
//! without `attached` (as rawDAWg's scan does) creates nothing; after
//! `attached` the child window shows the GPU viewport (pixels captured);
//! resize; `removed`; repeated rounds; thread count back to baseline. On
//! Linux the host `IPlugFrame` offers `IRunLoop`, as VST3 requires.
//! Adapted from Event Horizon's `eh13_vst3_gui.rs` (same owner and licence).
//!
//! Needs a display and a GPU adapter (hardware or software). Without a
//! display: NOT RUN; with `SG_REQUIRE_DISPLAY` set that is a failure.
#![allow(clippy::unnecessary_cast)] // binding integer types differ per platform
#![cfg(any(target_os = "linux", target_os = "windows"))]
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vst3::Steinberg::Linux::{IEventHandler, IRunLoop, IRunLoopTrait, ITimerHandler, ITimerHandlerTrait, TimerInterval};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComRef, ComWrapper, Interface};

#[path = "../../../test-support/host_window.rs"]
mod host_window;
use host_window::HostWindow;

/// Host frame: accepts resize requests and offers a run loop whose timers
/// the test fires by hand (as a host's UI loop would).
struct Frame {
    timers: RefCell<Vec<ComPtr<ITimerHandler>>>,
    log: Arc<Mutex<Vec<String>>>,
}

impl Class for Frame {
    type Interfaces = (IPlugFrame, IRunLoop);
}

impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, _view: *mut IPlugView, _newSize: *mut ViewRect) -> tresult {
        self.log.lock().unwrap().push("resizeView".into());
        kResultOk
    }
}

impl IRunLoopTrait for Frame {
    unsafe fn registerEventHandler(&self, _handler: *mut IEventHandler, _fd: i32) -> tresult {
        kNotImplemented
    }
    unsafe fn unregisterEventHandler(&self, _handler: *mut IEventHandler) -> tresult {
        kNotImplemented
    }
    unsafe fn registerTimer(&self, handler: *mut ITimerHandler, milliseconds: TimerInterval) -> tresult {
        // SAFETY: the plugin passes a valid handler; the host keeps a reference.
        let Some(h) = (unsafe { ComRef::from_raw(handler) }) else { return kInvalidArgument };
        self.timers.borrow_mut().push(h.to_com_ptr());
        self.log.lock().unwrap().push(format!("registerTimer {milliseconds}"));
        kResultOk
    }
    unsafe fn unregisterTimer(&self, handler: *mut ITimerHandler) -> tresult {
        let before = self.timers.borrow().len();
        self.timers.borrow_mut().retain(|t| t.as_ptr() != handler);
        self.log.lock().unwrap().push("unregisterTimer".into());
        if self.timers.borrow().len() < before {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

struct Handler {
    log: Arc<Mutex<Vec<String>>>,
}

impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        self.log.lock().unwrap().push(format!("begin {id}"));
        kResultOk
    }
    unsafe fn performEdit(&self, id: ParamID, _valueNormalized: ParamValue) -> tresult {
        self.log.lock().unwrap().push(format!("perform {id}"));
        kResultOk
    }
    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        self.log.lock().unwrap().push(format!("end {id}"));
        kResultOk
    }
    unsafe fn restartComponent(&self, _flags: int32) -> tresult {
        kResultOk
    }
}

fn library_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let path = exe.parent().unwrap().join(if cfg!(windows) { "stargate_vst3.dll" } else { "libstargate_vst3.so" });
    assert!(path.is_file(), "plugin module not found at {}", path.display());
    path
}

const WAIT: Duration = Duration::from_secs(20);

fn thread_count() -> Option<usize> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_dir("/proc/self/task").ok().map(|d| d.count())
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn save(cap: &host_window::Capture, name: &str) {
    if let Some(dir) = std::env::var_os("SG_EVIDENCE_DIR") {
        let dir = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        let _ = cap.write_ppm(&dir.join(format!("{name}.ppm")));
    }
}
/// This platform's VST3 window type and the other platform's (refused).
#[cfg(target_os = "linux")]
const TYPES: (&std::ffi::CStr, &std::ffi::CStr) = (c"X11EmbedWindowID", c"HWND");
#[cfg(target_os = "windows")]
const TYPES: (&std::ffi::CStr, &std::ffi::CStr) = (c"HWND", c"X11EmbedWindowID");

#[test]
fn view_embeds_resizes_and_tears_down_in_a_native_parent() {
    let Some(host) = HostWindow::open(1000, 700) else {
        println!("NOT RUN: no display available (set SG_REQUIRE_DISPLAY to make this a failure)");
        return;
    };
    // SAFETY: loads this repository's own freshly built VST3 module and
    // calls its documented entry points.
    let (lib, factory) = unsafe {
        let lib = libloading::Library::new(library_path()).expect("module must load");
        #[cfg(target_os = "linux")]
        {
            let entry: libloading::Symbol<unsafe extern "system" fn(*mut c_void) -> bool> = lib.get(b"ModuleEntry\0").unwrap();
            assert!(entry(std::ptr::null_mut()));
        }
        #[cfg(target_os = "windows")]
        {
            let entry: libloading::Symbol<unsafe extern "system" fn() -> bool> = lib.get(b"InitDll\0").unwrap();
            assert!(entry());
        }
        let get: libloading::Symbol<unsafe extern "system" fn() -> *mut IPluginFactory> = lib.get(b"GetPluginFactory\0").unwrap();
        let factory = ComPtr::from_raw(get()).expect("factory");
        (lib, factory)
    };
    let mut obj: *mut c_void = std::ptr::null_mut();
    // SAFETY: valid IDs and out-pointer; on success `obj` is an owned reference.
    let controller = unsafe {
        let iid = std::ptr::from_ref(&IEditController::IID).cast();
        assert_eq!(factory.createInstance(stargate_vst3::CONTROLLER_CID.as_ptr(), iid, &mut obj), kResultOk);
        ComPtr::from_raw(obj as *mut IEditController).unwrap()
    };
    let log = Arc::new(Mutex::new(Vec::new()));
    let handler = ComWrapper::new(Handler { log: log.clone() }).to_com_ptr::<IComponentHandler>().unwrap();
    let frame_obj = ComWrapper::new(Frame { timers: RefCell::new(Vec::new()), log: log.clone() });
    let frame = frame_obj.to_com_ptr::<IPlugFrame>().unwrap();
    // The host's UI loop: fire every registered timer.
    let pump = || {
        let timers: Vec<ComPtr<ITimerHandler>> = frame_obj.timers.borrow().clone();
        for t in timers {
            // SAFETY: valid timer handlers registered by the plugin.
            unsafe { t.onTimer() };
        }
    };

    // SAFETY: all calls follow the IPlugView contract with valid pointers.
    unsafe {
        assert_eq!(controller.initialize(std::ptr::null_mut()), kResultOk);
        assert_eq!(controller.setComponentHandler(handler.as_ptr()), kResultOk);
        assert!(controller.createView(c"not-an-editor".as_ptr()).is_null(), "only the editor view exists");

        // A scan creates and releases a view without attaching it: nothing
        // (window, GPU device, thread) may come of that.
        let threads_before = thread_count();
        for _ in 0..3 {
            let view = ComPtr::from_raw(controller.createView(c"editor".as_ptr())).expect("createView editor");
            drop(view);
        }
        assert_eq!(host.child_count(), 0);
        assert_eq!(thread_count(), threads_before, "createView without attached started threads");

        for round in 0..3 {
            let view = ComPtr::from_raw(controller.createView(c"editor".as_ptr())).expect("createView editor");
            assert_eq!(view.isPlatformTypeSupported(TYPES.0.as_ptr()), kResultTrue);
            assert_eq!(view.isPlatformTypeSupported(TYPES.1.as_ptr()), kResultFalse);
            assert_eq!(view.isPlatformTypeSupported(c"NSView".as_ptr()), kResultFalse);
            assert_eq!(view.setFrame(frame.as_ptr()), kResultOk);
            let mut rect = ViewRect { left: 0, top: 0, right: 0, bottom: 0 };
            assert_eq!(view.getSize(&mut rect), kResultOk);
            assert_eq!((rect.right - rect.left, rect.bottom - rect.top), (1000, 700), "initial size");
            assert_eq!(view.canResize(), kResultTrue);
            let mut small = ViewRect { left: 0, top: 0, right: 50, bottom: 50 };
            assert_eq!(view.checkSizeConstraint(&mut small), kResultOk);
            assert_eq!((small.right, small.bottom), (640, 420), "minimum size");

            // Wrong platform type or null parent: refused, nothing created.
            assert_ne!(view.attached(host.id() as *mut c_void, TYPES.1.as_ptr()), kResultOk);
            assert_ne!(view.attached(std::ptr::null_mut(), TYPES.0.as_ptr()), kResultOk);
            assert_eq!(host.child_count(), 0);

            assert_eq!(view.attached(host.id() as *mut c_void, TYPES.0.as_ptr()), kResultOk);
            if cfg!(target_os = "linux") {
                assert!(log.lock().unwrap().iter().any(|l| l == "registerTimer 30"), "the view did not use the host run loop");
            }
            assert_ne!(view.attached(host.id() as *mut c_void, TYPES.0.as_ptr()), kResultOk, "double attach must fail");
            let appeared = host.wait(WAIT, &pump, |h| h.child_visible() && h.child_size() == Some((1000, 700)));
            assert!(appeared, "round {round}: no visible 1000x700 child in the host window (size {:?})", host.child_size());
            // The child window shows the editor and the GPU viewport.
            let mut best = (0usize, 0.0f64, 0u64);
            let rendered = host.wait(WAIT, &pump, |h| {
                let Some(cap) = h.capture_child() else { return false };
                let (colours, lum) = cap.stats();
                let viewport = cap.region_sum(40, 80, 600, 600);
                let done = colours >= 40 && lum > 4.0 && viewport > 5_000;
                if done || colours > best.0 {
                    best = (colours, lum, viewport);
                    save(&cap, &format!("vst3-embedded-round{round}"));
                }
                done
            });
            assert!(rendered, "round {round}: no rendered viewport in the child window (colours, luminance, viewport) = {best:?}");

            host.resize(900, 700);
            let mut bigger = ViewRect { left: 0, top: 0, right: 900, bottom: 700 };
            assert_eq!(view.onSize(&mut bigger), kResultOk);
            assert!(
                host.wait(WAIT, &pump, |h| h.child_size() == Some((900, 700))),
                "round {round}: child did not follow onSize: {:?}",
                host.child_size()
            );
            assert_eq!(view.getSize(&mut rect), kResultOk);
            assert_eq!((rect.right, rect.bottom), (900, 700));

            host.wait(Duration::from_millis(300), &pump, |_| false);
            assert_eq!(view.removed(), kResultOk);
            if cfg!(target_os = "linux") {
                assert!(log.lock().unwrap().iter().any(|l| l == "unregisterTimer"), "the timer was not unregistered");
            }
            assert!(frame_obj.timers.borrow().is_empty());
            assert!(host.wait(WAIT, &pump, |h| h.child_count() == 0), "round {round}: child window survived removed()");
            assert_eq!(view.setFrame(std::ptr::null_mut()), kResultOk);
            drop(view);
            host.resize(1000, 700);
            log.lock().unwrap().clear();
            println!("SG-13 VST3 GUI round {round}: attached, rendered, resized to 900x700, removed");
        }

        // Releasing the view while attached closes the editor too.
        let view = ComPtr::from_raw(controller.createView(c"editor".as_ptr())).unwrap();
        assert_eq!(view.setFrame(frame.as_ptr()), kResultOk);
        assert_eq!(view.attached(host.id() as *mut c_void, TYPES.0.as_ptr()), kResultOk);
        assert!(host.wait(WAIT, &pump, |h| h.child_count() > 0));
        drop(view);
        assert!(host.wait(WAIT, &pump, |h| h.child_count() == 0), "child window survived the release of the view");
        println!("SG-13 VST3 GUI: view released while attached; child window removed");
        assert_eq!(controller.terminate(), kResultOk);
        std::thread::sleep(Duration::from_millis(200));
        if let (Some(before), Some(after)) = (threads_before, thread_count()) {
            println!("threads before {before}, after {after}");
            assert!(after <= before, "threads leaked: {before} before, {after} after");
        }
    }
    drop(controller);
    drop(factory);
    drop(lib);
}
