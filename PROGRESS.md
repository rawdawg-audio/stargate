# Stargate — progress and evidence log

Branch `main` (local commits only; nothing pushed). Last updated 2026-12-12.
Contract: [Stargate-TDD.md](Stargate-TDD.md). Plan: [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md).
Decisions: [docs/adr/](docs/adr/). Gates: [docs/verification/acceptance.md](docs/verification/acceptance.md).

Status words: **DONE** (implemented and verified by the command shown), **PARTIAL**, **BLOCKED**, **NOT RUN**.

## Slices

| Slice | State | Evidence |
|---|---|---|
| A — workspace, core, GPU feasibility | DONE for what this machine can show: core, geometry (Slit Gate), render, editor, CLAP and VST3 adapters; embedded GPU editor through both real entry points on Linux (X11/XWayland, llvmpipe and Mesa D3D12) and native Windows 11 (DX12 NVIDIA, WARP); bit-exact ABI audio tests, no-allocation tests | `sg01_clap_abi` (8), `sg01_vst3_abi` (7), `sg13_clap_gui`, `sg13_vst3_gui`, `sg13_editor_window`; Windows: the same executables cross-built and run natively |
| B — analysis, simulation, Slit Gate, headless renderer | DONE: calibrated analyzer, worker (saturation, stall/gap recovery, teardown), modulation matrix and simulation step responses, fixture synthesizer, `cargo xtask render` (WAV → PNG frames + `manifest.json`), still/visual-smoke/gpu-smoke tools | `sg02_worker` (4), `sg03_analyzer` (12), `sg04_modulation` (12), `sg10_offline` (3), `sg11_shaders` (3) |
| C — Julia, Mandelbulb, Mandelbox/IFS | DONE (visual polish of the Mandelbox interior pending) | `sg05_fractals` (6), `sg05_probes` (4: GPU vs CPU) |
| D — Hyperbolic H²×R, Spherical S³, Hyperspace | DONE (polytope framing/colour polish pending) | `sg06_curved` (10), `sg06_probes` (2), `sg07_hyperspace` (3) |
| E — One-Sided, Impossible Cathedral, Attractor, Gyroid, Quasicrystal, Curvature Well | DONE: all six engines, so all 13 exist | `sg07_topology` (8), `sg07_probes` (2), `sg08_attractors` (6), `sg08_fields` (5), `sg08_tilings` (8), `sg08_lensing` (5), `sg08_probes` (4), `sg09_reactivity` (1, all engines) |
| F, G | NOT RUN | |

## Feasibility gate (TDD §11.1)

| Question | Answer (measured 2026-12-12) |
|---|---|
| Does a wgpu surface work in a baseview child window inside a host parent, through the real CLAP entry point? | Yes on Linux X11 (WSLg/XWayland; llvmpipe GL and Mesa D3D12 GL) and native Windows 11 (DX12 on RTX 3050 and on WARP). The child window's pixels show the egui panels and the GPU-rendered scene. |
| Scan without GPU? | Nothing is created before `gui.set_parent`; no window, device or thread at init/activate (code: `crates/clap/src/lib.rs`). ABI test to assert it pending. |
| Teardown | Window thread and analysis worker joined on `gui.destroy`; thread count returns to baseline (llvmpipe). Found and worked around a baseview 0.4.2 X11 race (drop skips the join when the loop has just stopped). |
| Backends | Windows DX12 → Vulkan → GL; Linux Vulkan → GL; hardware then software. No compute shaders (WSL GL 4.1 adapter has none). |

## Open gates and owner decisions

See `docs/verification/acceptance.md`. Owner decisions: vendor `leo-aa88` and CLAP ID `com.leo-aa88.stargate`;
`AGPL-3.0-or-later` vs `-only`; publisher/signing; any push or release.

## Next action

Slice F: presets library and import/export, the presentation window, state and gestures with the editor in both
formats, GPU loss/missing (SG-11), soak. Then Slice G (mutation script, bench, packaging, CI/release workflows, docs).

Visual review list (needs a person; measured where possible): Mandelbox interior sparkle (regional 1.5/255 per frame),
polytope size and colour, Slit Gate moiré near the horizon, palettes per preset.

Known: headless rendering on the WSL Intel GL adapter is slow (10 s of 1280×720 in ~3m42s); optimisation pending.
