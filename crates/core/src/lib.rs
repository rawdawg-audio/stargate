//! Stargate core: everything that is independent of plugin formats, windows
//! and the GPU.
//!
//! * [`params`]: the one parameter schema (IDs, keys, ranges, text).
//! * [`scenes`]: the 13 geometry engines, their variants and which controls
//!   and modulation destinations each one gives meaning to.
//! * [`audio`]: the exact passthrough copy and the real-time capture tap.
//! * [`capture`]: the bounded, timestamped single-producer single-consumer
//!   stereo ring between the audio thread and the analysis worker.
//! * [`analysis`]: the feature analyzer (FFT, bands, centroid, entropy,
//!   flux/onset, pitch, stereo) and [`worker`], the thread that runs it.
//! * [`modulation`] and [`sim`]: the modulation matrix and the visual
//!   simulation clock that turn features and parameters into what the
//!   renderer draws.
//! * [`state`] and [`presets`]: the canonical state/preset documents and the
//!   16 factory presets.
//! * [`rt`]: lock-free transport between threads.
//! * [`offline`]: the rational frame scheduler of the headless renderer.
#![forbid(unsafe_code)]

pub mod analysis;
pub mod audio;
pub mod capture;
pub mod instance;
pub mod library;
pub mod modulation;
pub mod offline;
pub mod params;
pub mod presets;
pub mod rt;
pub mod scenes;
pub mod sim;
pub mod state;
pub mod worker;

/// Product name shown to hosts and users.
pub const PRODUCT_NAME: &str = "Stargate";
/// Vendor string (ADR 0001; same as the sibling plugins, owner to confirm).
pub const VENDOR: &str = "leo-aa88";
/// CLAP plugin ID. Immutable once released (ADR 0001).
pub const CLAP_ID: &str = "com.leo-aa88.stargate";
/// Project URL.
pub const URL: &str = "https://github.com/rawdawg-audio/stargate";
/// Plugin version reported to hosts: the workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// One-line description for hosts.
pub const DESCRIPTION: &str = "Audio-reactive impossible geometry: a transparent stereo effect with a GPU visual editor";
