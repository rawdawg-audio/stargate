# Stargate user guide

Stargate is a stereo audio effect that does nothing to your sound. Put it on any track or bus: the
audio leaves it exactly as it arrived (bit for bit, no latency, no tail), while its editor turns
what it hears into moving geometry. Close the editor and Stargate costs almost nothing: it only
listens while the editor is open and not bypassed.

## Installing

See `INSTALL.txt` in each package, or the [README](../README.md#install). Per-user folders, no
administrator rights:

| | CLAP | VST3 |
|---|---|---|
| Ubuntu | `~/.clap/` | `~/.vst3/` |
| Windows | `%LOCALAPPDATA%\Programs\Common\CLAP\` | `%LOCALAPPDATA%\Programs\Common\VST3\` |

The editor needs a GPU: Direct3D 12, Vulkan or OpenGL on Windows; Vulkan or OpenGL on Ubuntu (X11
or XWayland). Software adapters (WARP, llvmpipe, lavapipe) work but are slow. Without any adapter
the editor shows the reason and a **Retry** button; audio is unaffected.

## The editor

* **Viewport.** The scene. Drag to look around (the camera returns to its path when you let go);
  **Reset View** restarts the camera, time and visual history of the scene (audio is untouched).
* **Toolbar.** Scene, Preset, Reset View, **Pause** (also Space; the audio never pauses),
  **Present** (the viewport fills the editor; Escape returns), **Controls** (show or hide the
  panel).
* **Panel.** The simple controls first, then Scene, Look and audio, Modulation, Rendering and the
  Preset library. Each scene says what it shows and how literally (exact, projection, immersion,
  non-physical or artistic). Controls that mean nothing in the current scene are disabled, and
  their tooltip says why.
* **Analysis strip** (Rendering › Analysis strip): the real analysis — band levels, RMS, centroid,
  pitch and its confidence, onsets — and the frame and drop-out status. Nothing in it is
  invented.

Keyboard: the editor takes Space (pause) and Escape (leave the presentation view) only when it has
focus, and only those keys; everything else goes to your host.

## Controls

| Control | What it does |
|---|---|
| Sensitivity | shifts the level the analysis treats as loud (−24…+24 dB) |
| Reactivity | how fast the visuals follow the music (0.05…20 s response) |
| Motion | overall visual speed (0…2) |
| Travel | signed camera speed along the scene's path (geodesic in curved scenes) |
| Complexity | the scene's detail within the quality tier's caps |
| Palette, Hue, Exposure, Bloom, Feedback | the look (feedback trails are capped at 92 %) |
| Audio amount | how much the music moves the scene (0 = not at all, exactly) |
| Stereo | how much width, balance and correlation move it |
| Scale, Curvature radius, Symmetry, Deformation, Dimension rotation, Density | scene-specific; the tooltip says what each means in the current scene, and which variants use it |
| Seed | deterministic starting state (same seed, same scene, same start) |
| Response Style | how fast the visuals answer the music: **Legacy** (the 0.1 smoothing, what old sessions load with), **Drone** (slow, for sustained music), **Balanced** (default), **Performance** (fastest: attacks and chord changes answer within a few frames) |
| Scene Extension | Off uses Scene; otherwise picks a newer engine (Kaleidoscopic Infinity, Cosmic Odyssey) and overrides Scene, which keeps its value. The editor's scene list shows all fifteen and sets both for you |
| Palette Extension | Off uses Palette; otherwise picks a full-spectrum map (Full Spectrum, Plasma, Turbo-inspired, Inferno-inspired, Iridescence, Cosmic Aurora, Psychedelic Cycles). The editor shows each palette as a gradient strip |
| Color Mapping | what chooses the colour: the scene's own scalar (Native), its geometry, depth, the integrated flow, the spectrum (pitch classes and peaks colour separate regions), or a hybrid |
| Spectral Color | how much the music's pitch classes and spectral peaks colour separate regions of the scene |
| Color Motion, Saturation, Reverse Palette | colours travelling through the palette (signed), saturation (100 % as designed), palette run from its other end |
| Pause visuals | freezes the visuals (automatable; audio is never paused) |

**Seeds.** Changing the seed restarts the scene from another deterministic starting state, through
a short fade (longer in Comfort mode). Rendering the same audio with the same state and seed gives
the same pictures on the same GPU and driver (`cargo xtask render`).

## Scenes

Each scene and its variants, with the mathematics behind them, is described in
[GEOMETRY.md](GEOMETRY.md). In short:

* **Slit Gate** — streaming light corridors (radial or parallel slit); each ribbon is a band.
* **Julia Abyss** — Julia sets along the Mandelbrot set's boundary; escape-time or log-polar tunnel.
* **Mandelbulb** — powers 2 to 10.
* **Mandelbox / IFS Cathedral** — Mandelbox interiors (scale −1.5 and +2) and a Menger corridor.
* **Hyperbolic Labyrinth** — rooms tiled by hyperbolic triangle groups, seen from just above the
  walls when the rooms are small (Curvature radius near 1) and from inside when they are large;
  or the Poincaré disk. Curvature radius changes the space, not the zoom.
* **Spherical Continuum** — the 3-sphere: Hopf fibres, the 600-cell's vertices, the Clifford torus.
  Look far enough and you see the scene again behind you.
* **Hyperspace** — the five regular polytopes of four dimensions rotating in 4D.
* **One-Sided Universe** — the Möbius strip and two Klein bottles; the markers come back on the
  other face after each lap.
* **Paradox** (formerly Impossible Cathedral) — impossible architecture floating in a void. *Eternal
  Ascent*: a staircase circuit that rises forever. *Spatial Contradiction*: walkways that close after
  two right turns, and a tribar that only closes from one place. *Gravity Paradox*: a frame whose
  every doorway turns gravity a quarter turn. *Recursive Megastructure*: a structure that contains
  smaller copies of itself, travelled through without end. Doorways (and, for the recursion, a
  change of scale) join the space to itself; the camera keeps pulling back to show it from outside.
* **Chaotic Attractor** — Lorenz, Rössler, Aizawa, Thomas. Scale moves the system's parameter only
  through values where it is chaotic.
* **Gyroid Ocean** — the gyroid, Schwarz P and D labyrinths, and a helicoid staircase.
* **Quasicrystal** — Penrose rhombs and Ammann–Beenker tiles; Dimension rotation shifts the
  Ammann–Beenker window (tiles flip locally).
* **Curvature Well** — lensing rings with a luminous disk, a binary lens, and a two-sided throat
  the camera passes through. An artistic approximation, not general relativity.
* **Kaleidoscopic Infinity** — patterns folded by N mirrors (3 to 24): a nested mandala, an endless
  mirrored tunnel, a fractal prism. Each frame has exactly the mirrors' symmetry; chords step the
  number of mirrors (with a short cross-fade), each spectral peak lights its own layer.
* **Cosmic Odyssey** — a journey through a seeded universe: star fields, planets and moons, ringed
  gas giants with asteroid belts, nebulae, voids and dark bodies with burning disks. *Interstellar
  Drift* is slow; *Relativistic Flight* streaks and crowds the sky forward (cinematic, not
  physics); *Beyond Andromeda* crosses star clouds toward a spiral galaxy; *Singularity Passage*
  flies through the throat of a dark body into the next region. Travel is the speed (negative
  flies backward); the music accelerates it, chord changes surge it (at most every 4 s), and
  Symmetry turns the view toward passing worlds. Scales and speeds are artistic.

## Presets

Thirty factory presets cover every engine; the sixteen of 0.1 keep their names, and fourteen are
new (Paradox, Kaleidoscopic Infinity, Cosmic Odyssey, and the reworked Gyroid Ocean and Quasicrystal). Each says in
its description which response style it uses. Choosing one updates the parameters as one coherent
change your host can undo; bypass and Pause visuals are left as they are.

**Your presets.** Panel › Preset library: type a name and **Save** (an existing file is never
replaced unless you tick "Replace an existing file"); click a name to load it. They are
`.stargatepreset` files in

* Linux: `~/.config/stargate/presets` (or `$XDG_CONFIG_HOME/stargate/presets`),
* Windows: `%APPDATA%\stargate\presets`,

or in `$STARGATE_PRESET_DIR` if you set it. To share a preset, copy its file; to import one, copy
it into the folder and press Refresh. Files that are not valid presets are skipped and counted,
never applied.

## Modulation

Panel › Modulation: up to 12 routes from an analysis source (RMS, peak, seven bands, centroid,
spread, entropy, flux, onset, gated pitch, pitch confidence, harmonicity, stereo correlation, width
and balance, slow evolution; and since 0.2 the fast level, dynamics, musical change, spectral
change, sub/bass/high attacks, register, chroma spread and peak spread) to a destination (scale,
curvature radius, camera travel, density, fine detail, emission, hue, palette warmth, complexity,
ripple, symmetry, left/right field, rotation plane, deformation; since 0.2 colour phase, colour
spread and pulse). The response style decides how fast each kind of source answers: attacks on a
fast layer, chords and changes on a musical layer, level and evolution on a slow one. Each route has a signed amount, a response time, a polarity and a
curve. Routes to a destination the current scene does not have are marked "(n/a)" and do
nothing. Audio amount scales them all; at 0 the scene ignores the audio exactly.

## Rendering and comfort

Panel › Rendering: quality tier (Low ½ resolution, Medium ¾, High full; each caps ray steps and
iterations), frame-rate cap (30 or 60), Comfort mode (on by default: slower transitions, less
bloom and ripple, slower crossfades of the kaleidoscope's mirrors, and in Cosmic Odyssey a lower
top speed, shorter streaks and less roll), Analysis strip. These are your preferences, saved with the session but not
automatable.

The visuals move continuously. Every scene is tested against flashing, but photosensitivity safety
is not guaranteed; pause (Space) or close the editor whenever you like.

## When something goes wrong

* **"No usable GPU adapter"**: the machine has no working Vulkan/D3D12/OpenGL driver for this
  window. Update the graphics driver; audio is unaffected.
* **The editor shows an error and Retry**: the GPU device was lost (driver reset, sleep). Retry
  recreates it.
* **Slow rendering**: lower the quality tier or the window size; software adapters are slow by
  nature.
