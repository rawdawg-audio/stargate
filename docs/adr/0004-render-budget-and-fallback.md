# ADR 0004 — Render budget, backends and fallback

Status: accepted · 2026-12-12

## Backend and device

* wgpu 30.0.2 with Vulkan, DX12 and GL (EGL/WGL) backends. Tried one at a time: **Windows DX12 → Vulkan → GL**,
  **Linux Vulkan → GL**; hardware adapter first, then the fallback (software) adapter. `SG_BACKEND`, `SG_SOFTWARE`,
  `SG_ADAPTER` override for diagnostics and tests.
* Measured feasibility (2026-12-12, this machine): Windows 11 build 26300 — NVIDIA RTX 3050 Laptop on DX12 and
  Vulkan, Intel UHD on DX12/Vulkan, WARP ("Microsoft Basic Render Driver", DX12) all render; WSLg Ubuntu 22.04 —
  Mesa D3D12 GL 4.1 (Intel UHD) and llvmpipe GL 4.5 render. WSL has no Vulkan loader.
* Device limits: WebGL2-class downlevel limits raised to the adapter's texture limits. The WSL D3D12 GL adapter has
  no compute support, so **no compute shaders**: vertex/fragment only; particle integration (attractors) runs on the
  CPU on the render owner thread.
* Why DX12 first on Windows: it is the compositor's native path (child-window capture works, `PrintWindow` sees the
  swap chain) and it provides WARP on GPU-less machines (GitHub runners) without shipping or downloading a driver.

## Budget (TDD §5.1; hard caps, never exceeded)

| Tier | Render scale | Ray steps | Fractal iterations |
|---|---|---|---|
| Low | 0.5× | ≤ 64 | ≤ 6 |
| Medium (default) | 0.75× | ≤ 96 | ≤ 8 |
| High | 1.0× | ≤ 160 | ≤ 12 |

Internal target ≤ 3840×2160 and ≤ adapter limit; bloom at ¼ resolution; at most 2 frames in flight; frame cap 30/60;
no adaptive downscaling of artistic settings. HDR target `Rgba16Float` when renderable, blendable and filterable,
otherwise `Rgba8Unorm` (reduced range, reported). Feedback ≤ 0.92, a convex blend, cleared on reset/resize.

## Fallback

* No adapter can drive the window → the editor does not open (CLAP `set_parent` / VST3 `attached` fail with the
  reason); host generic controls, state and audio unaffected.
* Scene renderer creation or a kernel fails → editor UI still drawn, viewport shows the reason and Retry.
* Headless renderer: the same renderer on any adapter, including software (`SG_SOFTWARE=1`); no claim of cross-GPU
  bit identity, tolerance documented per test.
