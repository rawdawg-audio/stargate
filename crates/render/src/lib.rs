//! Stargate's GPU renderer (wgpu). No code here runs on the audio thread.
//!
//! * [`gpu`]: adapter and device creation with downlevel limits, error
//!   capture instead of panics, device-loss detection.
//! * [`renderer`]: per-engine pipelines from the geometry crate's WGSL,
//!   bounded HDR targets, feedback/bloom/tone mapping, readback.
//! * [`validate_wgsl`]: strict front-end validation of a WGSL source with
//!   the same naga that wgpu uses (no GPU needed).

pub mod gpu;
pub mod offline;
pub mod renderer;

pub use gpu::{AdapterRequest, AdapterSummary, GpuContext, GpuError};
pub use renderer::{FrameInfo, Renderer, OUTPUT_FORMAT};

/// Parses and validates WGSL with naga (all capabilities wgpu's downlevel
/// profile allows). Returns the module's error text on failure.
pub fn validate_wgsl(source: &str) -> Result<wgpu::naga::Module, String> {
    use wgpu::naga;
    let module = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    let mut v = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty());
    v.validate(&module).map_err(|e| e.emit_to_string(source))?;
    Ok(module)
}
