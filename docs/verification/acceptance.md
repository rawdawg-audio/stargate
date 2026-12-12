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
| SG-01 | Packaged CLAP/VST3 load; identity, ports, params, bypass, latency 0, tail 0; bit-exact audio in every configuration | Through the built libraries' real entry points: `crates/clap/tests/sg01_clap_abi.rs` (identity distinct from siblings, ports, 24 params with one bypass, latency 0, tail 0, `ContinueIfNotQuiet`; impulse/sine/antiphase/random bit patterns incl. NaN payloads, ±0, ±inf, subnormals at block schedules 1/17/64/128/256/1024/irregular × 44.1/48/96/192 kHz with 400 hostile automation events incl. bypass toggles and non-finite values: output bits = input bits; unsupported rates refused) and `crates/vst3/tests/sg01_vst3_abi.rs` (same matrix with separate **and in-place** buffers; mono/64-bit refused; silence flags mirrored; class IDs in both byte layouts). Pending: the *packaged* binaries (`cargo xtask abi-smoke`), "GUI failure" and "no GPU" variants | `cargo test -p stargate-clap --test sg01_clap_abi`; `cargo test -p stargate-vst3 --test sg01_vst3_abi`; W: the cross-built `sg01_*_abi-*.exe` | L, W | PARTIAL |
| SG-02 | RT guard, saturation, block sizes, rates, isolation, lifecycle | Counting allocator around `process`/`reset` through the in-process CLAP entry (`processing_through_the_abi_does_not_allocate`, 200 blocks × 32 hostile events) and the VST3 processor COM interface with capture on (`processing_does_not_allocate_and_capture_follows_the_editor_and_bypass`: zero heap operations; capture only while a view is open; bypass stops it; an undrained ring drops and counts new frames, audio bit-exact); instance isolation (`instances_are_isolated`); ring unit tests. Pending: worker saturation with gap reset, static audit, throughput benchmark | as SG-01 | L, W | PARTIAL |
| SG-03 | Calibrated analyzer | pending (Slice B) | | | NOT RUN |
| SG-04 | Modulation and smoothing | `modulation::tests::*` (curves, validation); step-response tests pending | `cargo test -p stargate-core` | L | PARTIAL |
| SG-05 | Fractal engines | pending (Slice C) | | | NOT RUN |
| SG-06 | Hyperbolic and spherical geometry | pending (Slice D) | | | NOT RUN |
| SG-07 | 4D, Möbius/Klein, portals | pending (Slices D/E) | | | NOT RUN |
| SG-08 | Attractors, minimal surfaces, quasicrystal, lensing | pending (Slice E) | | | NOT RUN |
| SG-09 | Every scene/variant/preset renders distinct, reactive imagery | pending | | | NOT RUN |
| SG-10 | Headless determinism and manifest | `offline::tests::*` (rational boundaries, event order); renderer tool pending | `cargo test -p stargate-core` | L | PARTIAL |
| SG-11 | GPU robustness | pending | | | NOT RUN |
| SG-12 | State and presets | core `state::tests::*`, `presets::tests::*`; CLAP `state_roundtrips_between_instances_and_bad_documents_are_rejected_atomically` (wrong plugin/version/type, truncated, oversize, not JSON: rejected, state unchanged; host told to rescan); VST3 `state_roundtrips_through_both_streams_and_bad_documents_are_rejected` (component and controller streams hold the same document). Pending: preset files import/export, host save/reopen in a DAW, gestures/dirty with the editor | as SG-01 | L, W | PARTIAL |
| SG-13 | Real native editor | CLAP `crates/clap/tests/sg13_clap_gui.rs` and VST3 `crates/vst3/tests/sg13_vst3_gui.rs`: built library loaded through its entry point, X11 / HWND parent, child-window pixels show the egui panels **and** the GPU viewport, resize, hide/show (CLAP), `removed` and release-while-attached (VST3), 3 open/close rounds, a VST3 view created and released without `attached` (rawDAWg's scan) creates no window/thread, thread count back to baseline (L, llvmpipe); `crates/editor/tests/sg13_editor_window.rs` (session status: scene frames, capture on while open, off after close). Pending: control-by-control effects, keyboard/focus, presentation window, real DAW | `LIBGL_ALWAYS_SOFTWARE=1 SG_REQUIRE_DISPLAY=1 cargo test -p stargate-clap -p stargate-vst3 -p stargate-editor`; W: cross-built `sg13_*-*.exe` run natively (default DX12 on RTX 3050; `SG_SOFTWARE=1` WARP) | L, W | PARTIAL |
| SG-14 | Runtime budget | pending | | | NOT RUN |
| SG-15 | rawDAWg journey and independent hosts/validators | source reading only: [rawdawg-host-findings.md](rawdawg-host-findings.md) | | | NOT RUN |
| SG-16 | Distribution | pending | | | NOT RUN |
