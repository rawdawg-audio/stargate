# Changelog

All notable changes are listed here. Versions follow semantic versioning; release tags are the
source of truth for version numbers.

## Unreleased ("Chromatic Odyssey")

Not released; the version number is chosen at release (tags are the source of truth). Audio is
still copied bit for bit with latency 0 and tail 0; parameter IDs 1–24, their ranges and
normalized mappings are unchanged, and sessions and presets of v0.2.0 load as they were.

* Analysis on two time scales: chroma, slot-stable spectral peaks, register, novelty, musical-change
  and attack events, dynamics.
* Response styles (Legacy, Drone, Balanced, Performance); ten new modulation sources and three new
  destinations (colour phase, colour spread, pulse).
* Colour: seven full-spectrum transfer maps, six colour mappings (native, geometry, depth, flow,
  spectrum, hybrid), spectral colour, colour motion, saturation, reverse; gradient previews.
* Parameters 25–32 appended; state version 2 (version 1 still read).
* Engine 8 is now **Paradox**, impossible architecture in a void (formerly Impossible Cathedral; ID,
  variants and session values kept).
* Reworked Gyroid Ocean and Quasicrystal; richer Curvature Well, Spherical Continuum and Chaotic
  Attractor.
* New engines: **Kaleidoscopic Infinity** (13) and **Cosmic Odyssey** (14).
* Thirty factory presets.
* Fixed: on Linux the editor could stay black when the host waited a moment before showing its window.

## v0.2.0

First release (tag `v0.2.0`, from commit `82bec45`).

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
