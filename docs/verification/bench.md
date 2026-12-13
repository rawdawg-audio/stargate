# Benchmarks

Measured on the development machine; these describe this machine. Environments: **W** — native Windows 11 (build 26300),
`xtask.exe` cross-built for `x86_64-pc-windows-gnu`, run through WSL interop; **L** — WSL2 Ubuntu 22.04 on the same
machine (16 threads). Branch `chromatic-odyssey` at `46cbe79`; the v0.2.0 columns are the release commit `82bec45`
built and run the same way, for comparison.

## Audio path (SG-14, CO-01)

`cargo xtask bench`: `copy_exact` + `AudioTap::after_block` — the whole work of both adapters' `process()` — timed
in-process, 50 000 blocks each, tap off (no editor) and tap on (editor open, ring drained). Contract budget at
48 kHz / 256: p99 ≤ 0.10 ms tap off, ≤ 0.25 ms tap on, max < 5.33 ms. 0.2 added nothing to this path (the analysis
work is on the worker).

**W** (Windows timer resolution 100 ns):

| Block | Tap | p50 | p95 | p99 | max | 48 kHz deadline |
|---|---|---|---|---|---|---|
| 32 | off | 0 ns | 100 ns | 100 ns | 52.4 µs | 0.67 ms |
| 32 | on | 100 ns | 100 ns | 100 ns | 198.8 µs | 0.67 ms |
| 256 | off | 0 ns | 100 ns | 100 ns | 7800 ns | 5.33 ms |
| 256 | on | 300 ns | 300 ns | 400 ns | 20.8 µs | 5.33 ms |
| 1024 | off | 100 ns | 100 ns | 100 ns | 7500 ns | 21.33 ms |
| 1024 | on | 900 ns | 1100 ns | 1200 ns | 111.7 µs | 21.33 ms |

**L**:

| Block | Tap | p50 | p95 | p99 | max | 48 kHz deadline |
|---|---|---|---|---|---|---|
| 32 | off | 18 ns | 20 ns | 20 ns | 5598 ns | 0.67 ms |
| 32 | on | 45 ns | 49 ns | 58 ns | 14.4 µs | 0.67 ms |
| 256 | off | 24 ns | 26 ns | 26 ns | 5279 ns | 5.33 ms |
| 256 | on | 233 ns | 268 ns | 362 ns | 149.5 µs | 5.33 ms |
| 1024 | off | 74 ns | 77 ns | 78 ns | 5198 ns | 21.33 ms |
| 1024 | on | 902 ns | 1033 ns | 1108 ns | 37.4 µs | 21.33 ms |

The maxima are scheduler preemptions (they appear with the tap off too). Analysis on the worker, now on two time scales
with chroma, peaks and novelty: 106.5× real time on one core (L), 97.3× (W). Not measured: a host's callback under
load, xruns with the editor open and closed, 96/192 kHz in a host, several instances.

## GPU frame time per engine

Median of 20 frames after 5 warm-up frames, waiting for each frame to finish (`cargo xtask bench`, release build).

* **RTX 3050 Laptop** (`NVIDIA GeForce RTX 3050 Laptop GPU · Dx12 · DiscreteGpu · 32.0.15.7283`), W — a discrete GPU on
  its native driver: Medium at 1280×720 (`--tier medium`) and High at 1920×1080 (`--tier high --width 1920 --height
  1080`), with the same measurement of v0.2.0.
* **Intel UHD Graphics** through WSL's D3D12 OpenGL translation (`D3D12 (Intel(R) UHD Graphics) · Gl · IntegratedGpu ·
  4.1`), L, Medium 1280×720 — a real integrated GPU, not a native driver.
* **llvmpipe** (`llvmpipe (LLVM 15.0.7, 256 bits) · Gl · Cpu`), L, 1280×720, all tiers — a CPU rasterizer (CI, headless).

| Engine | RTX 3050 Medium 720p | RTX 3050 High 1080p | Intel UHD Medium 720p | llvmpipe Low | llvmpipe Medium | llvmpipe High |
|---|---|---|---|---|---|---|
| Slit Gate | 1.65 ms (605 fps); v0.2.0 1.85 | 7.62 ms (131 fps); v0.2.0 10.60 | 10.09 ms (99 fps) | 27.6 ms | 67.2 ms | 153.5 ms |
| Julia Abyss | 0.72 ms (1389 fps); v0.2.0 0.55 | 5.77 ms (173 fps); v0.2.0 5.03 | 4.76 ms (210 fps) | 22.3 ms | 42.9 ms | 119.8 ms |
| Mandelbulb | 1.20 ms (837 fps); v0.2.0 0.91 | 2.88 ms (347 fps); v0.2.0 2.83 | 7.62 ms (131 fps) | 22.8 ms | 40.1 ms | 64.4 ms |
| Mandelbox / IFS Cathedral | 4.36 ms (229 fps); v0.2.0 4.16 | 11.28 ms (89 fps); v0.2.0 11.01 | 22.05 ms (45 fps) | 80.4 ms | 150.7 ms | 209.3 ms |
| Hyperbolic Labyrinth | 1.58 ms (633 fps); v0.2.0 1.38 | 4.98 ms (201 fps); v0.2.0 4.53 | 9.41 ms (106 fps) | 23.8 ms | 44.8 ms | 73.8 ms |
| Spherical Continuum | 10.90 ms (92 fps); v0.2.0 10.57 | 38.50 ms (26 fps); v0.2.0 37.18 | 32.38 ms (31 fps) | 167.5 ms | 329.8 ms | 459.4 ms |
| Hyperspace | 0.28 ms (3519 fps); v0.2.0 0.30 | 0.55 ms (1820 fps); v0.2.0 0.46 | 2.68 ms (373 fps) | 7.4 ms | 8.7 ms | 10.8 ms |
| One-Sided Universe | 0.34 ms (2950 fps); v0.2.0 0.40 | 0.64 ms (1557 fps); v0.2.0 1.10 | 3.93 ms (254 fps) | 8.8 ms | 11.4 ms | 12.8 ms |
| Paradox (v0.2.0: Impossible Cathedral) | 3.17 ms (315 fps); v0.2.0 2.11 | 11.67 ms (86 fps); v0.2.0 6.70 | 23.70 ms (42 fps) | 98.7 ms | 212.9 ms | 367.6 ms |
| Chaotic Attractor | 0.94 ms (1061 fps); v0.2.0 0.94 | 1.75 ms (570 fps); v0.2.0 2.58 | 4.37 ms (229 fps) | 20.1 ms | 40.7 ms | 79.1 ms |
| Gyroid Ocean | 0.95 ms (1055 fps); v0.2.0 0.95 | 3.45 ms (290 fps); v0.2.0 3.14 | 10.77 ms (93 fps) | 61.7 ms | 128.7 ms | 227.9 ms |
| Quasicrystal | 0.80 ms (1252 fps); v0.2.0 0.45 | 2.29 ms (436 fps); v0.2.0 1.48 | 5.11 ms (196 fps) | 16.1 ms | 27.7 ms | 43.5 ms |
| Curvature Well | 1.85 ms (542 fps); v0.2.0 1.32 | 6.91 ms (145 fps); v0.2.0 5.02 | 10.09 ms (99 fps) | 33.0 ms | 67.0 ms | 108.2 ms |
| Kaleidoscopic Infinity | 3.25 ms (307 fps); new | 3.02 ms (331 fps); new | 5.27 ms (190 fps) | 19.2 ms | 34.1 ms | 54.2 ms |
| Cosmic Odyssey | 4.65 ms (215 fps); new | 6.70 ms (149 fps); new | 8.01 ms (125 fps) | 15.3 ms | 27.8 ms | 54.0 ms |

Against the contract's targets (TDD §5.1, SG-14): on this discrete GPU every engine exceeds 30 fps at 720p Medium (the
slowest, Spherical Continuum, 92 fps); at 1080p High 14 of 15 engines exceed 60 fps — Spherical Continuum runs at
26 fps (38.5 ms; 37.2 ms at v0.2.0, so not a 0.2 regression). On the integrated GPU every engine exceeds 30 fps at
Medium (the target is 30 fps at Low). The RTX 3050 Laptop is an entry-level discrete GPU; a "documented suitable"
reference GPU has not been chosen by the owner.

Found by this comparison and fixed: Slit Gate had become 6.7× slower than v0.2.0 (12.4 ms at Medium, 65.8 ms at High)
because the shared colour lookup ran inside its slit integration; its ribbon colours are now computed once per pixel
(1.65 ms and 7.62 ms, faster than v0.2.0). Paradox costs more than the cathedral it replaced (11.7 ms at High,
86 fps); Curvature Well and Quasicrystal grew with their disk and towers.

## Soak (SG-11, CO-12)

`LIBGL_ALWAYS_SOFTWARE=1 cargo xtask soak --minutes 30` (llvmpipe, Low tier, L, at `46cbe79`): all fifteen engines and
their variants in turn, a new scene every 60 frames, and since 0.2 a new palette (all fifteen: classic and transfer
maps), colour mapping and spectral-colour setting every 10 frames; sizes cycling through 320×180, 640×360, 200×500,
800×450, 1×1 and 480×270; resident memory sampled every 20 s.

| Frames | Scene switches | Palette changes | RSS at start | RSS range after warm-up | Growth after warm-up (last quarter vs. after the first fifth) | Result |
|---|---|---|---|---|---|---|
| 83 040 | 1 384 | 8 304 | 111.2 MiB | 187–198 MiB | -0.8 MiB | PASS (limit 32 MiB) |

Raw samples: [logs/soak-co.json](logs/soak-co.json). Benchmark outputs: [RTX 3050 Medium](logs/bench-rtx3050-medium-co.json),
[RTX 3050 High](logs/bench-rtx3050-high-co.json), [Intel UHD](logs/bench-intel-uhd-co.json),
[llvmpipe](logs/bench-llvmpipe-co.json); v0.2.0 on the RTX 3050: [Medium](logs/bench-rtx3050-medium-v0.2.0.json),
[High](logs/bench-rtx3050-high-v0.2.0.json). The v0.2.0 release's own bench and soak logs stay in `logs/` (`*-2026-12-12.json`).
Not soaked: a live editor in a host (surface and window churn), VRAM, a native GPU driver.
