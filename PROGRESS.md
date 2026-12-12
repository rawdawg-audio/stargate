# Stargate — progress and evidence log

Branch `main` (local commits only; nothing pushed). Last updated 2026-12-12.
Contract: [Stargate-TDD.md](Stargate-TDD.md). Plan: [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md).
Decisions: [docs/adr/](docs/adr/). Gates: [docs/verification/acceptance.md](docs/verification/acceptance.md).

Status words: **DONE** (implemented and verified by the command shown), **PARTIAL**, **BLOCKED**, **NOT RUN**.

## Slices

| Slice | State | Evidence |
|---|---|---|
| A — workspace, core, GPU feasibility | PARTIAL: core, geometry (Slit Gate), render, editor, CLAP adapter done; embedded GPU editor proven on Linux (X11/XWayland, llvmpipe and Mesa D3D12) and native Windows 11 (DX12 NVIDIA, WARP); VST3 adapter and ABI audio tests next | `sg13_clap_gui`, `sg13_editor_window` |
| B — analysis and Slit Gate | PARTIAL: analyzer, worker, matrix, simulation implemented; calibration tests, headless tool pending | |
| C–G | NOT RUN | |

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

VST3 adapter with the same embedding test (X11 + HWND); ABI tests for bit-exact audio through both entry points.
