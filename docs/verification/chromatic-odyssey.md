# Chromatic Odyssey — acceptance matrix (CO-01 … CO-12)

One row per gate of the 0.2 addendum ([Stargate-Chromatic-Odyssey-TDD.md](../Stargate-Chromatic-Odyssey-TDD.md) §13.2,
[ADR 0005](../adr/0005-chromatic-odyssey.md)). The SG-01 … SG-16 gates of [acceptance.md](acceptance.md) stay in force
and every SG test still runs. Status words as there: **PASS** (exercised by the command shown, on the environment
shown), **PARTIAL** (some required evidence exists; the rest is listed), **BLOCKED**, **NOT RUN**. Quantitative tests
prove causality, latency, gamut and geometry, not beauty: every gate that needs a person to watch and listen stays
PARTIAL until one has.

Environments: **L** (WSL2 Ubuntu 22.04, Mesa llvmpipe through `LIBGL_ALWAYS_SOFTWARE=1`) and **W** (the same machine's
native Windows 11: test executables cross-built for `x86_64-pc-windows-gnu`, run through WSL interop on the NVIDIA
GeForce RTX 3050 Laptop GPU with DX12, and on WARP). Branch `chromatic-odyssey`, from the v0.2.0 release commit
`82bec45`.

## Gates

| Gate | Requirement (short) | Evidence | Command | Env | Status |
|---|---|---|---|---|---|
| CO-01 | Audio bit-exact, latency 0, tail 0, capture and RT guards unchanged; packaged ABI on both systems; extension selectors and host events | Every SG-01/SG-02 test through the real entry points (bit patterns, block schedules, rates, hostile automation including the new parameters 25–32; no allocation in `process`); CLAP v1 session and VST3 released normalized automation keep their meaning (`released_normalized_automation_and_v1_sessions_keep_their_meaning`). Packaged binaries: `abi-smoke --package` on the Linux package (L) and the Windows package natively (W): identity, version, class IDs, latency 0, tail 0, 24 000 frames of arbitrary bit patterns bit-exact. Not run: real DAWs, validators, an MSVC build | `cargo test --workspace --locked`; `cargo xtask package [--target x86_64-pc-windows-gnu]`; `cargo xtask abi-smoke --package dist/stargate-0.1.0-<os>-x86_64` (W: `xtask.exe`) | L, W | PARTIAL |
| CO-02 | Two-scale analysis: chroma, peaks, register, novelty, events, dynamics; causal, calibrated, partition-invariant | `crates/core/tests/co02_analysis.rs` (13): level-matched tonal fixtures (±0.25 dB), chroma names notes and chords, an octave moves the register not the pitch class, equal-loudness changes fire musical changes with no level rise, a held chord or steady noise does not retrigger, inharmonic and detuned spectra get low chroma confidence, peaks are accurate and keep their slots, a gap restarts the musical path and fires nothing, features independent of block partitioning, dynamics and band attacks follow steps and bursts, every supported rate finds A4 in a bounded window, the mailbox never tears a frame, a new chord over a long tail is a change and the tail alone is not. Mutation-checked (novelty bypass, steady retrigger, …) | `cargo test -p stargate-core --test co02_analysis` | L | PASS (automated); real-music review by a person NOT RUN |
| CO-03 | Response styles, independent layers, master 0 exact, 30/60 fps equivalence, no phase jumps; measured fast and musical response | `co03_response.rs` (6): each layer follows its own time constant at 30 and 60 fps; a fast route reaches half its response within 100 ms; events fire once, survive skipped frames and never replay after a gap or resume; Audio Amount 0 removes every audio influence; speed edits never make a phase jump; a v1 state plays with the Legacy profile and a new instance does not. `co03_destinations.rs`: every applicable destination (pulse, ripple, asymmetry, complexity) is read by its engine, no factory preset has an inert route. Rendered latency for all 30 presets in the table below | `cargo test -p stargate-core --test co03_response`; `cargo test -p stargate-geometry --test co03_destinations`; `cargo xtask co-measure` | L | PASS (automated) |
| CO-04 | Continuous palette tables, legacy palettes exact, full-spectrum maps, cyclic ends, reverse, GPU sampling | `palette::tests` (4) and `co04_palette_gpu.rs`: the shader's palette lookup matches its CPU reference for every palette and mapping, and the eight classic palettes reproduce their release colours at their stops; hue sectors and white clipping per preset in the table below. Mutation-checked (wrap seam, legacy stop) | `cargo test -p stargate-geometry --lib palette`; `cargo test -p stargate-render --test co04_palette_gpu` | L, W | PASS (automated); viewing by a person NOT RUN |
| CO-05 | Engine 8 (now **Paradox**, owner redirect): portal maths, holonomy, similarity, camera continuity and clearance, visible structure and response | `co05_paradox.rs` (7): the roll portal is rigid with the right holonomy, the pose is transported through it, frame clearance (walk > 0.5, pull-back > 0.3), the recursion is a similarity with scale and twist, recursive continuity and bounds, recursive clearance (worst 1.295 > 1.0), clusters/tribar/pull-back away from doorways. GPU (`co05_paradox_gpu.rs`): the cross-halls and recursion kernels hit what the CPU twin hits on 99.9–100 % of rays. `sg07_probes`: walking through every doorway and through the recursion's re-expression changes the picture no more than an ordinary step (re-expression 0.00075 vs ordinary 1/1500 s steps ≤ 0.00105 — this sharper test found a real pop, fixed in `4891805`). All six Paradox presets meet both targets (table) | `cargo test -p stargate-geometry --test co05_paradox`; `cargo test -p stargate-render --test co05_paradox_gpu --test sg07_probes` | L, W | PASS (automated); viewing by a person NOT RUN |
| CO-06 | Gyroid: field/step/anti-tunnelling probes kept, clearance, multi-cell travel, spectral structure and colour | `co06_gyroid.rs` (3): the weaving eye stays inside half the proven clearance, the ribbon axis follows the chord balance, the camera crosses many cells and wraps by a lattice period; `sg08_fields`, `sg08_probes` unchanged and passing. "Ocean of Consciousness" in the table | `cargo test -p stargate-geometry --test co06_gyroid --test sg08_fields` | L, W | PASS (automated); viewing NOT RUN |
| CO-07 | Quasicrystal: exact tiling, diagonal regression, towers under the camera, audio waves | `co07_quasicrystal.rs` (5): the hierarchy labels exactly the tiles of the plain substitution, both halves of a rhomb share districts and orientation class, districts are the same wherever the patch is generated, towers stay under the gliding camera; `sg08_tilings`, `sg08_probes` (rasterized tiling = CPU tiling, edge glow only on edges). "Crystalline Apocalypse" in the table | `cargo test -p stargate-geometry --test co07_quasicrystal --test sg08_tilings` | L, W | PASS (automated); viewing NOT RUN |
| CO-08 | Curvature Well, Spherical Continuum, Chaotic Attractor: invariants kept, richer motion and response | `co08_secondary.rs`: the well camera stays clear and crosses the throat only at the sphere; `sg06_*`, `sg08_lensing`, `sg08_attractors`, `sg08_probes` unchanged and passing; no silence strobing (`sg09_reactivity`). Their presets in the table | `cargo test -p stargate-geometry --test co08_secondary` | L, W | PASS (automated); viewing NOT RUN |
| CO-09 | Kaleidoscopic Infinity, 3 variants: exact dihedral symmetry, centre, bounded transitions, response | `co09_kaleidoscope.rs` (3): rotation and reflection invariance at 18 000 points for every variant, order and twist; finite centre and N matters; N in 3…24, hysteresis, fades ≤ 49 frames, musical steps. `co09_kaleidoscope_gpu.rs`: the kernel draws the twin's field on 100 % of pixels for every variant. Mutation-checked (fold mirror, kernel fold, hysteresis) | `cargo test -p stargate-geometry --test co09_kaleidoscope`; `cargo test -p stargate-render --test co09_kaleidoscope_gpu` | L, W | PASS (automated); viewing NOT RUN |
| CO-10 | Cosmic Odyssey, 4 variants: deterministic bounded streaming, recentring, reverse, occlusion, near plane, regions, speed, 20–40 s demonstration, comfort | `co10_cosmic.rs` (8): seeded deterministic chunks bounded per tier; every body, asteroid and star clears the axis over 600 chunks × 3 seeds × 4 variants, 60 000 random forward/back steps never leave the camera in a throat; two hours of Relativistic Flight (3.5·10⁶ units) keep every uploaded coordinate below 1500 with an exact seam at every window shift; reverse travel returns to identical chunks; speed smooth, signed, bounded and zero at Travel 0; surges respect the 4 s cooldown; a 30 s flight crosses ≥ 3 regions and ≥ 2 kinds of object for every variant (3–6 measured); ray casts. `co10_cosmic_gpu.rs`: bodies, rings, disks and tumbling asteroids with their depth order match the CPU ray casts (99.9–100 % of 25 098 surface, 1 774 asteroid and 584 overlap pixels). `sg09_reactivity`: no strobing in silence (pulsing 0.03–0.36 < 0.5). Demonstration: [cosmic-odyssey-traversals.png](screenshots/co/cosmic-odyssey-traversals.png), 30 s of each preset from a chord fixture. Mutation-checked (7) | `cargo test -p stargate-geometry --test co10_cosmic`; `cargo test -p stargate-render --test co10_cosmic_gpu`; `cargo xtask render --preset "Warp Drive" …` | L, W | PASS (automated); viewing NOT RUN |
| CO-11 | ≥ 26 presets, previews, controls, applicability, v1 states and presets, unchanged 24 mappings, extension keys, v2 round trip | 30 factory presets (`presets::tests`: every engine has one, routes valid, names unique, the 16 release names first in order); `co11_compat.rs`: the 24 released descriptors and normalized mappings are unchanged, v1 documents of the release load to the same values (fixtures in `crates/core/tests/fixtures/v1`; the one documented exception: step 8's text now reads "Paradox", and both names parse); `state::tests` (v2 round trip, v1 migration, invalid documents rejected atomically); adapters (CLAP v1 session, VST3 normalized automation). Not run: gesture and state behaviour in a real host | `cargo test -p stargate-core`; adapter tests as CO-01 | L, W | PARTIAL |
| CO-12 | Real frames for all engines, variants and presets, metrics and baselines, full suite, mutations, bench, soak, packages, honest manual gates | Full suite at `055fb97`: 219 tests, 0 failed, none skipped (fmt, clippy Linux and Windows-gnu clean); mutation check at `46cbe79`: 59/59 killed ([mutation.md](mutation.md)); co-measure of all 30 presets against the v0.2.0 baseline (table below); visual smoke of 85 setups (55 engine variants, 30 presets) with [contact sheets](visual-manifest.md) and the 0.2 sheets in [screenshots/co/](screenshots/co/); bench on the RTX 3050 (native), Intel UHD and llvmpipe, and a 30-minute soak with scene and palette changes ([bench.md](bench.md)); packages for both systems with checksums and ABI smoke ([PROGRESS.md](../../PROGRESS.md)). Not run: viewing and listening by a person, real DAWs, validators, an MSVC build, the release dry run | `cargo test --workspace --locked`; `python3 scripts/mutation_check.py`; `cargo xtask co-measure`; `cargo xtask visual-smoke --all-scenes`; `cargo xtask bench`; `cargo xtask soak --minutes 30`; `cargo xtask package` | L, W | PARTIAL |

## Musical response per preset

`cargo xtask co-measure` renders each factory preset twice over the same matched-time sequence, varying only the
input (equal-RMS chord A → B, note change, equal-energy inharmonic change, +12 dB dynamics, silence → chord, Audio
Amount 0), at 192×108, 30 fps, Medium, llvmpipe. Colour target: OKLab ΔE ≥ 0.03 on ≥ 20 % of visible pixels (peak
frame of a 3 s window); structure target: a control moved ≥ 3 % of its range and ≥ 1 textured block displaced ≥ 4 %
of the width. "Base" is the same preset at v0.2.0 (`co-baseline.json`; "new" for presets added in 0.2). Latency:
first meaningful response after the event, p50 / p95 over 8 events (bit-identical PCM until each event). Log:
[logs/co-all-presets.json](logs/co-all-presets.json).

Measured at `46cbe79` ([logs/co-all-presets.json](logs/co-all-presets.json)); "Signal from Europa" re-measured at
`055fb97` after its onset routes ([logs/co-europa-055fb97.json](logs/co-europa-055fb97.json)). C = colour target met,
S = structure target met, · = not met; "Note", "Inharm." and "+12 dB" are the equal-RMS note change, the equal-energy
inharmonic change and the dynamics step. Presets in the Drone style (Alien Ocean, The Geometry of Silence, Before
Creation, Interstellar Liturgy, The Last Star, Beyond Spatial Intuition) are not held to the Balanced/Performance targets
by the contract; they are measured all the same. Hue sectors count the saturated hues of the last frame (classic palettes
are narrow by design; the full-spectrum presets show 8–12).

| Preset | Chord: ΔE share (base) | chroma share | moved 4 % | control | targets C/S | Note C/S | Inharm. C/S | +12 dB C/S | Onset p50/p95 ms | Chord p50/p95 ms | Hue sectors | White clip |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Beyond the Infinite | 0.17 (0.12) | 0.00 | 0.01 | 0.115 | ·S | CS | CS | CS | 17 / 24 (8/8) | 189 / 200 (8/8) | 3 | 0.000 |
| Signal from Europa | 0.78 (0.63) | 0.71 | 0.11 | 0.043 | CS | ·· | ·· | CS | 17 / 24 (8/8) | 150 / 157 (8/8) | 1 | 0.000 |
| Recursive Revelation | 0.16 (0.07) | 0.04 | 0.10 | 0.099 | ·S | ·S | ·S | CS | 33 / 40 (8/8) | 96 / 107 (8/8) | 1 | 0.000 |
| Impossible Cathedral | 0.79 (0.03) | 0.33 | 0.13 | 0.094 | CS | CS | CS | CS | 13 / 18 (8/8) | 76 / 96 (8/8) | 3 | 0.000 |
| Euclid Was Wrong | 0.67 (0.00) | 0.44 | 0.57 | 0.099 | CS | CS | CS | CS | 33 / 40 (8/8) | 96 / 107 (8/8) | 3 | 0.000 |
| No End to the Horizon | 0.72 (0.02) | 0.22 | 0.59 | 0.099 | CS | CS | CS | CS | 14 / 22 (8/8) | 96 / 107 (8/8) | 3 | 0.000 |
| The Fourth Coordinate | 0.59 (0.06) | 0.12 | 0.17 | 0.131 | CS | CS | CS | CS | 81 / 92 (8/8) | 130 / 140 (8/8) | 1 | 0.000 |
| The Non-Orientable Universe | 0.30 (0.01) | 0.05 | 0.03 | 0.131 | CS | CS | CS | CS | 18 / 30 (8/8) | 96 / 107 (8/8) | 2 | 0.000 |
| Klein Paradox | 0.15 (0.00) | 0.01 | 0.04 | 0.131 | ·S | CS | CS | ·S | 35 / 42 (8/8) | 96 / 107 (8/8) | 2 | 0.000 |
| Stairway to Nowhere | 0.36 (0.00) | 0.31 | 0.76 | 0.131 | CS | CS | CS | CS | 14 / 22 (8/8) | 96 / 107 (8/8) | 5 | 0.000 |
| A Strange Attractor Called Home | 0.97 (0.01) | 0.00 | 0.11 | 0.066 | CS | CS | CS | CS | 14 / 22 (8/8) | 96 / 107 (8/8) | 1 | 0.000 |
| Alien Ocean | 0.39 (0.00) | 0.11 | 0.30 | 0.008 | C· | C· | C· | CS | 17 / 24 (8/8) | 96 / 107 (8/8) | 1 | 0.000 |
| The Geometry of Silence | 0.38 (0.01) | 0.00 | 0.02 | 0.029 | C· | C· | C· | C· | 17 / 24 (8/8) | 96 / 107 (8/8) | 0 | 0.000 |
| Well of Eternity | 0.26 (0.00) | 0.07 | 0.23 | 0.115 | CS | CS | CS | CS | 14 / 22 (8/8) | 96 / 107 (8/8) | 3 | 0.000 |
| Before Creation | 0.11 (0.03) | 0.00 | 0.01 | 0.154 | ·S | ·S | ·S | CS | 76 / 81 (8/8) | 96 / 107 (8/8) | 0 | 0.000 |
| Interstellar Liturgy | 0.96 (0.00) | 0.70 | 0.68 | 0.110 | CS | CS | CS | CS | 76 / 81 (8/8) | 96 / 107 (8/8) | 3 | 0.000 |
| Ocean of Consciousness | 0.99 (new) | 0.94 | 0.51 | 0.197 | CS | CS | CS | CS | 14 / 22 (8/8) | 81 / 89 (8/8) | 9 | 0.000 |
| Crystalline Apocalypse | 0.58 (new) | 0.47 | 0.12 | 0.197 | CS | CS | CS | CS | 14 / 22 (8/8) | 68 / 80 (8/8) | 5 | 0.000 |
| Eternal Ascent | 0.47 (new) | 0.44 | 0.78 | 0.164 | CS | CS | CS | CS | 14 / 22 (8/8) | 96 / 107 (8/8) | 8 | 0.000 |
| Gravity Has No Authority | 0.77 (new) | 0.68 | 0.51 | 0.164 | CS | CS | CS | CS | 14 / 22 (8/8) | 96 / 107 (8/8) | 10 | 0.000 |
| The Architecture of Madness | 0.23 (new) | 0.20 | 0.83 | 0.149 | CS | CS | CS | CS | 14 / 22 (8/8) | 96 / 107 (8/8) | 6 | 0.000 |
| The Recursive Universe | 0.55 (new) | 0.48 | 0.24 | 0.164 | CS | CS | CS | CS | 13 / 18 (8/8) | 94 / 107 (8/8) | 7 | 0.000 |
| Beyond Spatial Intuition | 0.25 (new) | 0.22 | 0.71 | 0.196 | CS | CS | CS | CS | 17 / 24 (8/8) | 96 / 107 (8/8) | 5 | 0.000 |
| Chromatic Revelation | 0.98 (new) | 0.85 | 0.16 | 0.149 | CS | CS | CS | CS | 13 / 18 (8/8) | 96 / 107 (8/8) | 8 | 0.000 |
| The Universe Folding | 0.92 (new) | 0.86 | 0.28 | 0.164 | CS | CS | CS | CS | 14 / 22 (8/8) | 94 / 105 (8/8) | 12 | 0.000 |
| Through the Looking Glass | 0.98 (new) | 0.74 | 0.40 | 0.149 | CS | CS | CS | CS | 13 / 18 (8/8) | 94 / 107 (8/8) | 9 | 0.000 |
| Beyond Andromeda | 0.72 (new) | 0.37 | 0.24 | 0.099 | CS | CS | CS | CS | 17 / 24 (8/8) | 59 / 67 (8/8) | 8 | 0.000 |
| Warp Drive | 0.97 (new) | 0.79 | 0.52 | 0.090 | CS | CS | CS | CS | 13 / 18 (8/8) | 35 / 44 (8/8) | 9 | 0.000 |
| The Last Star | 0.78 (new) | 0.20 | 0.31 | 0.118 | CS | CS | CS | CS | 17 / 24 (8/8) | 96 / 107 (8/8) | 4 | 0.000 |
| Through the Singularity | 0.79 (new) | 0.35 | 0.31 | 0.099 | CS | CS | CS | CS | 17 / 24 (8/8) | 59 / 64 (8/8) | 5 | 0.000 |

Chord change: 26/30 meet the colour target, 28/30 the structure target, 24/30 both, 30/30 at least one.
Audio Amount 0: chord-change frames identical to silence for every preset: True.

