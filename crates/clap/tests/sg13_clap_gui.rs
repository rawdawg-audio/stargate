//! SG-13 (CLAP): the editor embedded in a real native parent window (X11
//! on Linux, an `HWND` on Windows), loaded through the built library's
//! `clap_entry`: API negotiation, create, parent, show, **actual GPU
//! pixels in the child window**, resize, hide/show, destroy, repeated
//! open/close, no leaked threads.
//!
//! Needs a display and a GPU adapter (hardware or software). Without a
//! display the test reports NOT RUN; with `SG_REQUIRE_DISPLAY` set that is
//! a failure. `SG_EVIDENCE_DIR=<dir>` saves the captured child-window
//! pixels as PPM.
#![allow(clippy::unnecessary_mut_passed)]
#![cfg(any(target_os = "linux", target_os = "windows"))]

use clack_extensions::gui::{GuiApiType, GuiConfiguration, GuiSize, HostGui, HostGuiImpl, PluginGui, Window};
use clack_host::prelude::*;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[path = "../../../test-support/host_window.rs"]
mod host_window;
use host_window::HostWindow;

#[cfg(target_os = "linux")]
const NATIVE: (GuiApiType<'static>, GuiApiType<'static>) = (GuiApiType::X11, GuiApiType::WIN32);
#[cfg(target_os = "windows")]
const NATIVE: (GuiApiType<'static>, GuiApiType<'static>) = (GuiApiType::WIN32, GuiApiType::X11);

fn parent_of(host: &HostWindow) -> Window<'static, '_> {
    #[cfg(target_os = "linux")]
    {
        Window::from_x11_handle(host.id() as _)
    }
    #[cfg(target_os = "windows")]
    {
        Window::from_generic_ptr(GuiApiType::WIN32, host.id() as *mut std::ffi::c_void)
    }
}

#[derive(Default)]
struct Counters {
    callbacks: AtomicU32,
    resize_requests: AtomicU32,
}

struct Shared(Arc<Counters>);

impl<'a> SharedHandler<'a> for Shared {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {
        self.0.callbacks.fetch_add(1, Ordering::Relaxed);
    }
}

impl HostGuiImpl for Shared {
    fn resize_hints_changed(&self) {}
    fn request_resize(&self, _new_size: GuiSize) -> Result<(), HostError> {
        self.0.resize_requests.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn request_show(&self) -> Result<(), HostError> {
        Ok(())
    }
    fn request_hide(&self) -> Result<(), HostError> {
        Ok(())
    }
    fn closed(&self, _was_destroyed: bool) {}
}

struct Main;
impl<'a> MainThreadHandler<'a> for Main {}

struct GuiHost;

impl HostHandlers for GuiHost {
    type Shared<'a> = Shared;
    type MainThread<'a> = Main;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &Self::Shared<'_>) {
        builder.register::<HostGui>();
    }
}

fn library_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let path = exe.parent().unwrap().join(if cfg!(windows) { "stargate_clap.dll" } else { "libstargate_clap.so" });
    assert!(path.is_file(), "plugin library not found at {}", path.display());
    path
}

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

const WAIT: Duration = Duration::from_secs(20);

fn save(cap: &host_window::Capture, name: &str) {
    if let Some(dir) = std::env::var_os("SG_EVIDENCE_DIR") {
        let dir = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        let _ = cap.write_ppm(&dir.join(format!("{name}.ppm")));
    }
}

#[test]
fn editor_embeds_renders_resizes_and_tears_down_in_a_native_parent() {
    let Some(host) = HostWindow::open(1000, 700) else {
        println!("NOT RUN: no display available (set SG_REQUIRE_DISPLAY to make this a failure)");
        return;
    };
    // SAFETY: loads this repository's own freshly built CLAP library.
    let entry = unsafe { PluginEntry::load(library_path()) }.expect("clap_entry");
    let counters = Arc::new(Counters::default());
    let info = HostInfo::new("sg-gui-test", "stargate", "https://example.invalid", "0").unwrap();
    let id = CString::new(sg_core::CLAP_ID).unwrap();
    let c = counters.clone();
    let mut plugin = PluginInstance::<GuiHost>::new(move |_| Shared(c), |_| Main, &entry, &id, &info).expect("create plugin");
    let threads_before = thread_count();

    let gui = plugin.plugin_handle().get_extension::<PluginGui>().expect("gui extension");
    let native = GuiConfiguration { api_type: NATIVE.0, is_floating: false };
    {
        let mut h = plugin.plugin_handle();
        assert!(gui.is_api_supported(&mut h, native));
        assert!(!gui.is_api_supported(&mut h, GuiConfiguration { api_type: NATIVE.0, is_floating: true }));
        assert!(!gui.is_api_supported(&mut h, GuiConfiguration { api_type: GuiApiType::WAYLAND, is_floating: false }));
        assert!(!gui.is_api_supported(&mut h, GuiConfiguration { api_type: NATIVE.1, is_floating: false }));
        assert_eq!(gui.get_preferred_api(&mut h).map(|c| (c.api_type, c.is_floating)), Some((NATIVE.0, false)));
        assert!(gui.get_size(&mut h).is_none());
        assert!(gui.show(&mut h).is_err());
    }

    let pump = |plugin: &mut PluginInstance<GuiHost>, counters: &Counters| {
        if counters.callbacks.swap(0, Ordering::Relaxed) > 0 {
            plugin.call_on_main_thread_callback();
        }
    };

    for round in 0..3 {
        let mut h = plugin.plugin_handle();
        gui.create(&mut h, native).expect("gui.create");
        assert!(gui.create(&mut h, native).is_err(), "double create must fail");
        gui.set_scale(&mut h, 1.0).expect("set_scale");
        assert_eq!(gui.get_size(&mut h), Some(GuiSize { width: 1000, height: 700 }), "initial size");
        assert!(gui.can_resize(&mut h));
        assert_eq!(gui.adjust_size(&mut h, GuiSize { width: 100, height: 100 }), Some(GuiSize { width: 640, height: 420 }), "minimum size");
        // SAFETY: the host window outlives the plugin's use of it (destroyed after gui.destroy).
        unsafe { gui.set_parent(&mut h, parent_of(&host)) }.expect("set_parent (needs a GPU adapter)");
        // A host may show the window at once, or do other work first; it may
        // also resize the window while it is still hidden.
        if round > 0 {
            host.wait(Duration::from_millis(300), || pump(&mut plugin, &counters), |_| false);
        }
        if round > 1 {
            for (width, height) in [(900, 650), (1000, 700)] {
                gui.set_size(&mut plugin.plugin_handle(), GuiSize { width, height }).expect("set_size while hidden");
                host.wait(Duration::from_millis(100), || pump(&mut plugin, &counters), |_| false);
            }
        }
        let mut h = plugin.plugin_handle();
        gui.show(&mut h).expect("show");

        let appeared = host.wait(WAIT, || pump(&mut plugin, &counters), |hst| hst.child_visible() && hst.child_size() == Some((1000, 700)));
        assert!(appeared, "round {round}: no visible 1000×700 child window (children: {})", host.child_count());

        // The child window shows real rendered content: the editor's panels
        // and the GPU viewport, not a blank or uniformly cleared window.
        let mut best = (0usize, 0.0f64);
        let rendered = host.wait(
            WAIT,
            || pump(&mut plugin, &counters),
            |hst| {
                if let Some(cap) = hst.capture_child() {
                    let s = cap.stats();
                    // The GPU viewport (left of the control panel, under the
                    // toolbar) must show the scene, not only the egui panels.
                    let viewport = cap.region_sum(40, 80, 600, 600);
                    let done = s.0 >= 40 && s.1 > 4.0 && viewport > 5_000;
                    if done || s.0 > best.0 {
                        best = s;
                        save(&cap, &format!("clap-embedded-round{round}"));
                    }
                    done
                } else {
                    false
                }
            },
        );
        assert!(rendered, "round {round}: the child window shows no rendered content (distinct colours, mean luminance) = {best:?}");

        // Host-driven resize: the window follows and keeps rendering.
        host.resize(800, 600);
        let mut h = plugin.plugin_handle();
        gui.set_size(&mut h, GuiSize { width: 800, height: 600 }).expect("set_size");
        assert!(
            host.wait(WAIT, || pump(&mut plugin, &counters), |hst| hst.child_size() == Some((800, 600))),
            "round {round}: resize not applied"
        );
        assert!(
            host.wait(
                WAIT,
                || pump(&mut plugin, &counters),
                |hst| hst.capture_child().is_some_and(|c| c.width == 800 && c.stats().0 >= 40)
            ),
            "round {round}: no rendered content after resize"
        );
        let mut h = plugin.plugin_handle();
        assert!(gui.set_size(&mut h, GuiSize { width: 100, height: 100 }).is_err(), "below the minimum is refused");

        // Hide and show again.
        gui.hide(&mut h).expect("hide");
        assert!(host.wait(WAIT, || pump(&mut plugin, &counters), |hst| !hst.child_visible()), "round {round}: hide had no effect");
        let mut h = plugin.plugin_handle();
        gui.show(&mut h).expect("show again");
        assert!(host.wait(WAIT, || pump(&mut plugin, &counters), |hst| hst.child_visible()), "round {round}: show had no effect");

        let mut h = plugin.plugin_handle();
        gui.destroy(&mut h);
        assert!(
            host.wait(WAIT, || pump(&mut plugin, &counters), |hst| hst.child_count() == 0),
            "round {round}: child window not destroyed"
        );
        host.resize(1000, 700);
    }

    // Every thread the editor started (window, analysis) is gone.
    std::thread::sleep(Duration::from_millis(200));
    if let (Some(before), Some(after)) = (threads_before, thread_count()) {
        println!("threads before {before}, after three open/close rounds {after}");
        #[cfg(target_os = "linux")]
        for t in std::fs::read_dir("/proc/self/task").unwrap().flatten() {
            let comm = std::fs::read_to_string(t.path().join("comm")).unwrap_or_default();
            println!("  thread {:?}: {}", t.file_name(), comm.trim());
        }
        assert!(after <= before + 2, "threads leaked: {before} before, {after} after (graphics drivers may keep at most a small pool)");
    }
    drop(plugin);
}
