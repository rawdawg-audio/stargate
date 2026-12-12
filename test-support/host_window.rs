//! A minimal native "host window" for editor embedding tests: a visible
//! top-level window (X11 on Linux, Win32 on Windows), queries to observe
//! the plugin's child window inside it, and a capture of the pixels the
//! child window actually shows (to prove the GPU viewport draws).
//!
//! Adapted from Event Horizon's `test-support/host_window.rs` (same owner
//! and licence); the pixel capture is new.
#![allow(dead_code)]

use std::time::{Duration, Instant};

/// `true` when the environment demands a display (CI): a missing display is
/// then a failure instead of a skip.
pub fn display_required() -> bool {
    std::env::var_os("SG_REQUIRE_DISPLAY").is_some()
}

/// Captured pixels, RGBA8, top row first.
#[derive(Clone, Debug)]
pub struct Capture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Capture {
    /// Number of distinct colours among a grid of samples, and the mean
    /// luminance: a blank or uniformly cleared window has 1 colour.
    pub fn stats(&self) -> (usize, f64) {
        let mut colours = std::collections::HashSet::new();
        let mut lum = 0.0f64;
        let mut n = 0.0f64;
        let step = 7;
        for y in (0..self.height).step_by(step) {
            for x in (0..self.width).step_by(step) {
                let i = ((y * self.width + x) * 4) as usize;
                let p = &self.rgba[i..i + 4];
                colours.insert((p[0] / 4, p[1] / 4, p[2] / 4));
                lum += 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
                n += 1.0;
            }
        }
        (colours.len(), lum / n.max(1.0))
    }

    /// Sum of RGB over a sampled sub-rectangle (x0..x1, y0..y1): 0 means
    /// that region is black.
    pub fn region_sum(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> u64 {
        let mut sum = 0u64;
        for y in (y0..y1.min(self.height)).step_by(8) {
            for x in (x0..x1.min(self.width)).step_by(8) {
                let i = ((y * self.width + x) * 4) as usize;
                sum += self.rgba[i] as u64 + self.rgba[i + 1] as u64 + self.rgba[i + 2] as u64;
            }
        }
        sum
    }

    /// Writes a binary PPM (no extra dependency); converted to PNG for the
    /// evidence folder.
    pub fn write_ppm(&self, path: &std::path::Path) -> std::io::Result<()> {
        let mut out = format!("P6 {} {} 255\n", self.width, self.height).into_bytes();
        for c in self.rgba.as_chunks::<4>().0 {
            out.extend_from_slice(&c[..3]);
        }
        std::fs::write(path, out)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::Capture;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt, CreateWindowAux, EventMask, ImageFormat, MapState, WindowClass};
    use x11rb::rust_connection::RustConnection;

    pub struct HostWindow {
        conn: RustConnection,
        window: u32,
    }

    impl HostWindow {
        pub fn open(width: u16, height: u16) -> Option<HostWindow> {
            let (conn, screen_num) = match x11rb::connect(None) {
                Ok(c) => c,
                Err(e) => {
                    assert!(!super::display_required(), "SG_REQUIRE_DISPLAY is set but no X display is available: {e}");
                    return None;
                }
            };
            let screen = &conn.setup().roots[screen_num];
            let window = conn.generate_id().ok()?;
            let aux = CreateWindowAux::new()
                .background_pixel(screen.black_pixel)
                .event_mask(EventMask::STRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_NOTIFY);
            conn.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                screen.root,
                40,
                40,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &aux,
            )
            .ok()?;
            conn.map_window(window).ok()?;
            conn.flush().ok()?;
            Some(HostWindow { conn, window })
        }

        pub fn id(&self) -> usize {
            self.window as usize
        }

        fn children(&self) -> Vec<u32> {
            self.conn.query_tree(self.window).ok().and_then(|c| c.reply().ok()).map(|r| r.children).unwrap_or_default()
        }

        pub fn child_count(&self) -> usize {
            self.children().len()
        }

        pub fn child_size(&self) -> Option<(u32, u32)> {
            let child = *self.children().first()?;
            let g = self.conn.get_geometry(child).ok()?.reply().ok()?;
            Some((g.width as u32, g.height as u32))
        }

        pub fn child_visible(&self) -> bool {
            let Some(child) = self.children().first().copied() else { return false };
            self.conn
                .get_window_attributes(child)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|a| a.map_state == MapState::VIEWABLE)
                .unwrap_or(false)
        }

        /// The pixels of the child window as the X server has them.
        pub fn capture_child(&self) -> Option<Capture> {
            let child = *self.children().first()?;
            let g = self.conn.get_geometry(child).ok()?.reply().ok()?;
            let img = self.conn.get_image(ImageFormat::Z_PIXMAP, child, 0, 0, g.width, g.height, !0).ok()?.reply().ok()?;
            let (w, h) = (g.width as u32, g.height as u32);
            // 24/32-bit TrueColor: little-endian BGRX.
            if img.data.len() < (w * h * 4) as usize {
                return None;
            }
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for px in img.data.as_chunks::<4>().0.iter().take((w * h) as usize) {
                rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
            Some(Capture { width: w, height: h, rgba })
        }

        pub fn resize(&self, width: u16, height: u16) {
            let _ = self.conn.configure_window(self.window, &ConfigureWindowAux::new().width(width as u32).height(height as u32));
            let _ = self.conn.flush();
        }

        pub fn pump_os(&self) {
            let _ = self.conn.flush();
        }
    }

    impl Drop for HostWindow {
        fn drop(&mut self) {
            let _ = self.conn.destroy_window(self.window);
            let _ = self.conn.flush();
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::Capture;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetWindow, IsWindowVisible, PeekMessageW,
        RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage, GW_CHILD, GW_HWNDNEXT, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOZORDER, SW_SHOWNOACTIVATE, WNDCLASSW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
    };

    /// `PW_RENDERFULLCONTENT`: capture DirectX/Vulkan swap-chain content.
    const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = 2;

    pub struct HostWindow {
        hwnd: HWND,
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: forwarding the unchanged arguments of a window procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl HostWindow {
        pub fn open(width: u16, height: u16) -> Option<HostWindow> {
            let class = wide("StargateTestHost");
            let title = wide("Stargate embedding test");
            // SAFETY: standard window class registration and window creation
            // with valid, NUL-terminated strings that outlive the calls.
            let hwnd = unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    title.as_ptr(),
                    WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                    60,
                    60,
                    width as i32 + 16,
                    height as i32 + 39,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    assert!(!super::display_required(), "SG_REQUIRE_DISPLAY is set but no window could be created");
                    return None;
                }
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                hwnd
            };
            Some(HostWindow { hwnd })
        }

        pub fn id(&self) -> usize {
            self.hwnd as usize
        }

        fn first_child(&self) -> HWND {
            // SAFETY: `hwnd` is a live window owned by this object.
            unsafe { GetWindow(self.hwnd, GW_CHILD) }
        }

        pub fn child_count(&self) -> usize {
            let mut n = 0;
            let mut c = self.first_child();
            while !c.is_null() {
                n += 1;
                // SAFETY: `c` is a live child window handle just returned by the system.
                c = unsafe { GetWindow(c, GW_HWNDNEXT) };
            }
            n
        }

        pub fn child_size(&self) -> Option<(u32, u32)> {
            let c = self.first_child();
            if c.is_null() {
                return None;
            }
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            // SAFETY: valid window handle and a valid out-pointer.
            if unsafe { GetClientRect(c, &mut r) } == 0 {
                return None;
            }
            Some(((r.right - r.left) as u32, (r.bottom - r.top) as u32))
        }

        pub fn child_visible(&self) -> bool {
            let c = self.first_child();
            // SAFETY: valid window handle.
            !c.is_null() && unsafe { IsWindowVisible(c) } != 0
        }

        /// The pixels of the child window, including GPU swap-chain content.
        pub fn capture_child(&self) -> Option<Capture> {
            let c = self.first_child();
            let (w, h) = self.child_size()?;
            if c.is_null() || w == 0 || h == 0 {
                return None;
            }
            // SAFETY: GDI calls on a live window with objects created and
            // released here; the DIB buffer is sized for w×h×4 bytes.
            unsafe {
                let screen = GetDC(std::ptr::null_mut());
                let dc = CreateCompatibleDC(screen);
                let bmp = CreateCompatibleBitmap(screen, w as i32, h as i32);
                let old = SelectObject(dc, bmp);
                let ok = PrintWindow(c, dc, PW_RENDERFULLCONTENT) != 0;
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: 0,
                    ..std::mem::zeroed()
                };
                let mut bgra = vec![0u8; (w * h * 4) as usize];
                let lines = GetDIBits(dc, bmp, 0, h, bgra.as_mut_ptr() as *mut c_void, &mut info, DIB_RGB_COLORS);
                SelectObject(dc, old);
                DeleteObject(bmp);
                DeleteDC(dc);
                ReleaseDC(std::ptr::null_mut(), screen);
                if !ok || lines == 0 {
                    return None;
                }
                let mut rgba = Vec::with_capacity(bgra.len());
                for px in bgra.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
                Some(Capture { width: w, height: h, rgba })
            }
        }

        pub fn resize(&self, width: u16, height: u16) {
            // SAFETY: valid window handle; no pointers involved.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    width as i32 + 16,
                    height as i32 + 39,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
        }

        /// The host's message loop: the embedded editor is driven by it.
        pub fn pump_os(&self) {
            // SAFETY: standard message pump on the thread that owns the windows.
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    impl Drop for HostWindow {
        fn drop(&mut self) {
            // SAFETY: destroying the window this object created.
            unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

pub use imp::HostWindow;

impl HostWindow {
    /// Runs `pump` (the host's servicing of the plugin) and the OS message
    /// handling until `done` holds or the timeout expires.
    pub fn wait(&self, timeout: Duration, mut pump: impl FnMut(), mut done: impl FnMut(&HostWindow) -> bool) -> bool {
        let start = Instant::now();
        loop {
            pump();
            self.pump_os();
            if done(self) {
                return true;
            }
            if start.elapsed() > timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}
