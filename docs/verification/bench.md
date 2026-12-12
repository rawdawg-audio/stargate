# Benchmarks

Measured on the development machine (environment L: WSL2 Ubuntu 22.04 on Windows 11, 16 threads). These describe this machine; the contract's
frame-rate targets (30 fps at 1280×720 Medium and 60 fps at 1920×1080 High on a benchmarked discrete GPU, 30 fps at Low on an integrated GPU)
need a native driver on the target GPU and remain open.

## Audio path (SG-14)

`cargo xtask bench`: `copy_exact` + `AudioTap::after_block` — the whole work of both adapters' `process()` — timed in-process, 50 000 blocks each,
tap off (no editor) and tap on (editor open, ring drained). Contract budget at 48 kHz / 256: p99 ≤ 0.10 ms tap off, ≤ 0.25 ms tap on, max < 5.33 ms.

| Block | Tap | p50 | p95 | p99 | max | 48 kHz deadline |
|---|---|---|---|---|---|---|
| 32 | off | 27 ns | 28 ns | 29 ns | 0.2 µs | 0.67 ms |
| 32 | on | 73 ns | 141 ns | 144 ns | 151.2 µs | 0.67 ms |
| 256 | off | 39 ns | 41 ns | 42 ns | 153.8 µs | 5.33 ms |
| 256 | on | 372 ns | 531 ns | 577 ns | 93.0 µs | 5.33 ms |
| 1024 | off | 174 ns | 191 ns | 199 ns | 20.6 µs | 21.33 ms |
| 1024 | on | 1428 ns | 2522 ns | 2888 ns | 151.2 µs | 21.33 ms |

The maxima are scheduler preemptions under WSL (they appear with the tap off too). Not measured here: a host's callback under load, xruns with
the editor open and closed, 96/192 kHz in a host, several instances.

Analysis (worker thread): 98.8× real time on one core.

## GPU frame time per engine, 1280×720

Median and 95th percentile of 20 frames after 5 warm-up frames, waiting for each frame to finish (`cargo xtask bench`, release build).

* **Intel UHD Graphics** through WSL's D3D12 OpenGL translation (`D3D12 (Intel(R) UHD Graphics) · Gl · IntegratedGpu · 4.1 (Core Profile) Mesa 23.2.1-1ubuntu3.1~22.04.4`), Medium tier — a real integrated GPU, but not a native driver.
* **llvmpipe** (`llvmpipe (LLVM 15.0.7, 256 bits) · Gl · Cpu · 4.5 (Core Profile) Mesa 23.2.1-1ubuntu3.1~22.04.4`), all tiers — a CPU rasterizer, for CI and headless rendering.

| Engine | Intel UHD Medium | llvmpipe Low | llvmpipe Medium | llvmpipe High |
|---|---|---|---|---|
| Slit Gate | 13.4 ms (75 fps) | 47.4 ms | 107.9 ms | 277.2 ms |
| Julia Abyss | 6.3 ms (158 fps) | 20.4 ms | 38.1 ms | 105.7 ms |
| Mandelbulb | 10.3 ms (97 fps) | 24.4 ms | 43.6 ms | 68.3 ms |
| Mandelbox / IFS Cathedral | 18.1 ms (55 fps) | 83.4 ms | 178.2 ms | 236.1 ms |
| Hyperbolic Labyrinth | 11.6 ms (87 fps) | 21.1 ms | 41.3 ms | 71.3 ms |
| Spherical Continuum | 34.1 ms (29 fps) | 196.7 ms | 392.4 ms | 602.4 ms |
| Hyperspace | 4.1 ms (246 fps) | 7.4 ms | 9.9 ms | 10.8 ms |
| One-Sided Universe | 5.4 ms (185 fps) | 10.4 ms | 12.2 ms | 13.3 ms |
| Impossible Cathedral | 17.1 ms (58 fps) | 28.1 ms | 56.6 ms | 111.8 ms |
| Chaotic Attractor | 6.7 ms (149 fps) | 26.4 ms | 36.8 ms | 67.7 ms |
| Gyroid Ocean | 15.1 ms (66 fps) | 66.7 ms | 158.1 ms | 268.0 ms |
| Quasicrystal | 7.0 ms (142 fps) | 14.0 ms | 21.4 ms | 28.4 ms |
| Curvature Well | 12.5 ms (80 fps) | 24.5 ms | 42.8 ms | 71.8 ms |

On the integrated GPU every engine but Spherical Continuum (29 fps) exceeds 30 fps at Medium; the contract asks 30 fps at Low there.
Spherical Continuum (great-circle marching against 120 balls or tubes) and the Mandelbox interiors are the most expensive engines.

## Soak (SG-11)

`LIBGL_ALWAYS_SOFTWARE=1 cargo xtask soak --minutes 30` (llvmpipe, Low tier): every engine and variant in turn, a new scene every
60 frames, sizes cycling through 320×180, 640×360, 200×500, 800×450, 1×1 and 480×270, resident memory sampled every 20 s.

| Frames | Scene switches | RSS at start | RSS range after warm-up | Growth after warm-up (last quarter vs. after the first fifth) | Result |
|---|---|---|---|---|---|
| 129 180 | 2 153 | 108.7 MiB | 160–171 MiB | −0.8 MiB | PASS (limit 32 MiB) |

Raw samples: [logs/soak-2026-12-12.json](logs/soak-2026-12-12.json). Benchmark outputs:
[logs/bench-llvmpipe-2026-12-12.json](logs/bench-llvmpipe-2026-12-12.json),
[logs/bench-intel-uhd-2026-12-12.json](logs/bench-intel-uhd-2026-12-12.json). Not soaked: a live editor in a host (surface
and window churn), VRAM, a native GPU driver.
