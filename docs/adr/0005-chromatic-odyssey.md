# ADR 0005 — Chromatic Odyssey: multiscale reactive rendering, transfer functions and compatible catalogue extensions

**Status:** accepted (implementation requested by the owner, 2026-12-12) · **Date:** 2026-12-12  
**Applies to:** [rawdawg-audio/stargate](https://github.com/rawdawg-audio/stargate), follow-up milestone 0.2.  
**Decision record:** ADR 0005 (0001–0004 exist and are unchanged).  
**Version note:** the baseline this ADR protects was published as release `v0.2.0` (tag on `82bec45`); the milestone named "0.2" in the addendum ships under the next version number the owner chooses at release time.  
**Related:** original Stargate TDD and ADRs (real-time/native GUI, true geometry, bounded GPU resources); Chromatic Odyssey TDD addendum (CO-01…CO-12). Existing invariants remain in force.

## Context

The first Stargate implementation prioritizes mathematical fidelity, gradual drone motion and real-time-safe audio passthrough. It works as an independent CLAP/VST3 effect. Owner auditions found insufficient reaction to individual notes, polyphonic chords and dynamic accents, muted colors, overly plain scenes and a lack of optical kaleidoscope or large-scale cosmic travel.

Repository findings at design time:
- `crates/core/src/analysis.rs`: calibrated stereo FFT and YIN monophonic pitch; broad seven-band descriptors, onset requires a level rise as well as spectral novelty. Fine harmonic changes at equal RMS can be missed.
- `crates/core/src/sim.rs` and `modulation.rs`: global asymmetric feature smoothing (default release 2.5s), followed by additional route smoothing. Fast musical events are often over-smoothed by design.
- `crates/core/src/params.rs`: host IDs 1–24. Scene ID 1 enum 0..12; Variant ID 2 enum 0..15; Palette ID 17 enum 0..7. `ParamDesc::to_normalized` / `to_plain` use linear/log mappings; VST3 automation stores normalized values. State v1 stores plain values keyed by stable names.
- `crates/geometry/src/palette.rs` / `shaders/prelude.wgsl`: eight four-stop linear RGB palettes.
- `crates/render/tests/sg09_reactivity.rs`: synthetic features and 0.3/255 mean-luminance threshold establish causal smoke, not musical expressiveness.
- Working CPU geometry references and GPU probes are important assets. Do not rebuild them merely to improve appearance.

The owner wants faster meaningful reactions, broad-spectrum colors and richer environments. The chosen architecture must maintain backwards compatibility, avoid unnecessary complexity, protect the audio thread and remain deployable on existing GPU adapters.

## Decision 1 — Multiscale analysis without note-event assumptions

Retain the existing stereo-power analyzer and add a fast descriptor path and one longer, overlapping spectral path on the same non-real-time worker. Both are deterministic sample-indexed pure analysis and shared by offline rendering. Add bounded chroma [12], spectral peaks [<=8], octave/register distribution, per-band accents and **gain-independent musical novelty**. Separate fast transient/dynamics features from slowly evolving structure. A chord switch needn't increase RMS to cause a musical event. Keep YIN as a useful monophonic-confidence descriptor, never interpret it as reliable polyphonic transcription.

At 48k retain the fast 2048/512 window/hop and begin with 8192/1024–2048 for fine spectral structure; adapt at supported rates with explicit caps/validated analysis-only resampling if needed. No extra capture dependency or MIDI side channel. Store complete valid descriptor snapshots using sound release/acquire or current verified atomic word-packing seqlock with expanded payload. Measure cost; overwrite latest publication safely, don't queue unbounded historical frames. Use absolute sample index/generation, separately track fast and long validity; reset comparison history on gap. A bounded sequence + time-stamped short envelope protects events when a frame is skipped without replaying old events at resume.

**Reasoning:** wet reverberant stereo and inharmonic synthesis do not contain a unique recoverable list of MIDI notes. Chroma is an approximate periodicity/energy signature, not a semantic truth about the harmony. Spectral peaks may represent overtones, not notes. Inharmonic or uncertain input receives useful peak/log-frequency and novelty mappings without made-up note labels. A single long FFT alone costs too much perceptual latency; retain the fast path. Never modify output, add delay, or require real-time FFT.

**Rejected alternatives:** blindly reduce the single global smoothing value (keeps missing harmony and destroys ambient behavior); exact multi-pitch transcription via heavy ML (unnecessary complexity and impossible guarantees); use only chord labels (loses microtonal, atonal and inharmonic character); require source MIDI or host-specific sidechain (breaks audio-only jack-in workflow). An optional standard sidechain or note input can be a separate owner-approved future feature, not this milestone.

## Decision 2 — Response profiles and explicit time constants

Add Legacy, Drone, Balanced and Performance profiles to canonical parameters. For previous state use Legacy by default; new factory selections/new instances use specified Balanced/Performance/Drone defaults. Legacy uses unchanged feature and route smoothing, calibration and route semantics. For new profiles, use short/musical/atmospheric envelopes and one dominant response filter per destination (plus an intentional documented slower route if chosen). Keep existing Reactivity (host ID 4) exact plain/normalized domain and old meaning under Legacy; in new profiles scale target time constants, explain e.g. ratio to existing 2.5s default, with bounded clamps. Preserve advanced route response values and validation; routes on new source types have tested time units. User controls are not a shortcut to disable comfort limits.

Maintain explicit simulation clock dt, integrated camera/optical phase and time-based smoothing. All direct feature bindings and routes, including new chroma/peaks and any world-event emphasis, are multiplied/gated by active audio amount. At zero no current/past reactive contribution remains except explicitly documented ordinary visual persistence already in feedback textures (reset or deterministic paired fixture when proving). Mid-stream master=0 stops future audio-driven phase velocity; it need not rewind previous camera path. Test this, don't assert historic images magically become identical. Pause freezes phases and resume consumes current valid feature without backlog.

**Consequence:** old user states retain their control values/palette and response character, but newly improved art assets/materials may not produce pixel-identical frames. No guarantee of old artistic screenshots; preserve original math/reference probes and explicitly document revised factory presets. Expose original classic appearance option where cheap and useful; nonessential pixel compatibility is not a reason to duplicate 13 complete shaders.

**Rejected alternatives:** one fast response everywhere; per-scene bespoke audio pipelines; always double-filter; instantaneous change of `time * speed`; use raw audio amplitude as full-screen flash. Uniform shared model with per-route timing is simpler and testable.

## Decision 3 — One color transfer system

Eight original palettes and their numeric IDs, legacy interpolation/hue behavior are unchanged. Extend with a bounded common LUT, continuous interpolation in linear RGB, designed in perceptual/explicit color space and gamut-safe. Uniform buffer or sampled 1D/2D LUT based on actual existing wgpu downlevel capabilities; 256 RGBA samples target, no runtime image assets, no unbounded textures. Build LUT once per selected map/settings (reuse where possible); phase, cycle and field param animate via uniforms. All geometry kernels share transfer mapping. Legacy path kept for existing palette states and probe comparisons.

A palette maps a scalar field or local audio descriptor to **color**, not brightness alone. Separate illumination (HDR exposure, emission, bloom, fog) from hue/chroma; no clipping all bright regions to white. Support static scalar native/geometry/depth/flow, spectrum and hybrid modes. Scene-specific scalar meanings visible in UI. Use simultaneous local spectral weights, peaks and chroma with confidence; not global single hue for everything. Transfer reversals and cyclic endpoints continuous; direct RGB output represents display gamut approximation, not all colors of physical light. Chromatic aberration is separately a bounded optional post effect, not a palette or a real geometric curvature.

**Rejected alternatives:** enlarge individual four-stop arrays in every shader; animate global hue only; add shader editor or unrestricted material graph; copy a proprietary GUI; apply new LUT only on two new scenes. Share a simple color system, preserve old behavior, expose small high-level controls.

## Decision 4 — Preserve all released host parameter ranges, append extension selectors

This is critical even if the first public release is still early. Existing normalized automation must not be silently reinterpreted. For old linear stepped scene setting s, VST3 stored n=s/12; changing max to 14 decodes e.g. old s=6/n=.5 as new s=7. Palette similarly uses p/7. Appending enum discriminants alone is insufficient.

**Chosen architecture:**
- Preserve the 24 current host parameter IDs, keys, types, ranges, step counts, normalization and defaults, especially Scene(1) 0..12, Variant(2) 0..15 and Palette(17) 0..7. Internal scene catalogue appends IDs 13=Kaleidoscopic Infinity and 14=Cosmic Odyssey. Internal palette catalogue adds new maps with stable internal IDs. No old enum range enlarged by `SCENE_COUNT` now changing; separate constant legacy host range from total catalogue size.
- Append **one extension scene parameter** and **one extension palette parameter**. The old Scene and Palette controls are retained as base-family selectors. New extension parameters override only when nonzero. The editor presents ONE coherent scene dropdown and ONE palette dropdown, with old and new choices in groups, not two competing UI knobs. Selecting a legacy scene sets extension=0 and legacy scene ID; selecting an extension sets extension code, retaining legacy ID dormant. Same for palette. Generic host parameter titles/help clearly explain override. While extension active, old-param automation updates stored legacy selection but doesn't override active extension until extension is reset; this deterministic precedence prevents two controls fighting. Selecting legacy from UI applies both relevant values as one semantic edit with actual host events. Variant remains ID 2, engine-specific clamp unchanged, variant indices append only.
- New parameters are assigned append-only after checking actual starting schema. Proposed exact host IDs for baseline (if a new conflicting ID appeared, settle versioned allocation by ADR; never reuse):
  
  | Host ID | Key | Domain / default |
  |---:|---|---|
  | 25 | scene_extension | 0 legacy; 1 kaleidoscopic; 2 cosmic; default 0 |
  | 26 | palette_extension | 0 legacy; 1 full-spectrum; 2 plasma; 3 turbo-inspired; 4 inferno-inspired; 5 iridescence; 6 cosmic aurora; 7 psychedelic cycles; default 0 |
  | 27 | response_profile | 0 Legacy; 1 Drone; 2 Balanced; 3 Performance; default 2 for new instance, explicit 0 when migrating absent v1 |
  | 28 | color_cycle | signed -1..1 cycles/s, default 0 |
  | 29 | saturation | 0..100%, default 100 (native legacy neutral) |
  | 30 | color_mapping | enum 0 Native, 1 Geometry, 2 Depth, 3 Flow, 4 Spectrum, 5 Hybrid; default 0 |
  | 31 | spectral_color | 0..100%, default 0 on migration, explicit factory setting |
  | 32 | reverse_palette | bool, default off |
  
  Optional chromatic split only if implemented and tested, append ID following these. Do not add extra params for every proposed art detail. Pin every new selector's domain after release too; if a further catalogue expansion required, reserve a separate versioned extension/bank mechanism rather than silently changing normalized mapping. No need to build a general bank DSL now.

- Keep descriptors/params single source of truth; update `SceneId::ALL`, accessors, state, `ParamValues::scene`, effective variant, editor selectors, both ABI display/parser paths, headless CLI, factory list, shader selection, uniform layout, tests and plugin metadata. Legacy Scene `format_plain` / `parse_plain` must not advertise extension IDs via total `SceneId::ALL`. Validate exact 24 pre-change descriptor snapshots, and all normalized 0..1 old steps for both formats. New effective scene must come from a single function shared by editor/runtime/tests (no direct array indexing bypassing override). Same for palette.

**State migration:** Write state and preset v2; read supported v1 and v2 transactionally. Preserve v1 plain keys and explicit old states/routes/preferences. Fill missing added v1 params with compatibility defaults including extension=0, legacy response mode, no cycle/new color influence, full neutral saturation. Do not apply new factory defaults on loading old state. Validate and reject new/future unsupported versions, malformed/oversize/duplicate keys/nonfinite and invalid enums atomically; a v1 document may not smuggle out-of-domain legacy scene/palette. v2 clearly preserves all new keys, route enum additions, old keys and preferences. State load doesn't enter fullscreen, serialize audio/renderer history or alter identity. Preset import follows current validated per-user library behavior. New v2 writer never rewrites user's v1 file in place unless explicit save. Old plugin builds may reject v2 (document expected one-way compatibility). Test real v1 fixtures shipped from baseline (include legacy normal and high-index scene/palette, automation curve samples), CLAP/VST3 state/format round trips and old normalized automation events in actual adapter. No license, CLAP ID, vendor or VST3 IDs change.

**Alternative considered:** extending existing ranges, which is simpler UI but invalidates VST3 saved automation; new plugin identity/class IDs, which breaks DAW project reload; adding only new variants under unrelated scene just to dodge enum changes, which misrepresents geometry. An extension selector is a small compatibility cost, shared code and explicit semantics. If actual host ABI tests demonstrate an incompatibility in this design, record concrete alternative preserving old normalized values and obtain owner approval rather than silently enlarging ranges.

## Decision 5 — Retain mathematical kernels; evolve composition

Keep the six targeted engines as actual mathematics/topology. Improve materials, depth, structure, audio pathways and camera motion per TDD. Decorative artistic effects are labeled, independent of exact mathematical probes. New portal orientation graph must satisfy rigid/inverse/nonidentity holonomy; keep existing variants and append new. Gyroid step bounds and camera clearance, quasicrystal patch/adjacency/diagonal seam, spherical 4-frame, attractor verified chaotic parameter intervals, lensing approximation retained. New kaleidoscope uses intentional dihedral symmetry, new cosmic engine artistic bounded deterministic world with real depth, varied objects and stable spatial identities. Both are original procedural designs. No film footage or commercial assets.

GPU approach: existing render passes and HDR pipeline, shared transfer/fog/lighting helpers, bounded instancing/ray marching. No compute-only dependency or heavy scene framework. CPU geometry and world state per instance, deterministic seeded and recentered paths. Keep all hard caps; use tier-specific bound for new engines and profile actual backends. Avoid large sets of GPU passes, CPU rebuilds/texture uploads per FFT hop and runaway allocation. Low/medium/high remain explicit user choices; new look not justification for invisible performance degradation.

**Rejected alternatives:** delete plain engines and replace with generic fractals; change mathematical claims to suit art; increase every ray budget indiscriminately; generate procedural world by randomly re-seeding on each note; add 10 additional engines before improving the existing catalogue.

## Decision 6 — Verification of musical causality and aesthetic quality

Keep SG-01…SG-16. CO-01…CO-12 additions require actual waveform fixtures at equal RMS, known notes/chord events, dynamics and inharmonic spectra, actual pipeline and paired matched-time controls. Measure feature and rendered response latency, colorful pixel differences independent of luma, geometric landmarks/depth/flow, and baseline comparisons. Report per-preset not aggregate averages. Test comfort in varied loud music (not just silence), and real sequence/art review. Quantitative tests prove causality/latency/gamut/geometry, not artistic beauty; human viewing remains a required manual gate. Cosmic landmark sequence and kaleidoscope symmetry actual frame evidence. Mutation criteria demonstrate old double-smoothing, missing spectral response and compatibility bugs fail. No fabricated review PASS, no release before manual gates.

Existing perf budget and zero-latency/tail remain. Software/WSL validations are distinct from native Linux GPU/MSVC/real hosts. Keep `PROGRESS.md` and acceptance evidence current and exact. New state IDs and workflows remain append-only and release guard checks retained. No remote write/publish/signing without approval.

## Consequences and implementation order

- Small increments: baseline schema snapshots and musical fixtures; fast/long analysis; profiles + one vertical scene; LUT/extension IDs; targeted geometry; secondary improvements; new worlds; full QA. Each slice has targeted tests and original SG regressions.
- Two FFT resolutions and a palette LUT introduce bounded worker/GPU cost, measured independently of real-time callbacks.
- Studio users get faster reactivity without sacrificing slower ambient settings; wet post-reverb signal cannot guarantee onset of dry notes, and that physical limit is visible/documented.
- Existing sessions/automation remain interpretable; new selector UI hides implementation complexity, generic host automation semantics documented.
- New visual engines may require subjective iteration; tests do not substitute for owner audition.
- Decisions requiring actual evidence or owner approval remain explicit (platform support, publisher/license/signing/push/release, material scope deviations). This ADR does not authorize publishing or changing any sibling projects.
