//! Keeping the graphics stack loaded (Linux). Adapted from Event Horizon
//! (`crates/editor/src/window.rs`, same owner and licence).
//!
//! Creating a GPU device makes the system load graphics libraries (the
//! Vulkan loader and ICD, or EGL and a Mesa/vendor driver, or under WSL the
//! D3D12 translation layer). Several register per-thread destructors; when
//! the last device is dropped they may be unloaded while those destructors
//! are still registered, and the next thread exit in the host jumps into
//! unmapped memory. Every library that appeared while the editor created
//! its GPU device and drew its first frames is marked `RTLD_NODELETE`.
//! Only libraries the graphics stack pulled in are touched, not the host's.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

#[repr(C)]
struct DlPhdrInfo {
    addr: usize,
    name: *const c_char,
    // Further fields are not read.
}

extern "C" {
    fn dl_iterate_phdr(callback: unsafe extern "C" fn(*mut DlPhdrInfo, usize, *mut c_void) -> c_int, data: *mut c_void) -> c_int;
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
}

const RTLD_LAZY: c_int = 0x0001;
const RTLD_NOLOAD: c_int = 0x0004;
const RTLD_NODELETE: c_int = 0x1000;

unsafe extern "C" fn collect(info: *mut DlPhdrInfo, _size: usize, data: *mut c_void) -> c_int {
    // SAFETY: the loader passes a valid info record for the duration of
    // the callback, and `data` is the `Vec` handed to `dl_iterate_phdr`
    // by `loaded` below.
    unsafe {
        let names = &mut *(data as *mut Vec<CString>);
        let name = (*info).name;
        if !name.is_null() {
            let name = CStr::from_ptr(name);
            if !name.to_bytes().is_empty() {
                names.push(name.to_owned());
            }
        }
    }
    0
}

/// Paths of every shared object currently loaded.
pub fn loaded() -> Vec<CString> {
    let mut names: Vec<CString> = Vec::new();
    // SAFETY: `collect` only reads the records it is given and pushes
    // into `names`, which outlives the call.
    unsafe { dl_iterate_phdr(collect, (&mut names as *mut Vec<CString>).cast()) };
    names
}

/// Marks every library loaded since `before` as never-unloadable.
pub fn pin_new(before: &[CString]) {
    for name in loaded() {
        if !before.contains(&name) {
            // SAFETY: `RTLD_NOLOAD` never loads anything: it only adds
            // the `RTLD_NODELETE` flag (and one reference, deliberately
            // never released) to a library that is already loaded.
            unsafe { dlopen(name.as_ptr(), RTLD_LAZY | RTLD_NOLOAD | RTLD_NODELETE) };
        }
    }
}
