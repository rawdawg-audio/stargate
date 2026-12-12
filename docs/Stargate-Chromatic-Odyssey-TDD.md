# Stargate 0.2 — Chromatic Odyssey
## Technical design addendum and implementation / review contract

**Repository:** [rawdawg-audio/stargate](https://github.com/rawdawg-audio/stargate)  
**Date:** 2026-12-12 · **Status:** proposed follow-up milestone, not implementation or measured results.  
**Companion:** [ADR 0005](adr/0005-chromatic-odyssey.md) (architectural decision and compatibility contract).  
**Recorded:** added to the repository unchanged except for these header links, on branch `chromatic-odyssey` from `82bec45` (= release `v0.2.0`). Acceptance record: [verification/chromatic-odyssey.md](verification/chromatic-odyssey.md).  
**Baseline:** the existing `Stargate-TDD.md`, `AGENTS.md`, `PROGRESS.md`, current repository state and SG-01…SG-16 acceptance matrix. This is an additive, owner-requested design change, not a rewrite of the original contract. Preserve old invariants; explicitly supersede the narrow initial art direction, palette and catalogue limits only where specified below.

## 1. Objective

Stargate currently renders scientifically meaningful geometry, but its visuals do not respond strongly enough to playing notes/chords dynamically, and several scenes look like static mathematical demonstrations. The milestone upgrades it from a geometry visualizer to a **musically expressive, psychedelic audiovisual instrument**. A sustained inharmonic drone should slowly unfold a world; a new note or chord, even at the same RMS, should visibly reorganize it; a short attack or accent should produce a prompt local response without inducing a full-screen flash.

Primary journey: play Mandelbrot (or an arbitrary synth) → optional Event Horizon → Stargate → hear exactly the same audio → observe changes driven by the actual spectrum, notes, harmony and dynamics. Experiment with response styles and full-spectrum palettes, explore lively scenes or traverse interstellar space. Works with monophonic, polyphonic, atonal, microtonal, inharmonic and nonmusical input. No assumption that the input is conventional tonal music.

**Owner priorities, in order:**
1. Stronger, faster, multiscale **musical** reactivity across the whole catalogue, including equal-loudness changes.
2. Color-transfer-function system spanning the visible spectrum, with bright saturated psychedelic maps and meaningful mapping of geometry/audio variables. ParaView is conceptual inspiration, not a GUI to copy.
3. Major art and motion improvements: **Impossible Cathedral, Gyroid Ocean, Quasicrystal**.
4. Significant polish: **Curvature Well, Spherical Continuum, Chaotic Attractor**.
5. Two new distinct engines and presets: **Kaleidoscopic Infinity** and **Cosmic Odyssey**.
6. Retune other presets and maintain the existing slow ambient options; do not replace everything with hyperactive visual noise.

**Non-goals:** audio resynthesis, pitch correction, exact transcription of arbitrary mixed/polyphonic audio, physical cosmology/numerical relativity, external assets, arbitrary shader scripting, ray-traced global illumination at unlimited cost, infinite world allocation, DAW changes, new graphics frameworks, rewriting existing engines, external release/push. A standard independent CLAP/VST3 effect remains the product.

## 2. Current implementation: evidence and root causes

The following findings are from the inspected default branch, not assumptions about a local checkout. Reconfirm against the exact starting SHA.

| Existing path | Observed behavior | Why it matters |
|---|---|---|
| `crates/core/src/analysis.rs` | Stereo-power FFT, 2048/4096/8192 samples, 1/4 hop, 7 bands, YIN single-pitch candidate; onset requires spectral novelty **and** level increase >1.5 dB | Equal-RMS chord changes can evade onset; one gated pitch cannot encode a chord. At 48k the 23.4 Hz bin spacing is insufficient for reliably separating adjacent bass notes. |
| `crates/core/src/modulation.rs` | 21 sources, 14 destinations, 12 routes; dB level maps using -72..-6 dB; pitch maps a single confidence-weighted register; each route smooths again | Many notes share broad bands, confidence collapses on chords, normalization may leave modest perceived contrast and extra filtering blurs change. |
| `crates/core/src/sim.rs` | features attack 0.12 × Responsiveness, release Responsiveness (default 2.5 s); route exponential filtering after feature smoothing | Cascaded low-pass filters with 1–4s route defaults erase short musical changes. Slow movement is useful for ambient, not the only factory experience. |
| `crates/core/src/presets.rs` | Many amount 0.15–0.4 routes with 1–4 s response. Geometry of Silence motion 0.08, travel 0.03. Stairway to Nowhere monochrome palette + bloom 10. Alien Ocean green-only palette, travel 0.15. | These explicitly favor restraint, not vivid performance. The factory preset called Impossible Cathedral actually selects IfsCathedral; Stairway to Nowhere is the portal engine. Improve both where relevant without conflating geometry. |
| `crates/geometry/src/palette.rs`, `shaders/prelude.wgsl`, `uniforms.rs` | 8 palettes × 4 linear-RGB stops, global hue rotation and warm/cold tint | Narrow gradients with limited spatial chromatic variation. Hue rotation of a muted gradient doesn't create a full-spectrum field. |
| `crates/geometry/shaders/{portals,gyroid,quasicrystal,curvature_well,spherical,attractor}.wgsl` | Existing legitimate geometry kernels, primitive/material shading, geometry-specific audio inputs | Keep math and probe paths intact; build a more elaborate visual layer and motion on top. |
| `crates/render/tests/sg09_reactivity.rs` | synthetic low/high/silence FeatureFrames at 100% audio amount, reset feedback, small still images, mean absolute luma difference >0.3/255 | A smoke test, not musical usefulness. Does not exercise factory routing with continuous real PCM/chord changes, matched-time motion controls, or isoluminant color differences. Do not call its pass evidence of expressive visuals. |
| `crates/core/src/params.rs`, `state.rs` | Scene (host ID 1) is linear enum 0..12; Variant (2) 0..15; Palette (17) 0..7; VST3 uses normalized mappings; plain state v1 | Increasing enum maxima in place changes the meaning of old normalized host automation. Preserve IDs, ranges and mappings using ADR extension selectors and v1 migration. |

Current numerical, ABI and geometry gates are valuable. Do not delete them. Run and record baseline and post-change results under equivalent conditions. Repository evidence at inspection included exact passthrough, 153 tests and 45 detected mutations; SG-15 real host/validators still NOT RUN and some platform/CI/visual gates open. Re-read latest files, do not reproduce old statuses as current facts.

## 3. Non-negotiable invariants

- Audio output remains bit-for-bit input for both formats, in-place/separate, signed zeros and arbitrary f32 bit patterns; latency/tail zero. No FFT/allocation/free/lock/log/I/O/GPU/UI/thread management on process/reset. Capture behavior and worker lifecycle unchanged in principle. No additional audio buffering or sidechain needed.
- All 13 existing engines/variants, fidelity labels, CPU math and GPU probe invariants retained. New engine IDs 13 and 14 appended, not renumbered. Original 24 host parameter IDs, value domains, formulas and VST3 normalized mapping preserved. No existing preset/state silently remapped. Follow ADR.
- Production live, headless and tests share actual analyzer, simulation, renderer, shader code. Fast response is not allowed to introduce random frame-rate-dependent motion. Timestamped feature state, no use of future audio, seeded geometry.
- No new shader code in audio path. Existing native wgpu/baseview/egui stack; no compute-only solution (current GL adapter has no compute). Preserve downlevel renderable backend support and honest fallbacks.
- Comfort on by default; motion and chromatic transitions can be vivid without uncontrolled rapid full-frame luminance alternation, abrupt camera acceleration, strobing or abrupt full-field hue swapping. Test real loud and percussive audio, not only silence. Comfort measures are not medical certification; explicit pause and reduced-motion controls remain.
- Stable bounded CPU/GPU resources; no hidden automatic quality downgrade; explicit tier permitted. Device loss, no GPU, resize, minimized/closed editor, bypass and multi-instance state stay safe. Original acceptance gates must continue to run or honest status documented. No publication without authorization.

## 4. Analysis pipeline: two timescales, expressive features

### 4.1 Signals and timebase

Retain existing calibrated 7-band/FFT/YIN features. Add bounded fast onset/dynamics and musical spectral descriptor analysis **inside the non-RT analyzer worker**, shared with headless. Reuse existing FFT data and left/right power, avoid duplication per frame where not necessary. At 48 kHz:
- Fast path: existing 2048-sample Hann FFT / 512 hop (~42.7 ms window, ~10.7 ms cadence); add short-window envelope and band-delta tracking. Avoid >1 hop extra delay. Fast attack events and envelope timestamped at analyzed sample boundary.
- Musical path: 8192-sample window (~171 ms) and hop 1024–2048 (~21–43 ms), separate bounded buffers and preplanned FFT/scratch. Precision and latency trade-off documented. May use a tested anti-aliased decimation to a fixed ~48k analysis rate for higher rates; otherwise rate-scaled FFT sizes capped at 32768, with benchmark/coverage at 44.1, 48, 96, 192 (and every supported rate). Low sample rates clip usable bandwidth. No hidden resampling of routed audio. Long-window frame becomes valid only after contiguous real samples are available; fast path remains active immediately.
- Both paths use stereo power (not summing L+R) so antiphase doesn't cancel; no real-time host MIDI assumptions. Worker publishes latest complete snapshots including fast/long validity, measured lag and absolute sample indices, epoch/generation. Atomic mailbox must be extended coherently (inspect existing seqlock word packing and ordering, capacity, tests), no torn vector; consumer does not block audio.
- A discontinuity resets windows, history, peak trackers, harmonic novelty and pending attack envelopes separately. Do not classify first complete spectrum as a change. Stale input/inactive/bypass decays to neutral. Silence gate measured on unadjusted signal; no AGC that pumps noise.
- All outputs finite and normalized or explicit physical units. Fixed sizes (12 chroma classes, max 8 salient peaks, 7 band envelopes, capped octave bins). No arbitrary per-track heap growth.

### 4.2 New features

| Feature | Definition and use |
|---|---|
| Fast RMS/peak and positive energy delta | short attack/release envelopes and dB changes relative to recent baseline; drive local displacement, acceleration and material emission without collapsing into brightness alone. Retain absolute dynamics. |
| Fast per-band envelopes and positive band deltas | fast attack ~20–50ms / release ~80–200ms; independent bass/high events, continuous movement. |
| Spectral flux (gain invariant) | existing normalized flux retained; distinguish broadband onset from redistribution of spectral energy at matched level. |
| Harmonic/spectral novelty | cosine or Jensen–Shannon distance of normalized long-window descriptor vs smoothed reference; no required RMS rise. Derive low vs high confidence; smoothing/refractory/hysteresis to stop repeated triggers under sustained note. Also expose continuous change signal, not just events. |
| Chroma vector [12] | distribute long-window peaks or log-frequency energy into nearest semitone classes by fractional weight in MIDI coordinate 69+12log2(f/440); fold octaves and normalize total only above calibrated energy threshold. Do not force discrete note names; reduce confidence for diffuse/inharmonic spectra. Apply bounded harmonic weighting/whitening; test octave invariance and realistic partials. |
| Spectral peaks [≤8] | deterministic local maxima, parabolic sub-bin interpolation (where valid), frequency Hz, energy/relative salience, stable track IDs or deterministic rank, confidence and bounded age; merge over-resolution ties, avoid pretending partials are played notes. Frequency in range and stable identity during crossings; empty/decaying when invalid. |
| Spectral register distribution | low/mid/high log-frequency or octave-band energy fractions; mean log frequency, spread/entropy; use depth/layer mix and phase progression. Distinguish A3 vs A4 even when chroma matches. |
| Polyphonic pitch salience (lightweight, bounded) | optional within required chroma/peak analyzer: harmonic-summation or constant-Q-like scoring across fixed candidate bins with harmonic support and subtraction/penalties for octaves. Expose reliable saliences and confidence rather than claim exact multi-pitch transcription. No ML runtime, no chord-label UI required. |
| Dynamic accent / transient | existing rise-based onset remains for percussive use; novelty-driven music event detects equal-energy spectral/chroma changes independently. Events have monotone bounded sequence + envelope; visual consumer sees short events even if it skips worker frames (no per-event unbounded queue). |
| Spectral evolution | fast novelty plus legacy long trend; slow layer follows tails without swamping fast layer. |

Chroma is an artistic descriptor, not a guaranteed chord decoder. A microtonal note may split across two bins; inharmonic sounds should primarily drive spectral peak/log-frequency routes. Event Horizon's tail makes exact note identification fundamentally ambiguous from wet stereo; the system uses every useful actual spectral change and confidence, not inferred MIDI. If user wants crisp direct sensitivity they can place before reverb; after reverb visual response follows the wet signal, which is intentional. No separate direct MIDI requirement in this milestone.

### 4.3 Feature mapping and calibration

Normalize finite dB signals with explicit floor and ceiling and a tunable sensitivity; preserve absolute dynamics (no per-frame peak normalization of all controls). Gain-independent chroma/novelty normalized separately. Separate source **presence** and **change**. For fast features choose response time based on actual desired perceptual latency, not one global filter plus another on every route. Include diagnostic fast/musical/slow levels, current features, validity/confidence and route activity.

Input fixture acceptance:
- existing SG-03 pass, including antiphase, silence, nonfinite, block partitioning and original YIN confidence tests;
- deterministic equal-RMS A3→D4→F♯4 and octave-shift fixture, low/upper note changes, C minor→E♭ major→G major (voices/registration documented), sustained common tone with one added interval, equal-energy inharmonic dyad→cluster, detuned/quarter-tone sweep, percussive bursts, crescendo/decrescendo and long synthetic reverb-tail fixture;
- chroma matches expected dominant classes for clean isolated notes/chords within documented time/frequency resolution, extent of contamination/missed peaks reported. Test reference harmonic spectra and close-note ambiguity rather than demand impossible exact separation;
- equal-RMS chords produce a musical-change envelope and changed chroma/peak descriptors even with no RMS rise; steady held chord does not continuously retrigger; gaps do not trigger; long-window validity after startup and stale/bypass tested;
- compare calibrated dynamics at -36/-24/-12/-6 dBFS and two nonadjacent note/peak stimuli, preserving distinctions; measure actual p95 feature-to-visual latency, not just timestamp labels.

## 5. Simulation and visual modulation: two rates plus atmosphere

### 5.1 Response profiles

Use a shared profile selector: **Legacy**, **Drone**, **Balanced**, **Performance**. Legacy reproduces old feature + route smoothing for v1 sessions; Drone remains smooth. Balanced is the new factory default, Performance explicitly faster. Rates below are starting design targets, tune after real fixture renders; never silently reinterpret old state.

| Layer | Balanced target | Performance target | Drone target | Primary destinations |
|---|---|---|---|---|
| Fast | 20–100ms attack, 80–250ms release | 10–60ms / 60–150ms | 80–200ms / 0.4–1s | local ripples, material accents, wave speed |
| Musical | 100–350ms attack, 0.3–0.8s release (plus full window availability) | 80–200ms / 0.2–0.5s | 0.5–1.5s / 2–4s | color composition, deformation, geometry, motion |
| Atmosphere | 2–8s | 1–5s | 4–15s | camera path, world density, light depth, evolution |

Existing Responsiveness (ID 4) still operates over the same range/mapping. Legacy semantics untouched. In other profiles use it as a time-scale multiplier with documented clamp, so lower value faster and higher slower. Do not filter fast features by 2.5s then route by another 2.5s. Define exactly one dominant time constant for each path (target envelope + optional intentional slower route); route response remains meaningful, manual long settings valid. Exponential smoothers in seconds; measure at 30/60 fps. New pitch/chroma distributions normalized, interpolate circular phase/hue by shortest path or stable angular vector. Pause freezes all simulation phases/history; resume uses latest features without catch-up jump.

### 5.2 Sources, destinations, and controls

Keep source/destination JSON keys append-only and existing route limits unless profiling/ADR warrants a small bounded increase. Append sources like FastRms, Dynamics, HarmonicNovelty, SpectralChange, SubAttack, BassAttack, HighAttack, Register, ChromaSpread, PeakSpread (exact names documented); 12-element chroma and up to 8 peaks additionally direct vector bindings for scene/palette fields, gated by master amount. Add destinations ColorPhase/ColorSpread, LocalPulse/LayerEnergy and TravelAcceleration where distinct; existing Travel, Rotation, Scale, Density, Ripple, Deformation, Symmetry, Exposure carry most uses. Never expose a destination with no scene effect. All routes deterministic signed amount, polarity/curve, applicability checks, finite sum + clamp. No circular dependencies.

Rebalance global master Audio Amount and factory routes to achieve obvious shifts while preserving parameter headroom. At 0, **every** audio influence (including direct palette, movement, chroma, peaks, event-driven environments) = 0; autonomous motion allowed. Bypass/idle behavior and exact pass unchanged. Preset: 4–10 genuinely meaningful routes, no all-effects-to-exposure. Use fast/local accents plus musical structural and chromatic change; slow drone tails preserve long timebase.

Motion should be an integrated velocity/phase, not `time × instantaneous speed` (jumps at parameter changes). Use bounded dt and smooth acceleration/deceleration, scene-safe recentering. Every new autonomous phase, camera path, wow/rotation, palette cycle and feedback motion responds to existing Motion, Travel, pause and Reset semantics. A motion value 0 stops autonomous temporal evolution for static inspection; audio-reactive changes still occur unless paused or audio amount 0. Preserve documented scene-specific travel behavior in Legacy mode. Do not strobe on beat; local ripples, color waves, geometry travel and visible parallax are better.

### 5.3 Performance style UX

- Simple controls: Motion, Travel, Audio Amount, Reactivity, **Response Style**, **Palette**, **Color Motion**, **Color Mapping**, **Saturation**. Advanced matrix remains, direct vector bindings documented and visible in a compact indicator.
- Optional camera steering existing drag/pan mechanisms; no complex keyframe editor. Keep comfort/pause accessible. High-speed cosmic preset explicitly user-selected. Comfort retains visually fast optic flow indicative of great speed via distant streaks, reduces near-field movement and abrupt roll.
- Every control affects actual rendering in applicable modes; disabled with reason otherwise. Preset change atomic host gesture update, no surprise fullscreen or license/publisher changes.

## 6. Color system: continuous transfer maps, not tinting

### 6.1 Representation, color space, controls

Preserve legacy palette IDs 0..7, stops and output under Legacy selector/mode. Add extension selector as ADR, no old normalized automation remap. Implement a single shared LUT/transfer implementation used by all engines. 256 samples × RGBA (or 128 if justified), generate once per palette; linearly interpolate in linear light at sample time; design perceptually in OKLab/OKLCH or explicit sRGB hue stops converted to linear RGB with gamut-safe chroma reduction. Include endpoint/clamp and cyclic repeat modes; no hue seams. Use a bounded texture or compact table with actual cross-backend format/filter validation including fallback; update on palette/config change, not every frame. Render linear HDR through existing tone mapping; avoid clipping saturated highlights into white. Separate color from scalar emission: vibrant hue diversity without brightness flashing.

Add required maps:
- **Full Spectrum:** violet → blue → cyan → green → yellow → orange → red, continuous; vivid display-gamut approximation, not literal wavelength reproduction.
- **Plasma:** violet/magenta/orange/yellow (original equivalent gradient; use exact third-party palette tables only with license/attribution).
- **Turbo-inspired:** blue/cyan/green/yellow/orange/red; original stops, not claim exact Turbo if not copied.
- **Inferno-inspired:** dark violet/red/orange/yellow.
- **Iridescence:** periodic rainbow with seamless repeated phase.
- **Cosmic Aurora:** indigo/violet/magenta/cyan/gold.
- **Psychedelic Cycles:** multiple seamless spectral repetitions across selected spatial variable.
- Optional **Chromatic Split** is a *post effect* (not a colormap): bounded RGB offset/aberration, default off/low, pixel-scaled and comfort-limited, no geometry distortion claimed as mathematical.

Palette UI renders actual large color gradient strips and names; selection previews real transfer. Preserve scientific maps and neutral monochrome choices. New controls: Color phase/cycle speed (signed, 0 static), saturation 0..100%, map source enum (Native/Geometry/Depth/Velocity or Flow/Spectrum/Hybrid as applicable), spectral influence 0..100%, reverse toggle. Hue control retained. For new maps, cycle phase accumulated dt, never jumps from speed edits. Map source per engine: spatial scalar (distance, iteration, orbit trap, tile hierarchy, material or geodesic distance); spectral mode spreads multiple peaks/chroma across distinct spatial regions rather than globally averaging. Use 12 pitch-class colors and peak frequency mapped into continuous palette coordinates, with log-frequency register and energy controlling spatial weight; in weak-confidence inharmonic input use peaks/entropy fallback. Separate position/phase from brightness. Native palette unchanged for v1. Shader should use a common function with bounded scene-provided scalar and optional local spectral coordinate; legacy path still available and probes independent of material.

### 6.2 Visual requirements

- A single frame in Full Spectrum or Psychedelic mode must be capable of showing violet, blue, cyan, green, yellow and red concurrently, not simply tint a whole object from blue to purple. Use spatial gradients, field/edge colors, orbit/velocity, multiple frequency bands, layered fog and material contrast.
- Palette progression continuous, nonnegative finite output, gamut handling documented; sampled gradients correct across endpoints, wrap and reverse, actual GPU palette probes. When color control reverses, same scalar maps oppositely; cycling changes color without violating clock pause; equal-luma hues distinguished in test.
- Color effects should integrate depth and lighting. Saturation and bloom preserve shape and black levels. No rapidly flashing rainbow background as shortcut.
- Retain identity of previous presets where explicitly Legacy/Drone. New factory presets favor vivid maps and full-color performance.

## 7. Highest-priority geometry reworks (three engines)

The production code and its CPU/GPU mathematical probes remain authoritative. Separate geometric invariants from material/camera quality. Preserve probe modes (no fog/bloom masking intersections, exact expected ray hit/depth and adjacency). Add visual layer without changing truth labels or faking the underlying topology.

### 7.1 Impossible Cathedral (portal engine, ID 8)

Current: a chart glued by rigid portal transforms, ascending four-flight staircase and two-right-turn loop; correct nonidentity holonomy but visually plain. Note the existing factory named Impossible Cathedral is the IFS scene ID 3; also polish that preset's fractal material and route strength but don't convert it into ID 8 silently.

Target: **Cathedral of the Fifth Dimension** — enormous interlinked chambers, luminous columns, floating or inverted staircases, portal sightlines and visually obvious contradiction. Some architectural features remain Euclidean locally; nonphysical global topology comes only from declared portal identifications.

- Keep existing rigid portal transforms and cap (≤6 traversals), inverse tests, camera-continuity and stair SDF tests. Add a distinct optional variant for monumental cross-oriented halls: 90°/180° frame rotational connections, up-vector transported with the pose, visible inverted/suspended flights or connected chambers. Exact source/destination dimensions and seam clearance tested. If adding a portal graph edge changes existing variant invariant, implement in new variant, not replace baseline. No shader recursion or unwinding cap. Rigid transforms applied consistently to camera, ray, local lights and material coordinate/chart identity where appropriate. All modeled decorative geometry within safe distance bounds, no clipping or hallway false hits.
- Larger vistas, architectural silhouette (ribbed arches, patterned columns, layered halls and suspended bridges), procedural tracery/rose-window patterns and emission. Use analytic geometry or bounded repeated primitives; no texture assets. Glimmering spectral “stained glass” light regions, materials colored by distance along hall and portal/chart transitions. Local light pools, soft fog and volumetric-looking shafts via analytic bounded distance fog or few-sample approximation; label artistic lighting. Distinct near/mid/far depth cues.
- Camera glides above staircases, banks gradually, looks through a portal and crosses it; show same vista pre/post without obvious cut, upward/downward motion and orientation changes. Rework mostly uniform corridor framing. Use deterministic path and collision clearance across *all* reactive parameter combinations; ensure pose not inside walls. Full-frame roll slow/comfort-gated, no teleport cut to unrelated spaces.
- Fast note accents send a pulse across columns/ribs; low band changes scale of safe ornamentation/lighting, spectral novelty changes stained-glass pattern phase/portal region lighting, chord peaks color separate surfaces; strong dynamics accelerate travel or ripple geometry within safe bounds. Portal topology/steps count not driven chaotically each frame; smooth geometry-safe changes or visual-only materials preserve seam and SDF.
- Retune Stairway to Nowhere (existing name, keep state compatibility), add new vivid preset. Acceptance: sequence shows ≥2 distinct landmarks and at least one mathematically verified portal crossing/closed contradictory loop; apparent movement, color change, no wall hit/camera stuck, no seam flash at slow and fast profiles. Render comparison against baseline.

### 7.2 Gyroid Ocean (ID 10)

Current: conservative level-set marching of gyroid and Schwarz P/D surfaces, helicoid, often reads as one smooth flat green wall.

Target: **Ocean of Consciousness** — immersive movement through endless interconnected, bioluminescent periodic labyrinths.

- Preserve exact scalar fields and conservative Lipschitz step bounds, bisection/tolerance and anti-tunnelling tests. Guard morphs, thickness and scale; if visual-only normal/material displacement not true geometry call it so. Geometry movement uses safe level/phase shifts, global periodic translations/rotations and thickness rather than arbitrary unbounded warp. Keep gyroid/P/D/helicoid variants.
- Procedural iridescent walls, ribbons of emission that travel continuously along field phase, specular/fresnel-like glints, depth fog and distant layers visible through openings. Use field gradient for normals and local tangent flow, curvature proxy or periodic coordinates for palette position. Multi-frequency layered spectral light waves reveal branches and cell scale. Avoid flat washed-out horizon and single-color wall.
- Continuous camera through multiple cells; use clearance-aware path planner (bounded offline-precomputed route or CPU clearance probes) and recenter by periodic translation. Look ahead into bends and branch openings; slowly rotate/bank. Adaptively slow near obstacles; user Travel sets safe target speed and reverse supported. Camera path remains clear across reactive thickness/frequency changes. Avoid merely orbiting one isolated surface.
- Bass changes scale/spacing safely, middle bands modulate thickness/emissive bands, upper peaks animate wave highlights, harmonic novelty reorganizes color flow and safe phase direction, RMS controls luminance within ceiling. Motion from audio remains even when exposure is disabled; measurable visible parallax.
- Acceptance: at least two complete cell traversal segments with no wall intersections/tunnelling, multi-hue simultaneous field, meaningful chord and dynamic response, no intermittent wall-fill. Show actual frame sequence and baseline comparisons across all four variants.

### 7.3 Quasicrystal (ID 11)

Current: planar Penrose P3 and Ammann–Beenker tiles drawn as relatively shallow extruded prisms; checker-like distant floor rather than a world.

Target: **Crystalline Apocalypse** — massive aperiodic towers and geometric corridors growing from a mathematically valid tiling.

- Keep actual substitution / cut-and-project geometry, matching/coverage/adjacency tests, kind/seam handling (do not reintroduce glowing internal triangulation diagonals), strict tile/triangle/instance budgets, relative-origin re-centering and deterministic phason offsets. Instances represent true tiles, not disconnected faceted noise. No hidden periodic approximation.
- Use hierarchical inflation/deflation for Penrose and verified patch-scale changes; display smaller/larger hierarchy progressively without popping or cracks (nested detail LOD and fade; don't animate arbitrary topology edits that disrupt tiling). For cut-and-project, smooth controlled phason evolution with explicit local tile appearance/disappearance transitions and adjacency/coverage semantics; do not claim intermediate fade mesh is a new exact tiling. Preserve correct patch coverage during camera travel.
- Upgrade relief to layered crystal architecture: taller prisms and tapered crystalline caps or stepped towers derived from actual tile polygons, glowing edges, multiple height scales, local color from tile type/orientation/hierarchy; bright field-depth contrasts, lit geometric walls; not every tile extruded at identical height. Maintain tile footprints; clipping/occlusion correct and no internal diagonals. Optional sky/atmosphere, no static gray floor as primary composition.
- Camera glides at near-ground or above roofline with visible parallax, descends toward intricate tile neighborhoods and ascends to reveal global aperiodic order. Bound geometry height relative to camera; no walking inside extrusions. Keep top-down mathematical mode as variant/look, not the only experience.
- Musical change raises/lowers bands of towers with bounded smooth height envelope, sends spectral-color waves along orientation classes, changes hierarchy emphasis, dynamics drive propagation speed. No per-audio-hop regeneration of whole mesh; update uniforms, bounded instance attributes and cache patch rebuilds. Audio-amount zero stable autonomous movement.
- Acceptance: tiling math unchanged; no diagonal glow, cracks, missing tiles or unstable patch jumps. Show ≥2 altitude/detail scales, moving crystal terrain and a visible matched-loudness chord-induced redistribution of tower heights/colors. Render both tilings.

## 8. Secondary geometry polish

| Engine | Required changes and acceptance |
|---|---|
| **Curvature Well (12)** | Retain documented softened deflection, CPU/GPU probe and artistic—not GR—label. Add procedural luminous accretion-like disks, nebular direction field, multiple distant star/planet silhouettes and richer ring highlights. Camera approaches, orbits or passes throat (actual existing chart transport); visible scale changes. Spectral channels shape disk temperature-like colors and ring structure; loudness affects acceleration/local light, novelty changes relative color field. Bound lens integrator/near-core; don't move all environment with a billboard. Distinct from Cosmic Odyssey; focus on lens/nearby system. |
| **Spherical Continuum (5)** | Maintain S³ orthonormal 4-frame, exact geodesic radii/period and probe. Start in clear space; colored luminous Hopf-fibre networks, moving pulses along fibre geodesic angle, visibly repeated images/wraparound, contrast near/far arcs. Curvature radius changes geometry; ensure near-tube camera clearance across audio extremes, no featureless clipped wall. Show fly-through with changing great-circle viewpoint and closure. Maintain all variants and profile cost (prior 29fps on WSL Intel Medium). |
| **Chaotic Attractor (9)** | Preserve seeded RK4, verified chaotic parameter intervals, stability/reset and sample-phase trail age; no forcing system outside measured ranges. Improve trails into layered luminous filaments with spatial/directional/velocity/age spectral coloring, depth attenuation, wider compositional framing, slow orbit with parallax. Fast accent affects trail width/flow; spectral novelty changes emission distribution and integration/visible timescale within safe bound, not unphysical instant position teleport. Bound particles/trail segments, no sampling sawtooth. All four systems visually distinctive and clearly dynamic. |

Also polish Hyperspace object size/framing, Mandelbox sparkle/moire and Slit Gate horizon moiré without changing underlying math. Re-audition all existing presets and variants; add responsive full-spectrum options for every engine, preserve slow ambient variants. Do not turn original deliberate calm preset Geometry of Silence into mandatory fast mode; use new active counterpart and retune within its intended character.

## 9. New engine 13 — Kaleidoscopic Infinity (artistic procedural optics)

This must be a genuinely new renderer, not existing Slit Gate with mirrored final pixels. Render mathematical reflection symmetry and nested generative spaces.

For screen or local radial point p: r=length(p), theta=atan2(y,x); for integer sector count N, alpha=pi/N, fold angle into [0,alpha] via mirror triangular periodic mapping f(theta)=abs(mod(theta+alpha,2alpha)-alpha). Evaluate a procedural field in this fundamental sector and repeat by dihedral symmetry D_N (N rotations and N reflection axes). Implement exact covariance test: same field under rotation 2pi/N and reflection. Handle center and derivative/antialias near sector seams. For seamless transition between N values, use smooth crossfade/fade (bounded two field evaluations) or explicitly stay fixed N while varying phase/twist; discrete count hysteresis under sound. Don't claim intermediate crossfade itself has exact D_N.

Required variants:
- **Chromatic Mandala:** layered mirrored polygon/ring fields, recursive angular folding, independent logarithmic radial UV scales, colored interference and emission. Multiple nested levels with distinct spectral assignment, symmetry and flowing local phase.
- **Infinite Mirror Tunnel:** continuous log-polar forward travel, depth-aware repeated chambers and rotating nested optical layers; camera movement and parallax, finite near-center cutoff.
- **Fractal Prism:** bounded Julia/IFS-like field in wedge coordinates, repeat motif through dihedral fold, domain warp respecting reflection symmetry (apply in wedge or symmetrize), band-specific layered spectral pattern.

Controls: symmetry N (3–24 recommended, tested bounds), layers/detail (cap e.g. 6), field scale, twist, depth/density, hue/color phase, travel, signed rotation. Musical response: bass expansion and tunnel acceleration, per-peak energy illuminates distinct radial/angle layers, chroma changes palette composition, equal-RMS novelty changes local phase progression and potentially wedge count with bounded transitions, transient sends radial ripple. Meaningful motion on silence, fast coherent animation when input. Color map full spectrum as factory default; no fullscreen rapid flashes. Headless/interactive same shader and math.

Acceptance: CPU invariance and GPU sample comparisons, symmetry seam/center finite, phase/zoom/time continuity, all variants have distinctive motif and forward motion; two matched-loudness chords noticeably alter color and geometry; no alias shimmer, strobe or unbounded layers.

## 10. New engine 14 — Cosmic Odyssey (artistic procedural celestial travel)

A spatial journey through a procedurally generated universe rather than abstract star-shaped rays. Original artwork and scene architecture. Not an astrophysical simulator or a reproduction of 2001. Scale/velocity may be artistic (e.g. apparent faster-than-light cinematic travel), not claim physically plausible speeds.

### 10.1 World model

- Use seeded deterministic bounded-forward streaming corridor/chunks (cell index/segment IDs from fixed integer coordinates, local positions relative to camera). Bounded active chunk window, e.g. 6 behind/12 ahead, fixed maximum instances per type. Spawn deterministically from seed+chunk+object ID, not wall time or per-frame RNG. Recenter via integer cell index plus bounded local coordinate; avoid float32 loss far from origin. Camera advances integrated distance with smooth reversible velocity and bounded acceleration. Repeat visits to same chunk reproduce objects, color and geometry. Progress across very long travel tested, no unbounded positions or memory/per-frame population churn. Audio may modulate local light/motion, not object identity on every FFT update.
- At least distinct visible celestial content: near/far starfield layers; planets (solid spheres with procedural surface bands/noise and terminator lighting), moons, gas giants and rings (bounded annulus/projection/occlusion); nebular clouds using bounded noise / screen-space or few-sample volumetric-inspired color layers; asteroid clusters using instanced low-detail shapes or analytic silhouettes; luminous stellar bodies; black-hole-like disk and ring with softened/approx lensing (reuse existing lensing helper only when cost justified; do not instantiate multiple costly full-screen lens passes).
- Depth, body radius, path and lighting create real parallax and occlusion. Distant star background may be direction-seeded; near stars and asteroid objects world-anchored. No texture assets, no full-screen slideshow or repeating identical starfield pretending to navigate universe. Size distribution and local depth separated with artistic scale compression, deterministic object palettes. Design eye-level approach and fly-by trajectories avoiding camera engulf or near-plane clips. If collisions intentionally transition through a portal, explicit smooth transition—not clipping through a giant sphere.
- Scene selection / scheduled event grammar: deterministic sequence of distinct regions (stellar fields → planet/moon fly-by → gas giant/asteroids → nebula → gravitational well → void etc.), with overlap/fade in depth. Seed changes sequence, audio pushes local emphasis or trigger *next scheduled* approach subject to cooldown and no scene discontinuity. Do not spawn an entirely different world on every chord. Vary large-scale landmarks spatially with chunk index. Show multiple in a short demo (20–40 s at default active speed).
- Efficient GPU render path: instanced sprites/streaks for stars, analytic sphere/annulus or low-poly instances for bodies, bounded nebula pass; depth testing for occlusion, tier-specific caps and optional simplified distant detail. CPU per-frame data reuse/versioned uploads; no compute shaders, no unbounded mesh list. Use existing HDR/feedback/bloom pipeline.

### 10.2 Variants and interaction

Required variants:
1. **Interstellar Drift** — tranquil bright stars/nebulae, slow planetary approaches, broad view; suitable drone.
2. **Relativistic Flight** — extreme apparent speed, long star streaks and parallax, frequent distinct celestial bodies passing, coherent acceleration with attacks; explicitly cinematic, not physics. Comfort reduces near-field velocities, streak intensity and roll while preserving distant optic flow.
3. **Beyond Andromeda** — galaxy-scale journey (procedural dense spiral-like stellar clouds, large nebular regions, clusters and void), occasional local flyby; scale compression explained.
4. **Singularity Passage** — approach luminous dark-body/disk, bounded soft lensing effect, smooth simulated throat/passage and emergence into new region; not claim exact GR or real wormhole.

Fast RMS and bass drive speed target (smooth acceleration); lower bands alter apparent large-scale environmental light/volume, upper peaks illuminate different stars and gas features, chroma influences multi-hue nebula/planet material segments, novelty changes propulsion/region emphasis with cooldown, onsets produce local streak widening. Keep object world identity and temporal continuity. Silence has autonomous movement at selected travel, audio amount 0 removes all audio influence. No sign-dependent speed spikes. Travel and Motion are real controls; reset deterministic seed and starting view.

Acceptance: pose/chunk/projection/seed and near-plane math tests; stable adjacent-chunk seam and reverse travel, fixed bounds over long simulation; real GPU render showing at least three distinctly recognizable celestial object/environment types across one 20–40s active traversal, with continuous optical flow and depth. Distinct stills/interactivity for all variants. Matched-loudness chord switch produces chromatic/spatial change; 12dB dynamic change visibly affects speed and glow without clipping. Render FPS and VRAM within original tier budgets; no GPU starvation of audio. Clearly different from Slit Gate and Curvature Well.

## 11. Factory presets and musical audition

Keep original 16 names (existing keys/states, factory new revisions explicitly documented). Preserve Legacy v1 state and palette/mapping; original factory values may change for a user explicitly choosing revised preset. All 15 engines and variants exposed; add at least these 10 new presets (≥26 total). Concrete numerical tuning to be recorded in code and visual manifest; suggested starting styles:

| Preset | Engine / variant | Look, response |
|---|---|---|
| Chromatic Revelation | Kaleidoscopic Infinity / Mandala | Full Spectrum, Performance, vivid multi-sector layers |
| The Universe Folding | Kaleidoscopic Infinity / Fractal Prism | Psychedelic Cycles, Balanced, nested colored fields |
| Through the Looking Glass | Kaleidoscopic Infinity / Mirror Tunnel | Iridescence, Performance, travelling depth |
| Beyond Andromeda | Cosmic Odyssey / galaxy | Cosmic Aurora + spectral influence, Balanced, major landmarks |
| Warp Drive | Cosmic Odyssey / Relativistic Flight | Full Spectrum, Performance, intense but bounded acceleration |
| The Last Star | Cosmic Odyssey / Interstellar Drift | Inferno-inspired, Drone, slow luminous approach |
| Through the Singularity | Cosmic Odyssey / Singularity Passage | Plasma or Cosmic, Balanced, disk/throat |
| Cathedral of the Fifth Dimension | Impossible Cathedral / monumental chart | Full Spectrum stained-glass-like emission, responsive local pulses/travel |
| Ocean of Consciousness | Gyroid Ocean / gyroid | Iridescence, foreground/midground spectral waves, Balanced |
| Crystalline Apocalypse | Quasicrystal / Penrose or Ammann–Beenker | Psychedelic Cycles, rising rhythmic towers, Balanced |

Retune Stairway to Nowhere, Alien Ocean, Geometry of Silence, Well of Eternity, No End to the Horizon and A Strange Attractor Called Home with deliberate contrast and user-facing descriptions. Improve original preset Impossible Cathedral in IfsCathedral separately. Every preset for ordinary audition must render nonblank and structured in silence, obvious causal response to real signal in its style, distinct visual composition, no inaccessible controls. Keep optional slow variants so Mandelbrot+Event Horizon drone remains tranquil. No automatic scene cycling by chord change except controlled within-scene world events.

## 12. Renderer / resource constraints

Use actual existing wgpu render architecture (PassSpec, HDR engine→feedback→bloom→composite, GPU device/surface). Preserve downlevel GL fallback, no compute shader dependency. Share palette, fog and material helpers without building an arbitrary material graph. If framebuffer palette sampling needs new bindings, verify naga layout, all entry points, real GPU pipelines and GL/DX12/Vulkan support; avoid WGPU uniform/binding limit regression. Keep probe rendering deterministic and material-independent where required, with real production geometry still invoked.

Proposed limits (validate against baseline, do not silently reduce artistic controls): old tiers Low/Medium/High and ray-step/iteration caps preserved; new scenes bounded fixed iterations/instances/no recursion; cosmic active chunks and object counts documented (e.g. ≤18 chunks, ≤64 near visible bodies, ≤8192/16384/32768 stars tiered, ≤1024/4096/8192 asteroids; actual caps chosen after measured budget and tested); kaleidoscope ≤6 layers, ≤24 wedges, at most two blend evaluations on transition; additional material effects ≤8 bounded samples if needed, prefer analytic fog. Headless PNG duration/disk limits unchanged; new audiovisual evidence may render short sequences and combine externally with original fixture audio (no bundled ffmpeg, no external private audio). No GPU device at scan. Memory and performance soak with all 15 scenes and rapid scene/palette transitions.

Retain SG-14 targets: 48k/256 p99 ≤0.10 ms tap off/0.25 ms on, deadline 5.33 ms; new analysis worker overhead separately measured and enough headroom for multiple instances. Existing GPU targets 720p Medium 30fps, 1080p High 60fps on documented suitable discrete GPU; integrated Low target 30 fps. Report actual adapter/backend/tier; if WSL/software slower, clearly state. No threshold relaxation without evidence and owner approval; compare nonlinear analysis cost, per-engine FPS and callback xrun risk. Renderer changes cannot cause audio processing changes.

## 13. Tests that prove visual musicianship, not just rendering

Add a new `CO-01…CO-12` acceptance matrix in `docs/verification/chromatic-odyssey.md`. Link relevant SG gates; preserve all SG tests and acceptance statuses. Tests first and mutation-check new requirements. Use actual production analyzer→simulation→renderer over deterministic PCM fixtures, not manufactured features except targeted unit/probe tests.

### 13.1 Fixtures and measurements

Generate original reproducible PCM via xtask/test-support (no third-party songs): single-note/pitch changes, octaves, equal-RMS chords, same common tone plus changing voice, equal-RMS inharmonic clusters, quarter-tone sweep, dynamics/sustained drone, short percussive pattern, impulse, noisy and antiphase, synthetic Event Horizon-like long decay (not claim plugin output). Additionally record real Mandelbrot→Event Horizon performance via real host only where available, owner-provided file optional; don't fake receipt. Align sequences with known event sample times. Match RMS for tonal comparisons within ±0.25 dB over steady interior windows. Preserve seed, initial pose, dt, and exact state in paired comparisons; vary only input / route / amount.

- For each factory preset, paired sequences: silence vs audio, equal-RMS chord A vs B or A→B with common tone, fast/slow dynamics, and Audio Amount=0 control. Render matched timestamps. Record actual features, effective uniforms/camera velocity/scalar material fields, pixel/frame hashes and metrics.
- Quantify color using OKLab delta (or documented perceptual metric; choose consistent scale), hue-bin distribution for saturated pixels, contrast and clipping; geometry/spatial deformation using depth/mask/edge displacement or feature-specific vertex/field change; movement using projected stable landmarks/optical flow or actual camera displacement and temporal field phase, not just average luminance. Normalize ROI with deterministic visible-object masks or full frame as specified; don't cherry-pick a tiny pixel.
- Targets (initial objective gate; establish baseline and report per-preset measurements): in Balanced/Performance active presets, ≥3% of normalized relevant geometric control range and at least one 4% frame-width landmark displacement OR perceptual OKLab delta ≥0.03 over ≥20% of relevant visible region for matched-RMS note/chord/inharmonic input. Report structural and chromatic effects separately; for the six targeted engines and both new engines require measurable **both** on appropriate fixtures across a 1–3s window (not necessarily same single frame). Clamp and test nonreactive controls; actual difference between inputs must materially exceed baseline autonomous-only drift (paired same-time subtraction). Each measured effect must correspond to intended mapping, not exposure-only change.
- For Balanced/Performance, onset→first meaningful fast local response target ≤150ms end-to-end on a sustained running analyzer (input window, publication, rendering included), equal-level chord→first meaningful musical response target ≤450ms, steady response settles visibly instead of repeated firing. Drone allows slower intentional response; still verifies sustained chord distinction and response time chosen. Measure actual p50/p95 over multiple events and 30/60fps, specify timestamp of feature validity, rendered response threshold and backend. Calibrate a sequence from known event frames; quantify latency when actual GPU too slow separately. These are proposed targets not previously measured.
- Full-spectrum preset gradient probe at least 6 distinct hue sectors (>=270° circular coverage if applicable) visible concurrently across saturated samples; actual art frame should show several simultaneously without substantial white clipping; exclude low-chroma/background and label palette probe vs screenshot. Preserve legacy palette test exactness (numeric stops and shader expected interpolation).
- Motion profile requirements: record camera/phase advance, parallax, travel speed changes, nonzero structural motion in high-energy presets, no jump at seed-preserving profile/velocity edits, pause/reset stable, comfort reduced near-field roll. Cosmic has spatial landmarks and continuous high-speed movement. At least one dynamic effect not merely global hue/exposure.
- Flash checks on loud transients, chord alternations, noise, maximum dynamics, scene transition, palette cycle and high-speed travel: retain existing short regional luminance tests; extend to >=10s representative varied stimuli and red/saturated color transitions using documented conservative regional-change heuristic. Distinguish moving edges vs global flash; flag excessive moire, glare and sparkle, no weaken old tests. No declaration of medical safety.

### 13.2 Acceptance table

| ID | Gate and evidence |
|---|---|
| CO-01 | Existing SG-01/02 audio bit equality/zero latency/tail/capture/lifecycle/RT guards remain; packaged ABI Linux+Windows native where accessible, both formats, scene/palette/profile extension and adverse host events, no GPU requirement for audio. |
| CO-02 | New fast/long analyzer descriptors calibrated and causal, equal-RMS notes/chords, register and inharmonic differences measured, no steady retrigger/no false confident note claims, antiphase/gap/idle/invalid/partition invariance; mailbox atomicity and bounded worker. |
| CO-03 | Profile timing/independent smoothing, master=0 exactly disables every direct/route effect, 30/60fps step equivalence, integrated speed no time×instant jump, scene and applicability/host event order; measured fast/musical response. |
| CO-04 | Continuous LUT maps, all 8 legacy maps stable, full-spectrum/multihue gradient, gamma/linear and cyclic endpoints, reverse, actual GPU sampling/shape colors, matched-loudness palette changes, per-scene mapping and bounded post effects. |
| CO-05 | Impossible Cathedral: old portal math tests + new variant holonomy/rigid/inverse/ray cap/camera continuity/clearance, visible portal travel, layered architectural composition and measurable chord/dynamics-driven local changes; separate IFS preset polish. |
| CO-06 | Gyroid: existing field/step/anti-tunnelling GPU probes preserved, camera clearance, periodic/recenter and visible multiple-cell travel; depth-rich spectral waves and structural/color response. |
| CO-07 | Quasicrystal: exact tiling/coverage/adjacency/phason or hierarchy and internal diagonal regressions maintained, dynamic extrusion/camera clearance and distinct high/low-altitude vistas; GPU real structure and audio waves. |
| CO-08 | Curvature Well, Spherical Continuum, Chaotic Attractor math, camera/field/chaos invariants retained; all variants give richer motion/depth, meaningful equal-RMS/level response, no old artifact return. |
| CO-09 | Kaleidoscopic Infinity, all 3 variants verified dihedral fold/invariance, bounded warp/center/seams/transition continuity, structural/color response and travel. |
| CO-10 | Cosmic Odyssey, all 4 variants; deterministic bounded streaming world, recenter/reverse/occlusion/near-plane checks, visible distinct bodies/regions, speed/dynamics and spectral novelty, 20–40s demonstration and comfort/optics evidence. |
| CO-11 | User workflow: all ≥26 presets, actual gradient preview, profile/map/motion controls, applicability, old v1 preset+state reads, unchanged 24 normalized mappings, extension keys both formats, new v2 roundtrip, real host gesturing/state and headless determinism; migration invalid atomic. |
| CO-12 | Real-frame artistic acceptance + engineering: all 15 engines ALL variants, all presets actual WAV-driven sequences/contact sheets, metric CSV/manifest and baseline comparisons; full suite and targeted mutations; benchmark/soak and packages, CI/release guards, real host/validator gate honest, user guide + screenshot/demo evidence. |

Mutation checks: deliberately bypass novelty, restore double-smoothing, kill chroma/peak influence, global brightness-only mapping, accidentally alter old enum max, palette wrap seam, no-op extension selector, phase discontinuity, camera collision guard, portal cap/holonomy, gyroid step, tiling diagonal, unbounded cosmic population/incorrect world seed, kaleidoscope reflection, bypass/master gain, shader/analysis thread regression. Demonstrate actual intended assertion fails, restore. Compiler error alone not evidence. Regression tests from all discovered defects. No replacing musical tests by arbitrary feature frames alone.

## 14. Implementation and review order

1. **Baseline + compatibility:** exact SHA and worktree, existing SG gates, inspect actual adapters/state. Add ADR and contract in docs, freeze old host descriptors/mapping snapshots, v1 fixtures. Establish baseline actual PCM visual sequences and timing/color metrics on six targeted scenes; record limitations. Test-first fail on missing musical behavior without breaking old baseline tests.
2. **Analysis and simulation:** fast/long descriptors, stable mailbox, timing/profiles, explicit mappings; real audio fixture tests, worker benchmarks, legacy path tests. Integrate controls in one existing engine to prove actual visual reactivity.
3. **Color transfer:** LUT sampling, interface and extension selectors, all shaders adopt common mapping; palette probes and one complete vivid preset, gamma/comfort/Legacy test. Re-audition all existing engines.
4. **Critical three:** rework portal cathedral first, then gyroid, then quasicrystal in individually reviewable slices. Each takes real musical fixtures and camera/geometry tests, actual sequence evidence and side-by-side baseline. Retune IFS similarly, not rewrite its math.
5. **Secondary three + general polish:** Curvature Well, Spherical Continuum, Attractor, then framing/aliasing and responsive routes in other scenes.
6. **New engines:** Kaleidoscopic first with invariance tests and real render, then Cosmic with bounded streaming math/render and performance. Add stable IDs/variants and factory presets using extension contract.
7. **Art direction, host and release verification:** actual synchronized sequences with real WAV and seed, screenshot manifests, comfort and motion checks, responsive preset tuning, full CI-equivalent local tests, package/checksum/ABI smoke, real hosts/validators when accessible, benchmark/soak and docs. Keep original workflow safeguards. No unapproved push/tag/release. If real host/hardware unavailable, continue all independent work and report blocked/not-run gates, not full release-ready.

## 15. Definition of done

Stargate continues to render and correctly label all previous mathematical engines and supports two new original artistic engines, with genuinely greater response to musical structure and dynamics. Users can pick full-spectrum transfer maps, choose live/ambient response styles, and explore vivid dynamic scenes without changing audio. The six specifically named engines demonstrate meaningful new composition and movement; the weak three are not simple recolors. New kaleidoscope and cosmic fly-throughs materially differ from old scenes. Real PCM-driven evidence and measured latency/visual contrast, original math/ABI tests, version/normalized compatibility, state/host/CPU/GPU limits, package/release safeguards and honest open manual gates. Completion cannot be claimed from static screenshots or synthetic feature tests alone.

**No new geometry engine beyond these two until the current catalogue has this musical and artistic quality.**
