# Stargate — progress and evidence log

Branch `chromatic-odyssey`, from the v0.2.0 release commit `82bec45`; merged as pull request #1 and released as v0.3.0 on
2026-12-13 (commit `76af353`). The log below was written on the branch, before the merge. Last full local gate at `055fb97`: `cargo fmt --check`, clippy (Linux and `x86_64-pc-windows-gnu`,
`-D warnings`), `LIBGL_ALWAYS_SOFTWARE=1 SG_REQUIRE_DISPLAY=1 SG_REQUIRE_GPU=1 cargo test --workspace --locked`
(219 tests, 0 failed, none skipped), release build, packages for Linux and Windows with checksums and
`abi-smoke --package` (Linux, and Windows natively). At `46cbe79` (the last commit before one preset's routes changed):
59/59 mutations killed, `co-measure` of all 30 factory presets (Signal from Europa re-measured at `055fb97`), bench
(RTX 3050 native, Intel UHD, llvmpipe), 30-minute soak with scene and palette changes, visual smoke of all 85 setups; the
render tests also ran natively on Windows (RTX 3050 DX12 and WARP).

Contracts: [Stargate-TDD.md](Stargate-TDD.md) (SG-01 … SG-16) and its addendum
[docs/Stargate-Chromatic-Odyssey-TDD.md](docs/Stargate-Chromatic-Odyssey-TDD.md) (CO-01 … CO-12). Plan:
[docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md). Decisions: [docs/adr/](docs/adr/) (0005 for 0.2). Gates:
[acceptance.md](docs/verification/acceptance.md) and [chromatic-odyssey.md](docs/verification/chromatic-odyssey.md).

Status words: **DONE** (implemented and verified by the command shown), **PARTIAL**, **BLOCKED**, **NOT RUN**.

## Chromatic Odyssey (this branch)

| Slice | State | Evidence |
|---|---|---|
| 0 — contract, baseline, compatibility | DONE | v1 fixtures and `co11_compat`; `cargo xtask co-measure`; v0.2.0 baseline `logs/co-baseline.json` |
| 1 — two-scale analysis | DONE (real-music review by a person NOT RUN) | `co02_analysis` (13) |
| 2 — response styles, selectors 25–32, state v2, shared colour | DONE | `co03_response` (6), `co03_destinations` (2), `co04_palette_gpu`, `palette::tests`, `state::tests`, adapter v1 tests |
| 3 — Gyroid, Quasicrystal, engine 8 → **Paradox** (owner redirect) | DONE (viewing NOT RUN) | `co05_paradox` (7), `co05_paradox_gpu` (2), `sg07_probes` (3), `co06_gyroid` (3), `co07_quasicrystal` (5) |
| 4 — Curvature Well, Spherical, Attractor | DONE (viewing NOT RUN) | `co08_secondary`, SG-06/08 tests |
| 5 — Kaleidoscopic Infinity (13), Cosmic Odyssey (14) | DONE (viewing NOT RUN) | `co09_kaleidoscope` (3) + GPU, `co10_cosmic` (8) + GPU |
| 6 — presets, verification, docs | DONE for what this machine can run | 30 presets; [chromatic-odyssey.md](docs/verification/chromatic-odyssey.md); [bench.md](docs/verification/bench.md); [mutation.md](docs/verification/mutation.md) |

**Before and after** (`co-measure`, matched-time paired renders, equal-RMS chord change, 192×108, llvmpipe):

* v0.2.0: 1 of the 16 release presets met the colour target (OKLab ΔE ≥ 0.03 on ≥ 20 % of the picture), none the
  structure target; at most 3 hue sectors on screen.
* Now: 26 of 30 presets meet the colour target, 28 the structure target, 24 both, all 30 at least one; full-spectrum
  presets show 8–12 hue sectors; no white clipping; Audio Amount 0 gives frames identical to silence for every preset.
  First meaningful response to an onset: p50 13–81 ms for every preset; to an equal-loudness chord change: p50
  35–189 ms, p95 ≤ 200 ms (targets 150 ms and 450 ms).

**Defects the verification found and fixed** on this branch: the Paradox recursion popped at every re-expression
(world-unit shading; found when the mutation check showed the seam test too coarse); Slit Gate had become 6.7× slower
than v0.2.0 (colour lookup inside its slit loop; found by benchmarking against the v0.2.0 build); Cosmic Odyssey's stars
re-rolled at every chunk-window shift and its far-star grid aliased (found by the silence strobe check); the Cosmic GPU
twin test let asteroid and depth-order errors pass (found by mutation).

**Packages at `055fb97`** (`cargo xtask package [--target x86_64-pc-windows-gnu]`; named 0.1.0 after `Cargo.toml`, the
release workflow stamps the real version), SHA-256 from their `SHA256SUMS`, both verified and smoke-tested:

| File | Linux x86_64 | Windows x86_64 (gnu cross-build) |
|---|---|---|
| `Stargate.clap` | `893711de93aa7d4b882c38f04b385586866b0e3e6e5c0a8ca7df9826706785ae` | `86ec5c93adf7164039b07d3bd94d2488d641073a971a289f8e6a55e55cf16702` |
| VST3 binary | `316641ca9a00a3419f76411178b9cd0f7c77a4b66a0474525f9b2f983e72a60f` | `0167fcc609d02c513beaea104ec8cc6b75c4ce5393978b6d25c08946ba5525db` |

## Open gates and owner decisions

Needs people or machines this one does not have: viewing and listening by a person (every CO gate with an artistic
requirement, and SG-09), the rawDAWg journey and other DAWs (SG-15), `clap-validator` / `pluginval`, an MSVC build, a
native Linux GPU, the release dry run.

Owner decisions: the version number of this milestone (the contract calls it 0.2, and v0.2.0 is already published);
whether to push the branch and open a pull request; a reference GPU for the 60 fps High target (Spherical Continuum
runs at 26 fps at 1080p High on the RTX 3050 Laptop, as it did at v0.2.0); vendor `leo-aa88`, CLAP ID
`com.leo-aa88.stargate`, `AGPL-3.0-or-later` vs `-only`, publisher/signing (unchanged here).

## Next action

The owner: review the branch, watch and listen (the contact sheets in `docs/verification/screenshots/co/` and
`cargo xtask render --preset NAME` on real music), decide the version and the push. In this repository: the IFS
Cathedral interior sparkle and Hyperspace framing (from the v0.2.0 review list), Spherical Continuum's cost at 1080p
High.

## v0.2.0 (first release, from `82bec45`)

### Slices of v0.2.0

| Slice | State | Evidence |
|---|---|---|
| A — workspace, core, GPU feasibility | DONE for what this machine can show: core, geometry (Slit Gate), render, editor, CLAP and VST3 adapters; embedded GPU editor through both real entry points on Linux (X11/XWayland, llvmpipe and Mesa D3D12) and native Windows 11 (DX12 NVIDIA, WARP); bit-exact ABI audio tests, no-allocation tests | `sg01_clap_abi` (8), `sg01_vst3_abi` (7), `sg13_clap_gui`, `sg13_vst3_gui`, `sg13_editor_window`; Windows: the same executables cross-built and run natively |
| B — analysis, simulation, Slit Gate, headless renderer | DONE: calibrated analyzer, worker (saturation, stall/gap recovery, teardown), modulation matrix and simulation step responses, fixture synthesizer, `cargo xtask render` (WAV → PNG frames + `manifest.json`), still/visual-smoke/gpu-smoke tools | `sg02_worker` (4), `sg03_analyzer` (12), `sg04_modulation` (12), `sg10_offline` (3), `sg11_shaders` (3) |
| C — Julia, Mandelbulb, Mandelbox/IFS | DONE (visual polish of the Mandelbox interior pending) | `sg05_fractals` (6), `sg05_probes` (4: GPU vs CPU) |
| D — Hyperbolic H²×R, Spherical S³, Hyperspace | DONE (polytope framing/colour polish pending) | `sg06_curved` (10), `sg06_probes` (2), `sg07_hyperspace` (3) |
| E — One-Sided, Impossible Cathedral, Attractor, Gyroid, Quasicrystal, Curvature Well | DONE: all six engines, so all 13 exist | `sg07_topology` (8), `sg07_probes` (2), `sg08_attractors` (6), `sg08_fields` (5), `sg08_tilings` (8), `sg08_lensing` (5), `sg08_probes` (4), `sg09_reactivity` (1, all engines) |
| F — presets, presentation, state, robustness | PARTIAL: user preset library (save/load `.stargatepreset`, no native dialogs), coherent preset application with host gestures, in-window presentation (Escape), GPU robustness tests (sizes, resizing, device loss, missing adapter, pause), a 30-minute soak without memory growth. Open: live surface loss and minimise in a host, two editors at once, a separate fullscreen window (optional in the contract; not built) | `library::tests` (4), `ui::tests` (2), `sg11_robustness` (5) |
| G — hardening, tooling, distribution, docs | PARTIAL: mutation check (45 mutations), packaging with checksums and notices, packaged-binary ABI smoke (Linux, and Windows natively), bench and soak commands, CI and release workflows with tested guard scripts, Dependabot, README, user guide, geometry and rendering notes, contributing/security/conduct/changelog. Open: a green Windows CI run after the WARP fix, the release dry run, validators, native GPUs, real DAWs | `scripts/mutation_check.py`, `cargo xtask package/abi-smoke/bench/soak`, `scripts/test_release_scripts.py` |

### Feasibility gate (TDD §11.1)

| Question | Answer (measured 2026-12-12) |
|---|---|
| Does a wgpu surface work in a baseview child window inside a host parent, through the real CLAP entry point? | Yes on Linux X11 (WSLg/XWayland; llvmpipe GL and Mesa D3D12 GL) and native Windows 11 (DX12 on RTX 3050 and on WARP). The child window's pixels show the egui panels and the GPU-rendered scene. |
| Scan without GPU? | Nothing is created before `gui.set_parent`; no window, device or thread at init/activate (code: `crates/clap/src/lib.rs`). ABI test to assert it pending. |
| Teardown | Window thread and analysis worker joined on `gui.destroy`; thread count returns to baseline (llvmpipe). Found and worked around a baseview 0.4.2 X11 race (drop skips the join when the loop has just stopped). |
| Backends | Windows DX12 → Vulkan → GL; Linux Vulkan → GL; hardware then software. No compute shaders (WSL GL 4.1 adapter has none). |
