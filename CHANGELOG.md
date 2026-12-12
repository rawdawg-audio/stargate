# Changelog

All notable changes are listed here. Versions follow semantic versioning; release tags are the
source of truth for version numbers.

## Unreleased (0.1.0)

First version, not yet released.

* Transparent stereo CLAP and VST3 effect for Windows x64 and Ubuntu x86_64: output equals input
  bit for bit, latency 0, tail 0, no allocation on the audio thread.
* Editor with an embedded GPU viewport (wgpu: Direct3D 12, Vulkan or OpenGL; software adapters
  supported), egui controls, a debug strip of the real analysis, Comfort mode, Pause (Space) and
  an in-window presentation view (Escape returns).
* Calibrated analysis on a worker thread: seven bands, RMS and peak, centroid, spread, entropy,
  flux and onsets, gated pitch, stereo correlation, width and balance.
* Modulation matrix of up to 12 routes (21 sources, 14 destinations) with response times,
  polarity and curves.
* Thirteen engines: Slit Gate, Julia Abyss, Mandelbulb, Mandelbox / IFS Cathedral, Hyperbolic
  Labyrinth (H²×R), Spherical Continuum (S³), Hyperspace (4D polytopes), One-Sided Universe
  (Möbius and Klein), Impossible Cathedral (portal holonomy), Chaotic Attractor, Gyroid Ocean,
  Quasicrystal (Penrose P3, Ammann–Beenker) and Curvature Well (artistic lensing).
* Sixteen factory presets; user presets as `.stargatepreset` files in a per-user folder.
* Headless renderer (`cargo xtask render`: WAV → PNG frames with a manifest), visual and GPU
  smoke tests, benchmark, soak, packaging with checksums and a packaged-binary ABI smoke test.
