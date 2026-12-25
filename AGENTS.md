# Stargate — instructions for coding agents

The single source of instructions for AI coding agents (Claude Code reads it through `CLAUDE.md`). Human
contributors: `CONTRIBUTING.md`.

## Product identity

- **Stargate**: a transparent CLAP/VST3 stereo audio effect whose editor renders 13 mathematically defined,
  audio-reactive geometry engines on the GPU. Windows x64 and Ubuntu x86_64.
- Repository `rawdawg-audio/stargate`; packages `stargate-<version>-<linux|windows>-x86_64`; plugin files
  `Stargate.clap`, `Stargate.vst3`; presets `.stargatepreset`.
- Stable identities (ADR 0001; changing one breaks saved sessions): CLAP ID `com.leo-aa88.stargate`, the VST3 class IDs
  in `crates/vst3`, vendor `leo-aa88`, parameter IDs 1–24 and keys in `crates/core/src/params.rs`, engine IDs 0–12 in
  `crates/core/src/scenes.rs`, state `stargate-state` v1. Vendor, CLAP ID and licence expression are the owner's to
  confirm; do not change them, `LICENSE` or the publisher identity on your own.

## Boundaries

- Event Horizon, Mandelbrot and rawDAWg are references, never dependencies. Never change, build in place, or commit
  to them; run rawDAWg only with `HOME`/`XDG_CONFIG_HOME` in a scratch directory. No host-specific code paths: host
  defects go to `docs/verification/rawdawg-host-findings.md`.

## Where things are

| Path | What |
|---|---|
| `Stargate-TDD.md` | The contract (SG-01 … SG-16). **Authoritative; do not rewrite it to fit the code.** |
| `PROGRESS.md` | State, last gate run, open gates, owner decisions, next action. Read it first. |
| `docs/IMPLEMENTATION_PLAN.md`, `docs/adr/` | Slices; decisions (scope/identities, RT and GUI, geometry, render budget) |
| `docs/GEOMETRY.md`, `docs/RENDERING.md`, `docs/USER_GUIDE.md` | Engine mathematics and approximations; renderer; user help |
| `docs/verification/` | Evidence: `acceptance.md` (one row per SG gate), hosts/validators, rawDAWg, bench, mutation, visual manifest, `logs/`, `screenshots/` |
| `crates/core` (`sg_core`) | params, scenes catalogue, exact copy + capture tap, capture ring, analyzer, worker, modulation, simulation, state/presets, offline scheduler, `InstanceShared`. `#![forbid(unsafe_code)]`, no GPU/window deps |
| `crates/geometry` (`sg_geometry`) | CPU reference math, engine state/camera, uniform layout, WGSL kernels (`shaders/`) |
| `crates/render` (`sg_render`) | wgpu device/adapter, engine pipelines, HDR post, readback, `validate_wgsl` |
| `crates/editor` (`sg_editor`) | baseview window + wgpu surface + egui UI, session (GPU, worker, simulation), `HostPort` |
| `crates/clap`, `crates/vst3` | thin format adapters |
| `xtask`, `test-support`, `scripts/` | tools (fixture, render, visual-smoke, gpu-smoke, bench, soak, package, install, abi-smoke), test host window, mutation check |

## Engineering rules

Audio path (`process` in both adapters and everything it calls):

- Output = input bit for bit (`copy_from_slice`, or the in-place buffer untouched). Never sanitize, scale, clip,
  flush denormals or mix the output. Sanitizing happens on the analysis copy only.
- No allocation/free, locks, waiting, I/O, formatting/logging, FFT, GPU or UI calls, thread operations or panics.
  Only atomics and the lock-free capture push. Capture only while a view is open and not bypassed.
- Latency 0, tail 0.

One implementation: parameters, state and presets exist once in `crates/core`; the shader of an engine exists once
in `crates/geometry/shaders`; production, headless renderer and tests use the same code. Every `unsafe` block has a
`SAFETY:` comment (`undocumented_unsafe_blocks` is denied).

Geometry: real mathematics only (ADR 0003). Never label a screen warp as curvature, never route a missing engine to
another one, never ship a control with no effect (disable it with the reason instead). Every shader loop is bounded.

## Checks (run before every commit)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-gnu -- -D warnings
cargo test --workspace --locked          # GUI/GPU tests need a display and an adapter; on WSL: LIBGL_ALWAYS_SOFTWARE=1
cargo build --workspace --release --locked
```

With `SG_REQUIRE_DISPLAY=1` / `SG_REQUIRE_GPU=1` (CI) a missing display/adapter fails the tests instead of printing
`NOT RUN`. Never turn that into a pass.

## Tests and evidence

- Tests use the real code: built plugin libraries loaded through `clap_entry` / `GetPluginFactory`, real native
  windows with pixel capture, the production WGSL on a real adapter. No mocks presented as features.
- Mutation-check new tests (`scripts/mutation_check.py`): break the behaviour, see the targeted test fail, restore.
- Never fabricate evidence. What cannot run here (real DAWs, native Ubuntu GPU, MSVC Windows, validators, listening
  and viewing by a person) is `NOT RUN`/`BLOCKED` in `PROGRESS.md` and `docs/verification/acceptance.md` with the
  command that would run it.

## Git and safety

- Local commits only unless the owner asks to push. Never push tags, run the release workflow for real, publish,
  sign, or install anything system-wide. Do not rewrite history.
- Commit summary = what changed; body = why; add the attribution trailer the tool requires.

## Known pitfalls

- **WSL (development machine)**: WSLg, no Vulkan loader, no sound card. wgpu uses GL there (Mesa D3D12 → Intel UHD, GL
  4.1, no compute) or llvmpipe. The D3D12 GL driver leaves threads behind per device: run GUI tests with
  `LIBGL_ALWAYS_SOFTWARE=1`. Windows test executables cross-built for `x86_64-pc-windows-gnu` run natively through
  WSL interop (real DX12/Vulkan on the host GPU); this is not an MSVC build.
- **Windows backend**: DX12 first. NVIDIA's Vulkan swap chain in a child window is not captured by `PrintWindow`.
- **egui texture deltas** must be applied every frame even when the surface is skipped (epaint asserts on drop).
- **baseview**: `WindowHandler` methods take `&self` (interior mutability); a fixed timer drives frames because a
  chain of redraw requests dies when the window is created hidden. On X11, never request a redraw before the first
  `draw`: baseview 0.4.2 loses the answer while the window is unmapped and never draws (`Handler::request_redraw`).
- **Stale plugin binaries**: ABI/GUI tests load the library next to the test executable (`target/<profile>/deps/`).
- `rustfmt.toml` sets width 140.
