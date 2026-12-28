# Stargate

A transparent stereo audio effect whose editor renders fifteen mathematically defined,
audio-reactive geometry engines on the GPU: hyperbolic labyrinths, the 3-sphere, 4D polytopes,
Möbius strips and Klein bottles, impossible staircases, strange attractors, minimal surfaces,
quasicrystals and gravitational-lens-like wells.

Stargate does nothing to your sound: its output is its input, **bit for bit**, with zero latency
and zero tail. It listens to a copy of the audio and turns it into motion, light and structure.
It is an ordinary third-party plugin, distributed as **CLAP** and **VST3** for **Windows x64** and
**Ubuntu x86_64**, part of the same family as [Event Horizon](https://github.com/rawdawg-audio/event-horizon)
and Mandelbrot, developed against [rawDAWg](https://github.com/rawdawg-audio/rawDAWg) as a reference
host but independent of all of them.

> Status: the latest release is [v0.3.0](https://github.com/rawdawg-audio/stargate/releases/tag/v0.3.0). What is verified and what is not is listed in
> [PROGRESS.md](PROGRESS.md) and [docs/verification/](docs/verification/README.md). Real DAWs,
> native GPUs, the plugin validators and viewing by a person are still open gates.

![The thirty factory presets, rendered by the production renderer (software adapter, 640×360)](docs/verification/screenshots/factory-presets.png)

*The thirty factory presets, as rendered headlessly by `cargo xtask visual-smoke` on Mesa's
software rasterizer from a synthetic drone and dual-band fixture.*

## The engines

| Engine | What you see | Fidelity |
|---|---|---|
| Slit Gate | streaming light corridors whose ribbons follow the bands | artistic |
| Julia Abyss | dives into Julia sets of c on the Mandelbrot boundary | exact |
| Mandelbulb | power-n Mandelbulbs (n = 2…10) by distance estimation | exact |
| Mandelbox / IFS Cathedral | Mandelbox interiors and a Menger corridor | exact |
| Hyperbolic Labyrinth | arches tiled by hyperbolic triangle groups in H²×R; Poincaré disk | exact (H² factor) |
| Spherical Continuum | Hopf fibres, the 600-cell's vertex lattice and the Clifford torus in S³ | exact |
| Hyperspace | tesseract, 16-, 24-, 120- and 600-cell rotating in four dimensions | projection |
| One-Sided Universe | Möbius strip and two Klein bottle immersions, with seam-crossing markers | immersion |
| Paradox | impossible architecture in a void: a staircase circuit that rises forever, walkways closed by a half turn, a frame whose doorways roll gravity, a megastructure that contains itself | non-physical (portals, a similarity) |
| Chaotic Attractor | Lorenz, Rössler, Aizawa and Thomas trajectories (RK4), chaotic parameters only | exact |
| Gyroid Ocean | gyroid, Schwarz P and D labyrinths and a helicoid staircase | exact |
| Quasicrystal | Penrose P3 by substitution, Ammann–Beenker by cut and project from Z⁴ | exact |
| Curvature Well | lensing rings, binary lenses and a two-sided throat | artistic approximation |
| Kaleidoscopic Infinity | mandalas, mirror tunnels and fractal prisms folded by the dihedral group D_N | artistic (exact symmetry) |
| Cosmic Odyssey | flight through a seeded universe of stars, planets, nebulae and a dark disk | artistic |

Each engine's mathematics, its approximations and the tests that check it are in
[docs/GEOMETRY.md](docs/GEOMETRY.md). The editor shows the same fidelity label.

## Install

Download the archive for your system from [Releases](https://github.com/rawdawg-audio/stargate/releases). Packages contain `Stargate.clap`, the folder `Stargate.vst3`, `LICENSE`,
`THIRD-PARTY-NOTICES.md`, `INSTALL.txt` and `SHA256SUMS`. No administrator rights are needed.

| | CLAP | VST3 |
|---|---|---|
| Ubuntu | `~/.clap/` | `~/.vst3/` |
| Windows | `%LOCALAPPDATA%\Programs\Common\CLAP\` | `%LOCALAPPDATA%\Programs\Common\VST3\` |

Then rescan plugins in your host. The editor needs a GPU with Direct3D 12, Vulkan or OpenGL (or a
software adapter such as WARP or llvmpipe); without one it says so, and audio still passes
through unchanged. See the [user guide](docs/USER_GUIDE.md).

## Build

Rust 1.99.0 is pinned in `rust-toolchain.toml`. On Ubuntu the editor needs X11 and OpenGL/EGL
development files:

```bash
sudo apt install build-essential pkg-config libx11-dev libx11-xcb-dev libxcb1-dev libxcursor-dev libxkbcommon-dev libgl1-mesa-dev libegl1-mesa-dev
```

```bash
cargo build --workspace --release --locked
```

```bash
cargo xtask package
```

`cargo xtask package` writes `dist/stargate-<version>-<linux|windows>-x86_64/` with checksums;
`cargo xtask install --from <that folder>` copies it into your per-user plugin folders, and
`cargo xtask abi-smoke --package <that folder>` loads the packaged binaries like a host and checks
that audio passes bit for bit. Other tools: `cargo xtask help` (fixtures, headless WAV → PNG
rendering with a manifest, visual and GPU smoke tests, benchmark, soak).

The checks every change passes are in [CONTRIBUTING.md](CONTRIBUTING.md).

## Comfort and safety

The visuals move continuously. Comfort mode (on by default) slows transitions and reduces bloom
and ripple; every engine is tested for flashing in silence. Space pauses the visuals (audio never
pauses). Photosensitivity safety is nevertheless not guaranteed.

## Licence

GNU Affero General Public License v3.0 or later; see [LICENSE](LICENSE) and
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). Packages are unsigned.
