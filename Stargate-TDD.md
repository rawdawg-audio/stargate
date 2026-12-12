# Stargate — Audio-Reactive Impossible Geometry
## Technical design document / implementation and review contract

**Status:** proposed v1 design (not implemented or benchmarked) · **Date:** 2026-12-11  
**Target:** new independent repository, proposed `stargate` in the owner's chosen GitHub organization/account.  
**Product:** native Rust CLAP/VST3 audio effect for Windows x64 and Ubuntu Linux x86_64. Transparent audio-through; GPU-generated visuals.  
**Companions:** [Event Horizon](https://github.com/leo-aa88/event-horizon), Mandelbrot and [rawDAWg](https://github.com/leo-aa88/rawDAWg). Reference repositories, never runtime dependencies.  
**License:** AGPL-3.0, matching sibling project convention; preserve exact reference license expression/header policy after inspection.  
**Design intent:** explore the geometry of sound. Original abstract visual identity inspired by the sensation of travelling beyond the infinite, including slit-scan cinematic techniques, not copied film footage, frames, characters, assets, music or shot recreation.

MUST requirements are acceptance gates. Suggested formulas, defaults and performance numbers are design targets, not measured results. Alternative implementations require equivalent evidence; changing the product contract needs an explicit ADR and owner approval.

## 1. Product vision and boundaries

One note blooms into an incomprehensible universe. The user holds a cluster in Mandelbrot, feeds it through Event Horizon, then Stargate transforms the final stereo spectrum into a slowly evolving, mathematically defined environment.

The effect belongs anywhere in an ordinary audio insert chain: Mandelbrot (or any other instrument/audio source) → Event Horizon (optional) → Stargate → output. Stargate analyzes whichever stereo input reaches it. It has no private connection to either synth or reverb. It works equally well on an unrelated piano, drum bus, field recording or master.

**Primary journey:** install independent plugin → scan compatible DAW → insert after any effect → open editor → choose scene/preset → play chords → change curvature, camera, spectral mapping, detail and time → expand presentation/fullscreen view → close and reopen editor without interrupting audio → save/reopen project → repeat in independent host. Optional headless tool: generate matching video frames from a WAV for a rendered track.

**Priority:** immersive, slow, alien visuals; no equalizer bars pretending to be art. The initial preset should be compelling without tuning anything. The visual changes should be legible as a consequence of sound, not randomized confetti.

**Must not:** modify rawDAWg, include Stargate in its default bundle, depend on host internals, alter audio in any way, introduce audio latency, demand MIDI/tempo metadata, require internet or external assets, present approximate screen distortion as mathematically genuine curvature, or monopolize GPU resources. Plugin runs offline without an account.

**Non-goals:** DAW video track editing, proprietary project format, arbitrary user shader scripting or graph editor, 3D model imports, VR, physically accurate general relativity, unrestricted scene composition, recording the live host desktop, audio effects, VST2/AU, mobile, ML image generation, guaranteed realtime on unsupported hardware. No custom CLAP extensions or undocumented plugin-host interfaces for graphics. No automatic GPU or display initialization when the DAW scans the plugin.

## 2. Architecture

```text
        DAW real-time audio callback
stereo in ─────────────────────────────────────→ stereo out (exact copy)
      │             parameter events
      │                   │
      └─ bounded timestamped stereo FIFO ─┐
                          │               │
                    lock-free targets     ▼
                          │       non-RT analysis worker
                          │      windows, FFT, features
                          │               │
                          └───────────────┼──→ versioned controls
                                          ▼
                          bounded latest feature snapshot
                                          │
                                          ▼
                               visual simulation clock
                             smoothing + modulation matrix
                                          │
                                          ▼
                      geometry kernel + camera / projection
                                          │
                                   GPU offscreen pass
                                          │
                            tone map / optional feedback
                                          │
                             editor viewport or fullscreen

WAV + state + timed events → same analyzer → same simulation → same renderer
                  (headless, deterministic frame scheduler)
```

### 2.1 Workspace

| Component | Responsibilities |
|---|---|
| crates/core | Canonical parameters, state/presets, audio copy/tap, bounded transport, DSP analyzer, features, pure mapping/simulation clock; no window/GPU or ABI dependency |
| crates/geometry | CPU reference math, camera, scene descriptors, uniform layouts, scene-specific WGSL kernels and validation fixtures |
| crates/render | wgpu adapter/device/surface management, offscreen renderer, postprocessing, shader pipelines/cache, resource limits, readback for tests/offline only |
| crates/editor | Native plugin UI, view/presentation lifecycle, visual thread ownership, controls, host edit port |
| crates/clap | CLAP effect descriptor/factory, ports, lifecycle, parameters, state, GUI, latency/bypass |
| crates/vst3 | VST3 effect/component/controller and editor adapter, same core, supported layouts/state/bypass |
| xtask / test-support | Fixture generation, CPU math tests, GPU/ABI smoke, offline renderer, package, install, release, benchmarks |

Keep boundaries practical; merge crates if justified without mixing realtime and GPU code. One shader implementation per geometry, shared by all hosts and headless renderer. Shared uniform layout with explicit alignment and checked sizes; production and tests must invoke the same WGSL. Avoid generated shader variants for every knob; explicit bounded tiers. One plugin instance owns its state; do not create an unbounded static renderer/worker cache.

Rust stable pinned; revisit Event Horizon's actual ABI/editor stack and repository workflows. Candidate dependencies: pinned CLAP/VST3 bindings consistent with siblings, egui/native child-window integration, wgpu with native Vulkan/DX12 backend (choose supported combination after a proof), rustfft/realfft, serde, bytemuck, bounded SPSC crate, hound/png for offline artifacts. Choose compatible versions and licenses based on actual official docs and proof builds. Do not add both multiple window libraries and game engines. No WebView/browser, bundled game runtime, Python runtime or remote network dependency. No GPU dependencies in core.

### 2.2 Audio invariant and lifecycle

- Standard stereo f32 main input/output; support f64 only if actual bindings/processing path and tests support exact passthrough, otherwise explicitly decline it. No MIDI ports or sidechain required. In-place and valid separate buffers copy exact bit patterns, including signed zero and nonfinite values; sanitize only analysis copies. Input/output alias semantics follow each format's buffer contract. No sample mixing, normalization, clipping, denormal flushing of output, resampling, gain stage or hidden dry/wet.
- Latency exactly 0 samples. No audio tail, no generator. Report actual pass-through and silence flags/process status per host contract; never request continuous audio merely to animate visuals. Any audio silence, inactive GUI, missing GPU, dropped window, bypass, lost device or renderer failure leaves passthrough unaffected. Hard host bypass may stop callbacks; visual display decays or indicates no input. Standard bypass parameter suppresses capture while passing audio identically; idle visual mode may continue when editor active.
- Validate spec and buffers/counts defensively at ABI boundaries; never unwind across FFI. Document each unsafe block, ownership and threading. At least 44.1/48/96/192 kHz and variable block sizes 1..negotiated max. Accepted rates bounded/documented (e.g. 8–384 kHz). Reprepare/reset/deactivate handles discontinuities and obsolete callbacks; generation tags reject stale work. No wall-clock calls, locks, heap alloc/free, I/O, formatting, FFT, GPU, UI, joins, host file access or unbounded work on process/reset.
- No GUI creation on scan/init/activate. Analysis worker and renderer only when editor/presentation actually requests them; allocate/wake/stop/join on permitted non-RT lifecycle owner. Audio tap behind atomic active flag and preallocated storage, off by default. When editor is closed the callback is essentially copy + event handling. Close/open, multiple instances, DAW restart, scan headlessly, audio device change and plugin unload must be robust. No thread left behind, no resource destroyed from audio callback.
- Preallocate max capture FIFO and analysis scratch during non-RT prepare; bounded memory fixed by chosen rate (e.g. 16384 stereo frames; validate at all rates). Ring entries contain L/R f32, absolute u64 sample index or chunk-index metadata, generation and optional control changes carried through a separate bounded mechanism. Single producer→consumer only. No overwrite race or dropping uninitialized storage; on full ring drop new samples and increment atomic loss count; gap detected via indices/generation. Worker drops backlog to recent complete window when lag exceeds budget; on gap reset overlap/flux/onset estimates to prevent artificial transients. Never insert fictitious contiguous silence into a discontinuity. Explicit underflow separate from silence.
- Feature mailbox latest-complete snapshot via double/triple buffer or vetted bounded channel with sound Rust memory ordering; reader cannot race with writer. Discard stale updates, no allocation. Editor poll/render does not backpressure analyzer/audio. Include capture and analysis lag/drop counters, GPU frame time (when measurable), active backend, render scale and adapter/failure diagnostics.
- Parameters: use a canonical descriptor table. Host events at sample offsets update latest base values using correct standard APIs; visualization is sampled at frame cadence, not claimed to render every sample. For offline timed-event tests, apply events in absolute sample order; carry bounded ordered timestamps for automation history when needed and visibly coalesce only visual snapshots if overloaded. Last-event wins when same time following host order. Editor submits host gestures on correct main/UI thread; no calls from worker. Parameter targets read safely from mailbox; no half-applied preset. Host state commit validates all fields before publishing a new revision. Automation and local edits conflict policy: host event wins until next intentional edit gesture; do not endlessly echo feedback.

### 2.3 Feature analyzer (real input, no invented signals)

Analysis worker receives contiguous audio windows. Fixed Hann-window 2048 samples at 44.1/48 kHz, 512 hop (choose proportional power-of-two windows at high rates, cap 8192; document actual frequency/time resolution). FFT L/R independently, combined magnitude power = (abs(L)²+abs(R)²)/2, not a mono sum that cancels antiphase. Correct window/power normalization; use f64 accumulation where helpful. Real-time resampler optional only in analysis worker if measured and justified. Sanitize nonfinite samples to zero before analysis. Expose bounded features with explicitly tested units and silence behavior.

| Feature | Definition / output |
|---|---|
| RMS and peak | stereo mean-square RMS, max abs(sample); dBFS with finite floor -100 dB, calibrated 0 dBFS reference |
| Energy 7 bands | squared FFT magnitude integration, 20–60 / 60–150 / 150–400 / 400–1000 / 1–3k / 3–8k / 8–20k Hz; bin edges fractional or documented approximate; clip at Nyquist; band values normalized through fixed dB range |
| Centroid | sum(f * power) / sum(power), log normalized 20–20k Hz; silence neutral |
| Spectral spread | weighted standard deviation about centroid, finite normalized |
| Entropy | -sum(p log p)/log(N) of normalized occupied-band FFT bins; silence = 0, narrowband low, noise high |
| Flux/onset | positive differences of normalized magnitude between consecutive valid hops; bounded attack detection with refractory interval and adaptive baseline; gap resets comparison, never treats fresh data as transient |
| Pitch / confidence | optional reliable monophonic frequency estimate via autocorrelation/YIN or spectral method; gates on energy and confidence; chords often produce no unique fundamental, hold or gently return to neutral, do not invent note labels |
| Harmonicity | confidence-weighted periodicity independent of amplitude; if pitch ambiguous, make this explicit, not “consonance” or identification of chord |
| Stereo correlation | normalized L/R cross-covariance, [-1,1] on energetic channels; near-silent undefined maps neutral |
| Width / balance | mid/side energy ratio with stable denominator, normalized to [0,1]; channel energy difference normalized [-1,1] |
| Slow evolution | exponentially smoothed band and centroid change/activity over 3–20 s; no assumption input is rhythmic |
| Transport | optional observable host transport only for diagnostics; no dependency on tempo/play position |

Publish feature snapshots at up to 60 Hz, independent of GUI refresh. Include sample index and rate; visual motion not tied to callback blocks. Input sensitivity (dB), per-feature exposure and visual gain affect only analysis/mapping. Fixed calibrated features remain available; avoid AGC that makes silence noise seem as loud as music. Optional bounded slow normalization with explicit sensitivity/ceiling, never compulsory. Confidence floor and numerical epsilon; silence below -90 dBFS consistently for 200 ms enters idle, hysteresis exit at -84 dBFS (proposed). Idle fades reactive contributions gracefully, preserves a gentle autonomous visual drift; never flashes or gains up noise. Silence is not GPU sleep unless viewport inactive.

## 3. Geometry engines: mathematics rather than decorative filters

Every scene has an original shader, named mathematical model and documented approximations. Provide a CPU reference for invariants and small GPU fixture probes. Geometry outputs consistent depth/normal/material/density where meaningful; no obligatory common signed distance interface that forces all geometries into Euclidean raymarching.

Coordinate scale, detail and zoom must be bounded, finite near singularities; cap iterations, ray steps, path length and camera velocity. Use robust epsilon and explicit NaN handling. GPU WGSL loops are fixed upper bounded with early bailout. If a model is a distance *estimator*, do not claim exact signed distance or guaranteed intersection. Use conservative steps and explicit hit thresholds. All scenes must show meaningful change from two or more independent audio features, retain coherent structure on silence, and have a distinct recognizable geometry in stills/motion (not recolored copies).

| ID | Engine / class | Required implementation |
|---:|---|---|
| 0 | **Slit Gate** — procedural optics | Time-evolving virtual light planes with radial or parallel slit-sampling, longitudinal streaks and horizon displacement; integrate bounded samples along a moving slit/direction. Original palettes, arrangements and timing. No movie assets. Camera-forward motion, bass-controlled expansion, spectral bands controlling independent luminous ribbons. |
| 1 | **Julia Abyss** — complex fractal | Complex recurrence z[n+1] = z[n]² + c, escape time/smooth iterations and orbit traps. Zoom/log-polar or tunnel embedding explicitly labeled as projection. Animate c with bounded modulation; retain boundary detail and antialias; deep zoom limited by float32 precision. |
| 2 | **Mandelbulb** — 3D fractal | Bounded spherical power recurrence, derivative-based distance estimator, cautious stepping and normal approximation; integer powers 2–10 with stable transitions between integer configurations or separately defined continuous exponent. Audio drives orbit-trap palette and field scale/detail, not random camera jitter. |
| 3 | **Mandelbox / IFS Cathedral** — recursive geometry | Box fold + sphere fold + affine scale/translation or a separately selected polyhedral IFS; fixed depth ≤12, count/escape bound. Render architectural corridors and reflections via conservative distance estimate; detail drives discrete iterations with hysteresis/crossfade as appropriate. |
| 4 | **Hyperbolic Labyrinth** — true negative curvature | Render H²×R with hyperboloid H² embedded in R^(2,1): Lorentz product ⟨p,q⟩ = -p0 q0 + p1 q1 + p2 q2; ⟨p,p⟩=-1, p0>0. Geodesic p(s)=cosh(s)p_start+sinh(s)v with tangent v unit spacelike/orthogonal, hyperbolic distance acosh(-⟨p,q⟩). Product geometry ray combines arc-length hyperbolic tangent with linear height, not Euclidean screen warp. Tessellate via a valid hyperbolic reflection triangle/group; choose tested fixed (p,q,r) with 1/p+1/q+1/r<1 (e.g. 2,3,7), construct normals from triangle angles with CPU reference, fold bounded reflections using Lorentz metric. Render tiled extruded arches, geodesic edges or luminous cells with metric-aware sampled marching, optional Poincaré projection for overview. No claim of exact global H³; H²×R has nonconstant sectional curvature, and only the hyperbolic factor has K=-1. Use bounded distances/recentering to prevent cosh overflow or cancellation. |
| 5 | **Spherical Continuum** — positive curvature | Render curved S³ (unit sphere in R⁴). Camera p∈S³ and unit tangent v with dot(p,v)=0. Rays p(s)=cos(s)p+sin(s)v, periodic 2π; distances acos(clamped dot(p,q)). Implicit or geodesic-distance objects embedded in S³, sampled over bounded path with controlled duplicate-image effects. Great-circle travel returns to start; test camera orthonormal frame, not “bend a camera lens.” Distinct wrap-around layout, not a fisheye. |
| 6 | **Hyperspace** — 4D polytopes | Generate genuine 4D vertex/edge sets for tesseract, 16-cell, 24-cell initially; include the 120-cell and 600-cell as required v1 variants with verified canonical coordinates/adjacency and bounded GPU draw cost. Apply orthogonal 4×4 plane rotations (XY/XZ/XW/YZ/YW/ZW); perspective or orthographic 4D→3D projection then standard view, clip near 4D projection poles. Render luminous edges/vertices/optional facet wireframe using instanced bounded draws or efficient segments. Audio drives independent rotation planes and projection blend. No arbitrary 3D mesh masquerading as 4D. |
| 7 | **One-Sided Universe** — topology | Parametric Möbius strip and Klein bottle immersion (distinct variants); correct identification of parameter boundaries; show continuous seam and orientation reversal on Möbius via traveling markers, texture/double-sided normals. Klein bottle immersive visualization deliberately self-intersects in 3D; model is an immersion, not a non-self-intersecting embedding. Apply checked mesh tessellation and periodic/reversed UV seam mapping; avoid invalid normal inversions/flicker. |
| 8 | **Impossible Cathedral** — nonphysical architecture | Bounded portal graph of rooms: each portal has a source frame, destination frame and rigid transform; trace rays through at most 6 portal traversals, transform position/direction, progress epsilon, discard stale depth and use clipping. A closed loop can compose to non-identity (e.g. Penrose-style ascending corridor returning to apparent origin). Explicitly nonphysical identification/view mapping, not globally isometric embedding of impossible stairs. No recursive GPU calls, cap portal loops. Show actual spatial contradiction; not merely a twisting corridor. |
| 9 | **Chaotic Attractor** — dynamical systems | Lorenz, Rössler, Aizawa and Thomas systems defined by documented equations/parameters. Integrate bounded seeded particle states with fixed timestep RK4 or stable tested integrator, preallocate pool ≤32768 desktop tier. Render trails/density via bounded buffers, safe reset for numerical escape, no stochastic random walk substitute. Audio modulate safe parameter ranges slowly; paused clock stops evolution. |
| 10 | **Gyroid Ocean** — implicit periodic surfaces | Gyroid f=sin x cos y+sin y cos z+sin z cos x, Schwarz P f=cos x+cos y+cos z, Schwarz D (document actual trig definition), and helicoid parametric form (e.g. (r cos u, r sin u, a u)). Render labyrinth thickness via conservative implicit intersection or mesh. A scalar field value is not automatically SDF; use Lipschitz-aware step or bounded root search. Audio drives spacing, thickness and phase. |
| 11 | **Quasicrystal** — aperiodic order | Genuine nonperiodic tiling via Penrose P3 rhomb substitution with verified matching/adjacency and finite deterministic patches; or cut-and-project from higher-dimensional lattice with a documented acceptance window and expected diffraction/rotational order. Render edges/depth/light; use bounded hierarchy and update without gaps/overlaps. Pentagon ornament repetition alone does not qualify. |
| 12 | **Curvature Well** — spacetime-inspired optics | Procedural gravitational lensing/wormhole visualization using a declared approximate deflection law and bounded ray integration/coordinate transport; e.g. two-lobe lensing of smooth procedural background with impact-parameter cutoff and ring formation. Label as artistic spacetime-inspired approximation, not Schwarzschild/Kerr numerical relativity or a real wormhole. Audio warps deflection/radius and background spectral light; never divide by zero. |

Stable engine IDs append only. Scene variants are internal stable enums with per-engine valid domains (invalid combination falls back only during explicit migration, otherwise reject). Factory scenes include all variants or clearly indexed example presets. Recommended polytope counts: tesseract 16 vertices/32 edges, 16-cell 8/24, 24-cell 24/96, 120-cell 600/1200, 600-cell 120/720; derive adjacency from metric and verify. Rössler/Lorenz/etc coefficients and reference trajectories must be specified in code+math docs before implementation, with range tests.

### 3.1 Curvature and camera contract

Provide geometry-aware camera state; Euclidean scenes use unit quaternion or orthonormal basis; hyperbolic uses Lorentz frame, spherical uses 4D orthonormal tangent frame, 4D uses plane rotations. Re-orthonormalize off audio thread and apply bounded recentering. Movement is time-based with user speed, no dependence on fps. “Curvature” continuous control: in H²×R and S³ change metric radius/scale and corresponding geodesic parameterization, K=-1/R² or +1/R² where applicable; range R=0.5..8 units; do not imply continuously changing global topology from Euclidean to spherical. Between incompatible engines use explicit visual crossfade (two passes within budget) or a documented fade through dark; the latter is default to bound GPU. Same-sign curvature modulation is smooth. A Euclid-to-hyperbolic aesthetic transition may be a crossfade, labeled as such, not a continuous metric proof.

Geometry-specific curvature/dimensional controls displayed only where meaningful. Camera “autopilot” drifts forward, slowly orbits or follows fixed geodesic; manual drag/pan/zoom modifies camera target, Reset View and pause accessible. No uncontrolled acceleration or abrupt FOV changes. Distinguish visualization time, audio sample time and UI wall time. No world-space coordinate grows forever without bounded recentering.

## 4. Audio-to-geometry modulation

Use a small user-editable modulation matrix, not a shader scripting language. Each scene exposes typed local destinations via canonical descriptors; common destinations map to meaningful scene-specific implementations. A preset contains 4–8 curated active routes; allow up to 12 routes with explicit source, target, signed amount [-1,1], response time, polarity and curve. Fixed deterministic route order, sum signed deltas in normalized target domain then clamp; no circular dependencies. Unsupported destination for selected scene disabled visibly but stored per scene or reset deliberately; never silently execute unrelated destination. Show actual smoothed features and base/effective values. Mapping master at zero cancels all audio modulations, leaves autonomous camera and scene motion. Every descriptor has live effect or is not shipped.

Suggested default mapping:

| Source | Destination | Effect |
|---|---|---|
| Sub/bass bands | scale/curvature radius, bounded camera advance | space seems to breathe |
| Low-mid | density/thickness / branch detail | geometry gains substance |
| High-mid/high | luminous material detail/ribbon palette | fine structure emerges |
| RMS | exposure / emission / amplitude deformation | louder sounds illuminate, with cap |
| Centroid | color blend (cold→warm selected palette) | changing timbre changes tone |
| Entropy | spatial complexity / controlled angular disorder | noise vs harmonics |
| Flux/onset | decaying displacement/ripple envelope | geometry reacts without hard flashes |
| Pitch + confidence | hue offset or slow rotation | stable single notes subtly steer; confidence gates |
| Harmonicity | symmetry/orbit-trap strength | periodic signals organize forms |
| Width/balance/correlation | asymmetry / camera rotation plane / left-right field | stereo signal spatially expressed |
| Slow evolution | forward travel / cross-plane rotation rate | ambient tails carry the camera |

Features normalized to [0,1] or [-1,1] as declared, curves linear/smoothstep/soft log; no overshoot from response filter. Default feature attack 0.3s, release 3s; drone mode attack 1.5s/release 8s; lively mode 0.08s /0.8s without strobing. Per-route response 0.05–20s; use y+= (1-exp(-dt/tau))*(target-y), where dt from simulation time. Clamp dt and subdivide hitches using bounded fixed updates; skip excess time rather than runaway catch-up. Pitch confidence transitions gracefully. Audio never modifies shader source, allocation size, render resolution or unbounded iteration counts directly. Integer detail changes use hysteresis and bounded stage changes; scene IDs selectable manually/automatable, never random auto-cycling by default. No sudden camera cuts during sustained audio unless explicitly selected.

## 5. Rendering pipeline and deployment

### 5.1 GPU backend

Choose native wgpu release after a minimal real host-embedded proof on Windows and Ubuntu before building all scenes. Investigate Windows DX12/Vulkan and Linux Vulkan/X11 or XWayland support; only advertise verified combos. No claim that standalone window proof demonstrates native embedding. When custom editor is unsupported show generic parameter controls and clear diagnostic where possible. Software fallback for tests/headless if supported; do not promise interactive CPU raymarching. A supported GPU is required for visuals, never for passthrough.

- Renderer/device/surface owner on editor main/UI thread or a dedicated render thread where platform guarantees permit. Follow wgpu and native window lifecycle rules precisely; surface/window lifetime ordered and synchronized off RT; no global event loop started inside host. Host parent HWND on Windows; X11 child on Linux, XWayland where host supports. Wayland native only if actually validated with standard API. Use standard floating/presentation window support where implemented; never take over host UI thread or intercept unrelated key events.
- UI has a genuine viewport, control/status side panel and Hide Controls toggle. Fullscreen optional dedicated plugin-owned presentation window or host-supported floating GUI with explicit lifecycle; create on user request, Escape restores normal editor and cursor; cannot enter fullscreen at scan, state restore, or surprise user. If host forbids reparenting/fullscreen, use separate presentation window rather than breaking embedded view. Only one high-resolution renderer per instance; presentation replaces/editor previews reduced or paused. Never spawn duplicate GPU devices merely to show a second panel.
- Offscreen render linear HDR color (e.g. RGBA16Float when feature supported), tone-map to sRGB, optional restrained bloom and feedback crossfade. Use render target pool sized to current tier and viewport; coalesce resize changes and free replaced resources off RT. Fixed upper bounds texture dimensions (3840×2160 or lower adapter cap), buffers/passes, shader instructions. Surface reconfigure on resize; 0×0 suspend. Handle lost/outdated/timeout surface and device errors, retry bounded with visible retry action, avoid infinite busy loops or crash loops. Asynchronous pipeline creation/loading screen; compile known kernels ahead of first use off RT when viable, never per frame; validate all shaders on startup/test, no custom shader injection.
- Actual fractal/metric raymarch at internal resolution, rasterized meshes/lines for topology and 4D, instanced/trail rendering for attractors, bounded passes. Post effects shared across engines. Use ping-pong feedback textures, clear on scene reset/resize/pause reset policy, never read/write same texture in same pass, feedback blend ≤0.92 by default and clamped; no unbounded luminance/NaN trails. All colors finite, clamp/highlight rolloff. Optional grain/dither deterministic from seed and frame index.
- Quality tiers are explicit: Low 0.5x ≤64 ray steps/6 fractal iterations; Medium 0.75x ≤96 steps/8 iterations; High 1.0x ≤160 steps/12 iterations where engine supports. Algorithm-specific limits override common budget, never exceed hard cap. Target 30 fps at 1280×720 Medium and 60 fps at 1920×1080 on an explicitly benchmarked supported discrete GPU; laptop/integrated GPU target ≥30 fps at Low. These are unmeasured acceptance targets. Analyze GPU/CPU with editor open while DAW processes audio; sleep when hidden/minimized; optional adaptive render scale clearly shown and bounded, not silently change artistic settings. No more than two submitted frames outstanding, cap render thread pacing 30/60 fps or lower selected; no busy spin.
- Default gentle luminance response, no deliberate strobe, full-frame abrupt high-contrast cuts or uncontrolled camera shake; limit exposure/ripple speed and add Comfort mode enabled by default (slower turn, reduced flashes/bloom, fades for scene transitions). User can pause animation via UI/Space when focus belongs to editor; no guarantee of photosensitivity safety; describe potentially intense moving visuals. Default dark original theme, no copyrighted artworks/assets.

### 5.2 Time model and rendering repeatability

Live rendering uses monotonic clock on non-RT owner, audio snapshot stamps and actual frame dt. Smooth inputs by seconds, not frame count. Visual pause freezes simulation/frame advancement, keeps audio passing/analyzer active if editor open; on resume use fresh snapshot, reset accumulated dt, no catch-up jump. “Reset scene” reinitializes camera, deterministic attractor, time and feedback buffers with same seed/config; never touches audio.
Headless mode uses rational audio sample positions t=n/fps at fixed output fps, consume samples/events through requested frame boundary with no future information; same analyzer schedule, smoothing and renderer. Same input/seed/state/tier/fps/backend/build should yield repeatable feature vectors, scene uniforms and images within documented tolerance; not cross-GPU bit identity. Live variable cadence intentionally not bit reproducible vs offline. Use deterministic seed and frame counter, no OS RNG for shader behavior. Timed parameter fixtures sorted by absolute sample offset; define equal-frame ordering. For finite WAV, duration explicit ≤configured cap (default 10s, user can choose longer within documented disk limit); post-input tail zero-feeds analysis only for requested frames. Output PNG sequence in requested folder + JSON manifest (seed, state hash, source hash, backend, dimensions, fps, frame count, times, audio/feature stats and hashes). Optional external ffmpeg command documented, not a runtime dependency or automatic process launch. No video export through CLAP/VST3 or requirement that DAW itself support video. Do not claim host offline stereo export renders visual frames; normal audio export remains untouched.

## 6. Canonical controls and state

Stable plugin identity proposed `com.leo-aa88.stargate` (confirm publisher/owner before first release; immutable afterwards). CLAP standard stereo audio-effect classification, VST3 Fx category appropriate to transparent analysis/display, unique fixed processor/controller class IDs generated once in repo ADR; never reuse sibling IDs. CLAP native plain values and VST3 normalized values translate through shared descriptors, test rounding/formatting. Append-only numeric and string keys, all common visual controls automatable unless UI-only. Standard bypass flag. Parameter changes do not affect audio. Physical domains below; all values normalized canonically with log mapping where marked.

| ID | Key | Domain / default |
|---:|---|---|
| 1 | scene | enum 0–12, Slit Gate |
| 2 | variant | stable per-engine enum, 0 (apply scene+variant transaction; host independent edits clamp visibly) |
| 3 | sensitivity | -24..+24 dB, 0 |
| 4 | responsiveness | 0.05..20 s log, 2.5 |
| 5 | audio_amount | 0..100%, 65 |
| 6 | motion | 0..2 visual speed, 0.35 |
| 7 | travel | -1..1 signed camera velocity, +0.15 |
| 8 | zoom | 0.25..4 log, 1 |
| 9 | scale | 0.25..8 log, 1 |
| 10 | detail | 0..100%, 55 |
| 11 | curvature_radius | 0.5..8 log, 1; curved scenes only |
| 12 | symmetry | 0..100%, 50 |
| 13 | deformation | 0..100%, 20 |
| 14 | dimension_rotation | -1..1, 0.2; hyperspace/curved projection where used |
| 15 | density | 0..100%, 45 |
| 16 | hue | 0..360°, 215 |
| 17 | palette | stable 0..7 enum, 0 (deep indigo/cyan/gold) |
| 18 | exposure | -4..+3 EV, -0.5 |
| 19 | bloom | 0..100%, 25 |
| 20 | feedback | 0..92%, 12 |
| 21 | stereo_influence | 0..100%, 35 |
| 22 | seed | exact integer 0..65535, 2001 |
| 23 | pause_visual | bool, false (automation only if supported semantics documented; no audio freeze) |
| 24 | bypass | bool standard host flag, false |

Discrete scene-specific variant descriptor validation and display state must reflect actual scene selection. Unsupported universal controls show disabled/inapplicable, not mysterious no-ops. A selected scene example should expose curvature only if meaningful. Renderer local preferences (quality/tier, fps, adapter opt-in, comfort, fullscreen, viewport size and panel visibility) not automatable; preferred quality, comfort, fps and panel preference may persist as plugin state; never serialize fullscreen/window handles or adapter-specific IDs to force unsafe reopen. Bounds checked. Route matrix part of plugin state; edits are local and mark host session dirty via actual supported callback. Mutation optional: deterministic visual-only mutation preserves scene if locked and respects comfort, seed and quality; implement if included in scope (recommended UI affordance). Do not add arbitrary preset morph engine until all geometry/host gates pass; scene transition covers cross-geometry exploration.

State v1 canonical JSON ≤256 KiB with plugin identity, version, normalized parameter values keyed by stable keys, routes, route seed/mutation counter if implemented, user palette/mapping preferences (only bounded well-known fields), camera preferences (base view, not evolving live pose), quality/pause preference. Presets `.stargatepreset` share payload with metadata. Reject wrong plugin/version/invalid types/nonfinite/duplicate keys/route targets/oversize transactionally; missing known fields default, unknown future-compatible keys ignore. State never contains GPU textures, particle history, audio samples, window handles, realtime timers or active fullscreen. Reopen state recreates scene from seed/reset, visual history starts empty, audio unaffected. User-approved export/import via file dialog on non-RT owner; atomic write with explicit overwrite policy. Host state opaque, same across CLAP/VST3; no rawDAWg schema dependency. Instance isolation and close/reopen editor preserve configuration; ephemeral renderer reset behavior documented; closing editor stops GPU and worker. Local undo optional only if complete; no inert widgets.

## 7. Factory presets

Ship at least these 16 original, distinct experiences. All use Comfort by default, avoid overpowering brightness, and can be auditioned with sine, chord, Event Horizon tail and noise. Concrete defaults are tuning seeds, not proof of quality. Every listed engine gets a preset and every variant accessible directly. Preset selection publishes a coherent parameter update and required host gestures/dirty notification. No image assets, no external files beyond original procedural palettes.

| Name | Scene | Starting character |
|---|---|---|
| Beyond the Infinite | Slit Gate | indigo/gold ribbons, low speed, reaction to sub/centroid, endless forward travel |
| Signal from Europa | Julia Abyss | icy orbit traps, slow c variation, pitch-confidence hue |
| Recursive Revelation | Mandelbulb | softly lit branching volumes, detail from entropy, bass→scale |
| Impossible Cathedral | Mandelbox/IFS | arch-like mirrored chambers, slow FOV-safe drift |
| Euclid Was Wrong | Hyperbolic Labyrinth | tessellated arches, audio→R/deformation, gentle geodesic travel |
| No End to the Horizon | Spherical Continuum | great-circle navigation, curved-light repeat, warm soft glow |
| The Fourth Coordinate | Hyperspace | tesseract → selectable higher polytope variants, XW/YW rotation |
| The Non-Orientable Universe | One-Sided Universe | traveling colored markers on Möbius, low-mid changes thickness |
| Klein Paradox | One-Sided Universe | immersive Klein bottle, visible continuity/self-intersection |
| Stairway to Nowhere | Impossible Cathedral | portal loop, ascending apparent passages, minimal bloom |
| A Strange Attractor Called Home | Chaotic Attractor | slowly flowing Lorenz trails, stable integration |
| Alien Ocean | Gyroid Ocean | gyroid labyrinth, RMS emission, spectral asymmetry |
| The Geometry of Silence | Quasicrystal | Penrose rhombs, minimal motion, soft centroid tint |
| Well of Eternity | Curvature Well | warped rings, finite lens near center, bass deflection |
| Before Creation | Slit Gate | nearly dark palette, very slow emergence, wide stereo ribbons |
| Interstellar Liturgy | Hyperbolic Labyrinth | sustained ambient tail, 6s response, violet/gold arches and depth |

Add variants with meaningful direct selector rather than duplicating every combination into presets. Init / Neutral as optional explicit preset. README screenshot and 10–20s demo sequences from actual renderer only; example synthetic sine/chord input generated by project, not movie music or audio.

## 8. Plugin-owned UI

Initial ~1000×700 (subject to native host constraints), minimum ~640×420, DPI-aware resizable. Real central viewport, compact dark toolbar Scene/Preset, Reset View, Pause, Fullscreen/Present and Controls. Simple controls: Sensitivity, Reactivity, Motion, Travel, Complexity, Palette, Exposure. Advanced drawer: variant, precision/tier, geometry-specific settings, matrix, camera controls, bloom/feedback, seed. Show real bands, centroid, pitch confidence, RMS and dropout/frame status in optional debug strip, not full-screen music visualizer; never fake analysis values. Controls and host generic editor stay in sync. Right-click/reset where supported; ensure keyboard focus and Escape behavior do not swallow unrelated host shortcuts. UI native popup never opens automatically. Import/export presets; actual preset and scene choice both user-readable. Tooltips explain true metric/projected/approx distinctions.

Fullscreen: one-click user-initiated presentation, reversible. In embedded-host constraints, optional separate presentation window permitted only on UI/main lifecycle, never required for ordinary editor. Safe pause and reduce motion affordance. Host resize and close do not interrupt audio; correct surface ownership and teardown tested on both OSes. Multiple instances with two open editors must not share state, capture FIFO or surface. Unsupported GPU/backend reports actionable message with Retry; generic controls/save still functional. No blank UI interpreted as success.

## 9. Acceptance matrix (test first)

Use real core, actual packaged plugins, same WGSL/render pipeline, actual widget events and native hosts where available. CPU math tests complement image metrics; screenshots alone do not prove geometry. In GPU tests record adapter/backend/driver, quality/dimensions, shader version and state hash. Golden images per pinned backend/tolerance or invariant-based probes; no brittle cross-driver pixel equality. Thresholds below design targets; establish calibration fixture and measured results, never lower a threshold simply to make CI pass.

| ID | Gate / evidence |
|---|---|
| SG-01 | Load actual CLAP/VST3 packages independently. Standard effect, correct identities/ports/params/bypass, latency=0/tail=0. Stereo impulse, sine, antiphase, random arbitrary f32 bit patterns (including signed zero/NaN) pass bit-exact with in-place/separate buffers, analysis on/off, all scenes, changing automation, GUI failure and bypass; unchanged output with no GPU. Invalid layout/spec rejected. |
| SG-02 | RT allocation/free guard, no blocking/FFT/GPU/I/O/thread operations in callback/reset. Saturate queue with stalled worker and large blocks; callback bounded, output bit-exact, drops detected and gap resets. Variable sizes 1/17/64/128/256/1024/irregular, all rates, 2+ isolated instances, reprepare/reset/deactivate/destroy. Analyze on/off throughput benchmark. |
| SG-03 | Calibrated RMS of full-scale sine ~-3.01 dBFS within 0.2 dB, peak ~0 dBFS (sampled), correct octave/bands/centroid within resolution, entropy sine<narrow noise<white noise, pitch mono within 35 cents/confidence gate on silence/unpitched, L=R correlation +1, L=-R -1 without lost energy, one-sided balance, flux for attack and gap no fake onset. Invalid samples produce finite feature values, not alter output. Partition invariance of complete offline feature windows and timed events. |
| SG-04 | Modulation tests fixed sources→destination changes expected sign, amount=0 exact base, route validity/range validation, additive clamp, same-frame host event ordering, smoothed 1s/3s/8s step responses at 30/60 fps within 2% final value, silence idle/no noise amplification, sensitivity calibration, no transient from queue reset. Real sine/dual-band/chord/tail fixtures drive recorded uniforms and actual frame changes, not fabricated feature UI. |
| SG-05 | Julia recurrence/escape reference, Mandelbulb and box-fold bounded numeric probes, slit-plane sampling distinguishes bands and travel. Actual GPU renders nonblank distinct frames for each with positions/materials responding to input. Extreme zoom/density/iteration inputs remain finite and bounded. |
| SG-06 | Hyperbolic: Lorentz norm -1, tangent constraints, geodesic distance equals arc length at representative bounded distances, reflection is Lorentz isometry, triangle angle/group relations and edge folding; H²×R distance/path test vs CPU reference (product distance sqrt(d_H² + Δh²)); Poincaré view only if correctly labeled. S³: norm 1, dot constraints, great-circle 2π closure, arc distances on bounded range. GPU probe of sampled ray agrees with CPU within documented precision. Same-sign R scaling demonstrably changes geometry, not only camera FOV. |
| SG-07 | 4D: vertex/edge counts above, adjacency/edge lengths, orthonormal plane rotations preserve norms/distances, projection pole clipped; Möbius seam position/normal reversal marker and Klein identified seam; portal transforms compose to designed contradiction with bounded repeated crossings. GPU screenshots/camera walk verify rendered topology; no assertions based on names alone. |
| SG-08 | Attractor reference trajectories for all variants at fixed steps/tolerances, stable bounded presets, deterministic reset; gyroid/Schwarz field periodicity and helicoid reference, safe root detection; Penrose substitution adjacency/coverage and expected symmetry/no simple translational repeat on documented finite fixture; lensing response vs impact parameter finite; all real scenes rendered. |
| SG-09 | Every scene/variant + all 16 presets produces finite nonblank, structurally distinct imagery using real production renderer, two independent audio controls causally affect scene, seed change behavior documented, silent visuals stable. Compare masked histograms/edge structure/feature-driven image difference plus original screenshots. Manual visual review: coherent drift, depth, no inappropriate strobe, no repetitive stock effects. |
| SG-10 | Same WAV+events+state/seed/fps → consistent features/uniforms and bounded image tolerance on pinned same backend. Frame count/timestamps correct, no future input, explicit finite duration, source/manifest hashes correct, output errors (disk full, exists, impossible dims) fail safely without host impact. |
| SG-11 | GPU: strict shader compile/validation, render dimensions 1..caps, rapid resize/minimize, surface loss/device failure/retry, pause/resume, missing GPU/display, two windows/presentation if supported, fixed resource cap, 30-minute scene-switch/resize soak with no unbounded memory growth; worker drop/close no deadlock. Simulate failure in renderer and assert real process remains bit-exact. |
| SG-12 | Canonical state all params/routes/supported preferences and presets roundtrip both formats; malformed/oversize/wrong identity/type/version atomic rejection; migration defaults; host save/reopen, automate/select variants, scene/route edits proper gestures/dirtiness. Mode reset and history behavior documented. Stable ID snapshots and multiple instances isolation. |
| SG-13 | Real native plugin editor: open/close/resize, focus/keyboard, viewport rendering, all exposed controls affect actual state/render, generic host control sync, pause/present/Escape, real telemetry, unsupported backend fallback. Verify Windows native HWND and Linux X11/XWayland supported path in actual host; don't substitute standalone app. |
| SG-14 | Runtime budget: 48k/256 callback p99 ≤0.10ms tap off, ≤0.25ms tap on (unmeasured target; report hardware), max <5.33ms block deadline on dedicated benchmark under defined load. Worker/frame costs separately; report p50/p95/p99/max, memory/VRAM, ring drop, 96/192k and small blocks. 720p Medium 30 fps and 1080p High 60 fps on documented GPU; integrated target Low 30 fps. Compare audio engine callback/dropouts/xruns with renderer closed/open/fullscreen and multiple instances, no hidden quality downgrade. |
| SG-15 | Unmodified rawDAWg reference journey: scan, add to insert of real synth/master after Mandelbrot→Event Horizon, visible coherent response to sustained chord/tail, change scene and control, save/reopen, bypass/reopen editor, audio remains unchanged, no host changes. Real independent host per format/platform; CLAP and VST3 validators on artifacts. If host embedding or third-party offline audio export lacks support report exact repro separately, don't claim pass/change host. |
| SG-16 | Distribution: real Windows x64 and Ubuntu x86_64 artifacts, correct bundle structures/imports, license/notice checksums, clean install/rescan (user folder), ABI smoke from unpacked artifacts, absent GPU scan, exact plugin/release version, clean CI and release dry run on exact SHA. No release publish without explicit authorization. |

Mutation-test critical behaviors by temporarily breaking one implementation at a time: audio copy, silence/antiphase, queue gap, event ordering, bypass, mapping amount, Lorentz sign, spherical ray normalization, 4D projection guard, Möbius seam, portal recursion cap, frame bounds, shader pass/no-op, state validation, worker teardown and release guard. Show targeted tests fail for the correct assertion then restore; compiler error alone not evidence. Add regressions for every reviewer reproduction. Actual GPU render tests must not pass a monochrome or CPU placeholder. Required GPU CI smoke can run supported software adapter; unavailable required CI GPU/display is failure, local unavailable is NOT RUN with exact command/hardware needs. Native GPU quality/performance remains a separate manual gate.

## 10. Repository and release process

Match sibling project's conventions after inspecting actual Event Horizon source/readme/workflows, with its release safeguards. No copy of proprietary source/assets; owner-approved sibling OSS patterns/code with license obligations respected. New repo only, no changes to reference repos. No push/publish without authorization. Use branch if existing checkout; no history rewrite. Preserve this TDD.

```text
stargate/
  Stargate-TDD.md  README.md LICENSE CHANGELOG.md
  AGENTS.md CLAUDE.md PROGRESS.md SECURITY.md CONTRIBUTING.md
  CODE_OF_CONDUCT.md THIRD-PARTY-NOTICES.md
  Cargo.toml Cargo.lock rust-toolchain.toml rustfmt.toml
  deny.toml about.toml about.hbs .gitignore .cargo/config.toml
  .github/workflows/{ci,release}.yml
  .github/dependabot.yml
  .github/ISSUE_TEMPLATE/... .github/pull_request_template.md
  crates/{core,geometry,render,editor,clap,vst3}/
  xtask/ test-support/ scripts/mutation_check.py
  docs/{USER_GUIDE,IMPLEMENTATION_PLAN,GEOMETRY,RENDERING}.md
  docs/adr/{0001-scope-identities,0002-rt-and-native-gui,
            0003-geometry-metrics,0004-render-budget-and-fallback}.md
  docs/verification/{README,acceptance,hosts-and-validators,
                     rawdawg,bench,mutation,visual-manifest}.md
  docs/verification/{logs,screenshots}/
```

AGENTS.md establishes concise invariants/test/review workflow; CLAUDE.md imports it without conflict. README support/known limits/real screenshots, install, start with Mandelbrot+Event Horizon, controls, geometry definitions (including approximations), comfort, GPU troubleshooting, source-build/test/versions, actual release badges only when correct. User guide explains audio untouched, fullscreen/pause, presets, mapping, headless rendering and host limitations. Security reporting path verified or honest fallback. Complete AGPL license, exact SPDX policy matching reference; audit transitive dependency and generated shader/assets licensing. No fabricated copyright/contact/signing or license exceptions. Pin toolchain/actions/dependencies and commit lockfile; no unpinned git deps.

### 10.1 Commands

Implement documented actual cargo xtask commands; names may adapt to reference conventions with corresponding docs:
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo build --workspace --release --locked`.
- `cargo xtask fixture --out artifacts/chord.wav --kind drone --seconds 10` (original synthesized fixture or reproducible bundled code; no third-party song).
- `cargo xtask render --input artifacts/chord.wav --preset "Beyond the Infinite" --fps 30 --width 1280 --height 720 --seconds 10 --out artifacts/frames`; deterministic frame scheduler; no audio device or visible native window required, adapter needed.
- `cargo xtask visual-smoke --all-scenes --out artifacts/visual-smoke` using actual WGSL, real feature fixtures and manifest.
- `cargo xtask gpu-smoke`, `cargo xtask bench --out docs/verification/bench.md`, `cargo xtask soak --minutes 30`; report actual adapter and callback conditions. Required GPU/display switches e.g. SG_REQUIRE_GPU=1 and SG_REQUIRE_DISPLAY=1 (no silent skip).
- `cargo xtask package`, `cargo xtask abi-smoke --clap <path> --vst3 <path> --expect-version <version>`; load actual packaged binaries, bit-exact audio + state/control, GUI smoke as applicable; no GPU required for basic scan.
- `cargo xtask install --from <directory>` explicit opt-in user install, refuse overwrite unless separately requested, verify checksum; no admin, no automatic install on dev system.

Native package artifacts: Stargate.clap, Stargate.vst3 standard bundle, LICENSE, THIRD-PARTY-NOTICES.md, INSTALL.txt and SHA256SUMS for every payload file; package names stargate-<version>-linux-x86_64.tar.gz and stargate-<version>-windows-x86_64.zip plus archive SHA256SUMS.txt. Use verified standard paths matching sibling host scanner, e.g. ~/.clap and ~/.vst3 on Linux, %LOCALAPPDATA%\Programs\Common\CLAP / VST3 on Windows where host supports; list host-specific scan path workaround truthfully. No bundling Mesa/software GPU test drivers or vendor runtimes unless explicitly justified and licensed. Unsigned artifacts as sibling convention; publisher/signing owner decision.

### 10.2 CI and release

Copy and adapt *actual* current Event Horizon workflow semantics, not a superficial publish script. Native Ubuntu 22.04 x86_64 and Windows 2022 x64 MSVC unless reference updated; main push/PR/manual CI, read-only permissions and cancel stale jobs. Format/lint/locked tests/release build/package/unpack/ABI/version/checksum/license audit on both native OSes. Compile/validate every WGSL, actual software-adapter render/embedding tests where feasible (pin test dependencies and checksums; fail required gates if not available). Explicitly distinguish GPU/offscreen, native embedding and real hardware user acceptance. Windows WSL isn't native Windows. No fabricated validator results. Upload test evidence and short informational bench.

Release workflow: manual patch/minor/major bump + dry_run, tag push v*.*.* with strict semver. Resolve exact SHA (annotated tags too) and verify successful complete CI for that commit; no publication on ordinary main push. Derive next version from highest stable tag or current workspace version, reject existing conflicting tag and inconsistent graph. Stamp workspace version on disposable runner, refresh only workspace package lock entries, assert external graph unchanged. Build both platforms against exact immutable SHA without persisted credentials. Package, unpack to fresh dir, validate every checksum/ABI/expected actual plugin version, verify both results before publication. Dry run does everything except tagging/publishing (tag-push already has tag); only publish job has contents:write. Release notes disclose unsigned status, actual supported host/GPU combinations and open manual gates. Guard concurrency/race, no tag overwrite; no real dispatch, tag creation, push or release without separate owner authorization. Dry-run if authorized; otherwise report NOT RUN.

Dependabot v2 Cargo and GitHub Actions weekly Monday, Cargo PR limit 5, group patch/minor and coordinate renderer/editor/ABI breaking updates, pinned Actions SHAs. Mirror reference license/audit policy, update notices on lock changes. Never assume security features enabled without checking.

## 11. Implementation sequence: complete vertical slices

Record plan/ADRs and acceptance mapping before implementation. Small reviewable commits with tests and evidence at each stage; no enormous unreviewable scaffold, no empty scenes exposed as complete.

1. **Feasibility gate:** inspect sibling repo workflow/ABI conventions and official docs. Minimal actual native embedded GPU editor in CLAP and VST3 across Windows/Linux, scan without GPU, bit-exact audio copy, teardown proof and headless GPU triangle/real shader. Choose supported versions/backends, record limits. If one binding cannot embed, diagnose and try an allowed alternative; do not implement thirteen scenes atop an unproven host window. Continue math/core independently if a platform is temporarily blocked.
2. **Real analysis:** bounded RT tap, worker and calibrated features, sample timestamps, silence/gap and parameter/state contract; one complete Slit Gate scene mapped from real audio. Actual packaged plugin loads, renders, passthrough null tests and offline frame manifest. Baseline UI and diagnostics.
3. **Fractals:** Julia, Mandelbulb, IFS/Mandelbox; GPU/CPU probes, distinct presets, capped detail and transitions. Real input modulation and comfort.
4. **Actual curved spaces and 4D:** H²×R, S³, all verified polytope variants; math invariants and visible geodesic travel. No fake curvature. Verify quality/cost.
5. **Cursed geometries:** Möbius/Klein, portal loops, all attractor variants, minimal surfaces, Penrose/quasicrystal and approximate gravitational lensing; individual vertical tests and visual review per scene.
6. **Complete UX/persistence:** controls, route matrix, curated presets, host automation, import/export, presentation/escape, state, no-device fallback, both host formats, multinstance and native lifecycle. Headless CLI polished, output manifest and finite constraints.
7. **Hardening/release:** review all acceptance IDs, mutation checks, real host/audio soak, native GPU benchmark, validators, package/CI/release dry run, docs and original demo frames. Verify no rawDAWg changes. Manual visual/hardware gates explicitly report open when unavailable; do not claim release-ready based solely on CI.

## 12. Definition of done and failure model

- All 13 mathematically distinct engines and required variants are real, testable, bounded, audio-reactive and artistically coherent; scenes clearly distinguish exact geometry, projection, immersion and artistic approximation.
- Actual bit-exact passthrough, zero latency/tail, safe bounded FIFO and concurrency through saturation/close/bypass/missing GPU/host unload. No callbacks perform graphics or wait for UI.
- Native CLAP/VST3 bundles independently install and work in unmodified rawDAWg and supported independent hosts. GPU/window support accurately disclosed; plugin scan/audio works without device. User-owned fullscreen only, responsive pause and reduced-motion option.
- All SG-01..SG-16 have evidence or explicit PARTIAL/BLOCKED/NOT RUN with exact repro/next command; no unresolved reproducible contract violation hidden in passing tests. Automated reachable tests must pass. Manual platform/device/visual gates must close before release-quality claim.
- Final repository, commit, source/lockfile, tested packages, original demo frame manifest, actual benchmark, user/OSS docs and known limits. No placeholders, hidden inactive knobs, fabricated footage, copied film frames, fake GPU rendering, silently downscaled quality or external publication without permission.

**Stargate is a visual instrument, not an audio processor. Geometry is the medium; sound is the control signal.**
