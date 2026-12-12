# Stargate — implementation plan

Contract: [Stargate-TDD.md](../Stargate-TDD.md) (authoritative). Decisions: [adr/](adr/). Evidence:
[verification/](verification/README.md). Status of every slice and gate: [PROGRESS.md](../PROGRESS.md).

## References read (never dependencies)

| Repository | Checkout read | What was taken |
|---|---|---|
| Event Horizon `rawdawg-audio/event-horizon` | `f45c0a21eaa9ae2613f03777c1ddf92bba8ab62f` | workspace conventions, lints, toolchain pin, `deny.toml`/`about.*`, CLAP/VST3 adapter thread layout, `HostPort`, baseview embedding and Linux library pinning, test host window, CI/release workflow semantics, Dependabot policy |
| Mandelbrot `rawdawg-audio/mandelbrot` | `039e02af8579c18e4e616513c8c4cdb680c20ad9` | the newer release scripts (`scripts/release/*`), atomic-only real-time transport pattern, identity ADR format |
| rawDAWg `rawdawg-audio/rawDAWg` | `ef18f646401d3482074f7ade084bb3d475c84aef` (an untracked owner file `docs/adr/0018-channel-arpeggiator.md` was present and left alone) | how it scans and hosts plugins: [verification/rawdawg-host-findings.md](verification/rawdawg-host-findings.md) |

No file in a reference repository was changed, built or committed. Adapted files are listed in ADR 0001.

## Stack (verified against the pinned sources, ADR 0001/0004)

Rust 1.99.0; `clack-plugin`/`clack-extensions` 0.2.0 (CLAP), `vst3` 0.3.0 (VST3), `baseview` 0.4.2 (child window),
`wgpu` 30.0.2 (Vulkan, DX12, GL backends; WGSL), `egui` + `egui-wgpu` 0.37.0 (controls painted with the same device),
`realfft` 3.5.1, `serde`/`serde_json`, `bytemuck`; tools only: `hound`, `png`, `sha2`, `libloading`, `clack-host`.

## Slices and the gates they close

| Slice | Content | Gates |
|---|---|---|
| A — independence and GPU feasibility | workspace; core (params 1–24, exact copy, capture ring, state); geometry/render skeleton with the Slit Gate kernel; editor (baseview + wgpu surface + egui); CLAP and VST3 adapters; native embedding tests on Linux (X11/XWayland) and Windows (HWND) through the real entry points, with pixel capture of the child window; headless render | SG-01, SG-13 (proof), SG-11 (part) |
| B — real audio and the first world | analysis worker, calibrated analyzer, feature mailbox, modulation matrix, simulation clock, Slit Gate complete; fixture generator; headless WAV→PNG renderer with manifest | SG-02, SG-03, SG-04, SG-10 |
| C — fractals | Julia Abyss, Mandelbulb, Mandelbox/IFS Cathedral with CPU references and GPU probes | SG-05 |
| D — curved space and hyperspace | Hyperbolic Labyrinth (H²×R, Lorentz model, (p,q,r) reflection groups), Spherical Continuum (S³), Hyperspace (5 regular polytopes) | SG-06, SG-07 (4D) |
| E — cursed catalogue | One-Sided Universe, Impossible Cathedral, Chaotic Attractor, Gyroid Ocean, Quasicrystal, Curvature Well | SG-07, SG-08 |
| F — complete plugin | 16 presets, matrix editor, presentation, state/presets in both formats, import/export, lifecycle hardening | SG-09, SG-12, SG-13 |
| G — hardening and distribution | mutation script, benchmarks, soak, packages, CI, release dry-run workflow, documentation, demo frames | SG-14, SG-15, SG-16 |

Each slice: implementation in the production crates, tests against the production code (real entry points, real
WGSL, real native windows where needed), evidence in `docs/verification/`, a local commit.

## Failure model (summary; ADR 0002 and 0004 have the detail)

* Audio is never touched: output is a `memcpy` of the input (or the in-place buffer left as is). GUI, GPU, worker,
  analysis, state and parameter failures cannot reach the copy.
* The audio thread only does atomics and lock-free pushes; a full capture ring drops new samples and counts them.
* The GPU is optional: no adapter → the editor refuses to open (host generic UI still works); a scene kernel that
  fails → the editor shows the reason with Retry; device loss → bounded recreation, then a diagnostic.
* Every loop in a kernel has a fixed upper bound; uniforms are sanitized; outputs are checked finite.
