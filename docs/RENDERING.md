# Rendering

How a frame is made, what bounds it, and how failures are handled. Decisions: [ADR 0002](adr/0002-rt-and-native-gui.md)
(threads and the native editor) and [ADR 0004](adr/0004-render-budget-and-fallback.md) (budget and fallback).

## Threads and data flow

```
host audio thread ── process(): exact copy in → out, then push a copy of the block into the
                     lock-free capture ring (only while an editor is open and not bypassed)
analysis worker ──── drains the ring, Hann-windowed FFT analysis (2048/4096/8192), publishes
                     ≤ 60 feature frames per second of audio through a seqlock mailbox
editor thread ────── simulation (smoothing, modulation, transitions) → engine (CPU state:
                     cameras, particles, tilings, meshes) → uniforms + buffers → GPU passes
                     → HDR post → egui → surface
```

The audio thread never touches the GPU, the window, a lock or the allocator (`sg01`/`sg02` tests count allocations
through the real ABI). The worker exists only while an editor is open and is joined when it closes.

## Device and backends

`sg_render::GpuContext` picks an adapter: Windows DX12 → Vulkan → GL, Linux Vulkan → GL; hardware first, then a
software adapter (WARP, llvmpipe, lavapipe). `SG_BACKEND` (vulkan|dx12|gl), `SG_SOFTWARE=1` and `SG_ADAPTER=<name>`
override the choice. Limits are WebGL2-downlevel raised to the adapter's resolution and alignment; no compute shaders
(the WSL GL 4.1 driver has none). An uncaptured-error handler records errors instead of panicking; the per-frame check
polls the device (non-blocking) so that a lost device is reported, and the editor offers Retry, which creates a new
device. GPU work in the editor is wrapped in `catch_unwind`.

## A frame

1. **Engine passes** into an HDR target (`Rgba16Float` when renderable, blendable and filterable, else `Rgba8Unorm`)
   at the tier's internal resolution (Low ½, Medium ¾, High 1×). An engine declares its passes (`PassSpec`):
   full-screen ray marching (fractals, curved spaces, gyroid, cathedral, lensing), meshes with depth (One-Sided
   Universe), instanced lines (Hyperspace edges, attractor trails) and instanced prisms with a sky pass
   (Quasicrystal), and since 0.2 Cosmic Odyssey's five passes: a direction-seeded sky, analytic bodies and asteroids
   ray-cast in camera-facing quads with true depth (`frag_depth`, alpha-faded with distance), additive veils and
   star streaks. If any pass uses depth, every pipeline of the engine declares the depth format.
2. **Feedback**: blend with the previous frame's accumulation (ping-pong targets, never read and written in the same
   pass), at most 0.92, cleared on scene reset, resize and seed change.
3. **Bloom** at a quarter resolution (bright pass, separable blur).
4. **Composite**: exposure, bloom, ACES-like tone map, sRGB encode, deterministic dither from seed and frame index,
   into `Rgba8Unorm` for the surface (or for readback in headless rendering).

One frame uniform block (`FrameUniforms`, 1088 bytes of vec4/mat4 since 0.2: resolution, time, controls, bands and
features, quality caps, palette, camera, 16 engine slots, and the 0.2 musical features, chroma, peaks, spectral
partition, colour controls, phases and the colour matrix); its WGSL layout is checked against Rust by naga's layouter
(`sg11_shaders`). A second uniform binding holds the selected palette's table: 256 linear-RGB entries (4 KiB),
a classic palette's four stops on entries 0, 85, 170 and 255, a transfer map sampled from OKLCh and gamut-mapped by
reducing chroma. Every kernel colours its surfaces through one shared `color_at` (one table lookup, then the colour
matrix: hue rotation, warmth tilt, saturation), so a mapping or palette change reaches every engine alike. Engine
buffers are re-uploaded only when their version changes.

## Bounds

* Output size clamped to 1…3840×2160 and the adapter's limit; 0×0 renders 1×1 (`sg11_robustness`).
* Every shader loop has a constant bound (`sg11_shaders`): ray steps ≤ 64/96/160 and fractal iterations ≤ 6/8/12 by
  tier, portal crossings ≤ 6, attractor particles ≤ 8192/16384/32768 with a per-frame particle-step budget, tiling
  triangles ≤ 200 000; kaleidoscope layers ≤ 6 and mirrors ≤ 24 with at most two patterns during a fade; Cosmic
  Odyssey 11 chunks alive with per-chunk caps (stars 300/700/1500, asteroids 40/100/200, veils 10/16/22, bodies 3).
* Every kernel entry point stays under 4 000 IR expressions after inlining (`sg11_shaders`; a large first-run shader
  once tripped WARP's watchdog).
* No world coordinate grows without bound: cameras are recentred (hyperbolic group reflections, S³ frames, Paradox's
  portals and recursive similarity), paths are wrapped by their period (gyroid lines, Menger corridor, Slit Gate),
  tiles are relative to a local origin, and Cosmic Odyssey uploads positions relative to the camera chunk's origin
  (two hours of flight keep every coordinate below 1500).
* Detail stops at the pixel: the Mandelbox kernel's hit tolerance is at least half a pixel's cone, the cathedral's step
  edges and the quasicrystal's tile edges widen and fade with the pixel footprint, so fine structure does not shimmer.

## Comfort and strobing

Scene, variant and seed changes fade through dark (0.25 s, 0.6 s in Comfort mode). Exposure and ripple are capped and
smoothed. `sg09_reactivity` checks every engine in silence after a second's settling: no sixteenth of the frame
swings by 10 % of full scale up then down within three frames (the photosensitivity notion of a flash), and the whole
frame's mean does not oscillate by more than 0.5/255.

## Headless rendering

`cargo xtask render --input file.wav --out dir [--preset NAME | --state FILE]` renders frames at a fixed rate with the
same analyzer, simulation and renderer as the editor. Frame n consumes audio and timed events up to sample
`floor(n·rate/fps)` and never beyond; the same input, state, seed, frame rate and backend give the same features,
uniforms and images (`sg10_offline`). `manifest.json` records the tool, version, adapter, settings, input hash and one
SHA-256 per frame. Impossible requests (sizes, durations, existing output without `--overwrite`) fail before anything
is written.

## Measuring

`cargo xtask bench` measures the audio path per block, analysis throughput and GPU frame time per engine and tier;
`cargo xtask soak --minutes 30` switches scenes and resizes continuously while watching resident memory. Results are
in [verification/bench.md](verification/bench.md); they describe the machine they ran on, not the targets of the
contract, which need a benchmarked discrete GPU.
