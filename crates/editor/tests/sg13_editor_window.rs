//! SG-13 (editor): the shared editor in a real native parent window with
//! the loopback port, observed through its live status: the GPU session
//! starts, the scene renderer draws frames into the viewport, the window
//! shows real pixels in the viewport region, and closing joins every thread.
#![cfg(any(target_os = "linux", target_os = "windows"))]

use sg_core::instance::InstanceShared;
use sg_editor::{EditorContext, EditorStatus, EditorWindow, HostHooks, LoopbackPort, ParentWindow};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

#[path = "../../../test-support/host_window.rs"]
mod host_window;
use host_window::HostWindow;

fn parent(host: &HostWindow) -> ParentWindow {
    if cfg!(target_os = "linux") {
        ParentWindow::X11(host.id() as u32)
    } else {
        ParentWindow::Win32(host.id() as isize)
    }
}

#[test]
fn viewport_renders_real_frames_in_an_embedded_window() {
    let Some(host) = HostWindow::open(1000, 700) else {
        println!("NOT RUN: no display available (set SG_REQUIRE_DISPLAY to make this a failure)");
        return;
    };
    let inst = InstanceShared::new();
    let status = Arc::new(EditorStatus::default());
    let ctx = EditorContext { inst: inst.clone(), port: Arc::new(LoopbackPort::new(inst.clone())), status: status.clone() };
    // Opened hidden and then shown, as hosts do (CLAP set_parent + show).
    let window = EditorWindow::open(parent(&host), (1000, 700), false, Some(1.0), ctx, HostHooks::default())
        .expect("editor window (needs a GPU adapter)");
    window.show().expect("show");
    let ok = host.wait(Duration::from_secs(20), || {}, |_| status.scene_frames.load(Ordering::Relaxed) >= 10 || !status.error().is_empty());
    println!("adapter: {}", status.adapter());
    println!(
        "scene frames {}, presented {}, error '{}'",
        status.scene_frames.load(Ordering::Relaxed),
        status.presented.load(Ordering::Relaxed),
        status.error()
    );
    assert!(ok && status.error().is_empty(), "the scene renderer did not draw: {}", status.error());
    assert!(inst.ring.is_active(), "the capture is on while the editor is open");
    let mut found = false;
    host.wait(
        Duration::from_secs(20),
        || {},
        |hst| {
            if let Some(cap) = hst.capture_child() {
                // Viewport region: left part under the toolbar.
                let mut sum = 0u64;
                for y in (80..600).step_by(8) {
                    for x in (40..600).step_by(8) {
                        let i = ((y * cap.width + x) * 4) as usize;
                        sum += cap.rgba[i] as u64 + cap.rgba[i + 1] as u64 + cap.rgba[i + 2] as u64;
                    }
                }
                found = sum > 5_000;
            }
            found
        },
    );
    assert!(found, "the viewport region of the window stays black");
    window.close();
    assert!(!inst.ring.is_active(), "closing the editor stops the capture");
    assert_eq!(status.state.load(Ordering::Acquire), 0, "the session was dropped (error: {})", status.error());
}
