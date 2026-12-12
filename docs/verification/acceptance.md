# Acceptance matrix (SG-01 … SG-16)

One row per gate of [Stargate-TDD.md §9](../../Stargate-TDD.md). Status words: **PASS** (exercised by the command shown,
on the environment shown), **PARTIAL** (some required evidence exists, the rest is listed), **FAIL**, **BLOCKED** (cannot
run here; reason), **NOT RUN** (could run, has not yet). Nothing is PASS without a command that was run.

Environments used:

* **L** — WSL2 Ubuntu 22.04 on Windows 11 build 26300, 16 threads, 39 GiB RAM; WSLg (X11 via XWayland, `DISPLAY=:0`);
  wgpu GL backend on Mesa 23.2.1 llvmpipe (`LIBGL_ALWAYS_SOFTWARE=1`) or Mesa D3D12 (Intel UHD); no Vulkan loader; no
  sound card. Rust 1.99.0.
* **W** — the same machine's native Windows 11 (build 26300), test executables cross-built for `x86_64-pc-windows-gnu`
  and run through WSL interop: NVIDIA GeForce RTX 3050 Laptop (driver 572.83) on DX12/Vulkan, Intel UHD, WARP. Not an
  MSVC build.

| Gate | Requirement (short) | Evidence (test / procedure) | Command | Env | Status |
|---|---|---|---|---|---|
| SG-01 | Packaged CLAP/VST3 load; identity, ports, params, bypass, latency 0, tail 0; bit-exact audio in every configuration | core: `audio::tests::copy_preserves_every_bit_pattern`; ABI tests through the real entry points: pending (Slice A) | `cargo test -p stargate-core` | L | PARTIAL |
| SG-02 | RT guard, saturation, block sizes, rates, isolation, lifecycle | `capture::tests::full_ring_drops_new_samples_and_counts_them`; allocation-guard and adapter tests pending | `cargo test -p stargate-core` | L | PARTIAL |
| SG-03 | Calibrated analyzer | pending (Slice B) | | | NOT RUN |
| SG-04 | Modulation and smoothing | `modulation::tests::*` (curves, validation); step-response tests pending | `cargo test -p stargate-core` | L | PARTIAL |
| SG-05 | Fractal engines | pending (Slice C) | | | NOT RUN |
| SG-06 | Hyperbolic and spherical geometry | pending (Slice D) | | | NOT RUN |
| SG-07 | 4D, Möbius/Klein, portals | pending (Slices D/E) | | | NOT RUN |
| SG-08 | Attractors, minimal surfaces, quasicrystal, lensing | pending (Slice E) | | | NOT RUN |
| SG-09 | Every scene/variant/preset renders distinct, reactive imagery | pending | | | NOT RUN |
| SG-10 | Headless determinism and manifest | `offline::tests::*` (rational boundaries, event order); renderer tool pending | `cargo test -p stargate-core` | L | PARTIAL |
| SG-11 | GPU robustness | pending | | | NOT RUN |
| SG-12 | State and presets | `state::tests::*`, `presets::tests::*` (core only); both formats pending | `cargo test -p stargate-core` | L | PARTIAL |
| SG-13 | Real native editor | CLAP: `crates/clap/tests/sg13_clap_gui.rs` (library loaded through `clap_entry`, X11/HWND parent, child-window pixels show the GPU viewport, resize, hide/show, 3 open/close rounds, thread count back to baseline on L); editor: `crates/editor/tests/sg13_editor_window.rs`. VST3 pending | `LIBGL_ALWAYS_SOFTWARE=1 SG_REQUIRE_DISPLAY=1 cargo test -p stargate-clap --test sg13_clap_gui`; W: the cross-built `sg13_clap_gui-*.exe` run natively (default: DX12 RTX 3050; `SG_SOFTWARE=1`: WARP) | L, W | PARTIAL |
| SG-14 | Runtime budget | pending | | | NOT RUN |
| SG-15 | rawDAWg journey and independent hosts/validators | source reading only: [rawdawg-host-findings.md](rawdawg-host-findings.md) | | | NOT RUN |
| SG-16 | Distribution | pending | | | NOT RUN |
