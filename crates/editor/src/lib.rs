//! Stargate's native editor: a wgpu viewport and egui controls in a child
//! window of the host (baseview), the per-view GPU session and the analysis
//! worker's lifecycle.
//!
//! Nothing is created at scan, init or activation: an [`EditorWindow`] (and
//! with it the GPU device and the worker) exists only while the host shows
//! the editor.

pub mod input;
#[cfg(target_os = "linux")]
mod pin;
pub mod port;
pub mod session;
pub mod ui;
pub mod window;

pub use port::{EditorContext, EditorStatus, Gesture, HostPort, LoopbackPort};
pub use window::{default_size, EditorWindow, HostHooks, ParentWindow};

/// Initial editor size in logical pixels (TDD §8: ~1000×700).
pub const INITIAL_SIZE: (u32, u32) = (1000, 700);
/// Minimum size in logical pixels (TDD §8: ~640×420).
pub const MIN_SIZE: (u32, u32) = (640, 420);
/// Maximum size in logical pixels.
pub const MAX_SIZE: (u32, u32) = (3840, 2160);
