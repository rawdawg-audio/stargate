# Geometry of the fifteen engines

What each engine computes, what it approximates, and which test checks it. The rule (ADR 0003): real mathematics only.
A warped Euclidean picture is never labelled as curvature; a missing engine is never routed to another; a control that
does nothing in a scene is disabled there with its reason. Every engine has a CPU reference in `crates/geometry/src/`,
and the production WGSL (`crates/geometry/shaders/`) is compared with it on a real adapter
(`crates/render/tests/sg0*_probes.rs`).

Fidelity labels shown in the editor: **exact** (the rendered structure is the named object, sampled), **projection**
(an exact object seen through a declared projection), **immersion** (an exact surface drawn in R³ where it must
intersect itself), **non-physical** (an explicit identification no Euclidean space has), **artistic** (an artistic
model with a declared law).

Common to all: every shader loop has a constant bound (`sg11_shaders`), cameras move with time (not frames), positions
are recentred or wrapped so that no coordinate grows without bound, and the quality tier caps steps and iterations
(Low 64 steps / 6 iterations at ½ resolution, Medium 96 / 8 at ¾, High 160 / 12 at full).

## 0 Slit Gate — artistic

Procedural slit-scan optics: two receding planes (radial or parallel slit) striped by seven ribbons, one per analysis
band, that travel toward the camera. The travel position wraps with the artwork's 64-unit period. Tests: each band
lights its own ribbon, travel moves the planes (`sg05_probes`).

## 1 Julia Abyss — exact

Filled Julia sets of `z ← z² + c`, smooth escape-time colouring. `c` travels just inside/outside the main cardioid of the
Mandelbrot set, `c(θ) = e^{iθ}/2 − e^{2iθ}/4` scaled by the Scale control, where Julia sets are most intricate. The view
drifts toward a boundary point of the set found on the CPU and zooms at most ×32 beyond the Zoom control, so f32 pixel
spacing stays above ~10⁻⁵. The tunnel variant is a log-polar map of the same set centred on a boundary point. Tests:
reference escape points, the c path is the cardioid boundary, boundary points have inside and outside neighbours
(`sg05_fractals`); GPU escape agreement 100 %, smooth-count error ≤ 0.1 % (`sg05_probes`).

## 2 Mandelbulb — exact

The spherical-power recurrence `z ← zⁿ + c` (n = 2…10 by variant) in spherical coordinates, rendered by sphere tracing
the derivative distance estimate `½·|z|·ln|z|/|z'|` with a power-dependent conservative step factor (0.6–0.9).
Iterations follow Detail with hysteresis, never above the tier cap. Tests: the estimate is finite and never steps over
the set (`sg05_fractals`); GPU hit agreement 100 %, hit-distance error ≤ 0.18 % (`sg05_probes`).

## 3 Mandelbox / IFS Cathedral — exact

Box fold, sphere fold, scale and translation (Mandelbox, scale −1.5 "cathedral" or +2 "citadel"), or the Menger sponge
IFS; at most 12 iterations; conservative distance estimates. Hits stop at half a pixel's cone (cone level of detail),
so sub-pixel detail is not resolved and does not shimmer. The camera flies a closed loop that the CPU reference keeps
clear of the surface; the Menger variant follows its central corridor (period 2, wrapped). Tests: `sg05_fractals`.

## 4 Hyperbolic Labyrinth — exact on the H² factor

The space is H²×R: the hyperboloid model `−x₀² + x₁² + x₂² = −1` of H² (Lorentz form `⟨a,b⟩ = −a₀b₀ + a₁b₁ + a₂b₂`)
times a vertical line, curvature `K = −1/R²` on H² only, R = Curvature Radius (0.5…8). The floor is tiled by a
hyperbolic triangle reflection group — (2,3,7), (2,4,5) or (3,3,4), each checked hyperbolic by the exact integer test
`1/p + 1/q + 1/r < 1` — and the walls are the images of one mirror, extruded as arches of fixed **absolute** height and
thickness, so R changes the geometry, not the zoom. Rays are geodesics of the product metric: a hyperbolic geodesic
`cosh(s)·p + sinh(s)·u` horizontally and a straight line vertically; points are folded into the fundamental triangle by
at most 64 reflections. The camera moves along H² geodesics with parallel transport and is recentred by group
reflections (the tiling is invariant, the view does not jump). When a room's inradius is below 1.5 units (at R = 1 every
group's rooms are 0.55–0.76 across) the camera flies just above the walls and looks down into the rooms; larger rooms
are walked through. The camera's height always clears the actual wall top; the eye's clearance from the walls is
checked against the kernel's own distance function at every step. The fourth variant is the Poincaré disk (a
projection). Tests: hyperboloid points and geodesic arc length, reflections are Lorentz isometries, folding, frame
transport, product geodesics, R changes geometry (`sg06_curved`); GPU vs CPU 100 % agreement, depth p95 0.07 %, and
changing R alone changes over a quarter of the depths by more than 10 % (`sg06_probes`).

## 5 Spherical Continuum — exact

The 3-sphere of radius R in R⁴ (`K = +1/R²`). Rays are great circles `cos(s/R)·p + sin(s/R)·d` that return after 2πR, so
the far side of the universe reappears behind near objects. Objects are geodesic tubes around Hopf fibres, balls at the
120 vertices of the 600-cell, or a shell around the Clifford torus, all with exact S³ distances. The camera is an
orthonormal 4-frame travelling along a great circle; Dimension Rotation applies an isoclinic rotation of SO(4) (left
multiplication by a unit quaternion). Tests: great circles close after 2π, arc length, Hopf-fibre and Clifford distances
match brute force (`sg06_curved`); GPU vs CPU 99.9–100 % agreement, depth p95 0.08 % (`sg06_probes`).

## 6 Hyperspace — projection

Genuine 4D vertex and edge sets: tesseract (16 vertices / 32 edges), 16-cell (8/24), 24-cell (24/96), 120-cell (600/1200),
600-cell (120/720), edges derived from the metric (nearest-neighbour distance), even permutations by inversion counting.
Rotations in the six coordinate planes, a perspective projection from an eye on the +w axis blended with orthographic by
Symmetry, visibility fading to zero near the projection pole. Tests: counts, degrees, edge lengths, orthonormal plane
rotations preserve distances, the projection is finite and clipped at the pole (`sg07_hyperspace`).

## 7 One-Sided Universe — immersion

* Möbius strip `((1 + w·v/2·cos(u/2))·(cos u, sin u), w·v/2·sin(u/2))`, u ∈ [0, 2π), identification `(u + 2π, v) ~ (u, −v)`.
* Klein bottle, figure-8 immersion `r = a + cos(u/2)·sin v − sin(u/2)·sin 2v`, identification `(u + 2π, v) ~ (u, −v)`.
* Klein bottle, the classic "bottle" polynomial immersion, identification `(u + π, v) ~ (u, π − v)`.

Both identifications reverse orientation, so the surfaces are one-sided; the Klein immersions intersect themselves in
R³ by necessity (no embedding exists), which is shown, not hidden. Meshes are tessellated on the CPU (the seam column
coincides with the first at the identified v), displaced on the GPU by a ripple that is odd across the seam so the
surface still closes, and lit on both faces. Markers travel along u and change face at every seam crossing. Tests: each
seam identifies points and reverses the normal, the ripple is odd, markers change face each lap with a continuous
position (`sg07_topology`); in the rasterized image every neighbouring pixel pair across the seam changes face and no
pair elsewhere does (`sg07_probes`).

## 8 Paradox — non-physical (formerly Impossible Cathedral)

Engine 8 was renamed and rebuilt at the owner's request (2026-12-12): abstract impossible architecture floating in a void.
No Gothic forms and no interiors: floating flights, walkways, frames, platforms and pylons, with iridescent surfaces and
emissive edges. Engine ID 8 and the released variant indices keep their mathematics; the release name "Impossible
Cathedral" still parses to 8.

**Spatial identifications.** One Euclidean chart. Doorways are rectangles with a rigid transform `x' = Rx + t`,
`d' = Rd`; rays cross at most 6 of them (a constant shared with the kernel and checked); doorway alcoves keep each portal
plane in free space. Every closed walk composes to a **non-identity** isometry:

| Index | Variant | Identification | Holonomy of one circuit |
|---|---|---|---|
| 0 | Eternal Ascent | four floating flights around a void (a Penrose staircase circuit); the top landing's doorway is glued to the first step | vertical translation by −H: the circuit rises forever |
| 1 | Spatial Contradiction | three walkways with two right turns, closed by a doorway | half turn about the vertical: two right turns close the loop |
| 2 | Gravity Paradox | an open frame of square section; each face carries its own walkway and structures; the end doorway (a square on the axis, mapped onto itself by the roll) is glued to the start | quarter roll about the axis: each lap turns gravity onto the next face; four laps close |
| 3 | Recursive Megastructure | no doorway: the levels Sᵏ(U), k = −1…4, of a D6-symmetric unit U under the similarity S (scale 0.45, twist 0.55 rad about a tilted axis through the origin) | the similarity S itself: scale and orientation change |

Scale-changing identification is a **similarity**, not a rigid transform: `Similarity` (scale, rotation, translation)
has its own inverse, composition and validity check, and `Rigid` stays reserved for the doorways.

**Recursion without precision loss.** The camera follows `S^λ(c₀)` (a spiral through the levels) and, at λ = 1, is
re-expressed by `S⁻¹`. The scene is self-similar, so the picture continues. Each level's thickness is weighted by its
level relative to the camera (`k − λ`): the tiny levels and the huge ones thin out continuously, and the
re-expression changes nothing on screen. Coordinates stay within one level of the base point however long the camera
travels. The unit's distance is exact after folding the azimuth into one 30° wedge (D6 symmetry): one platform, one
spine and one arched flight per level.

**Perspective paradox.** Variant 1 holds a tribar: three square beams A→B (+x), B→C (+y), C→D (+z) with
D = A + L(1, 1, 1). Seen along (1, 1, 1) D hides behind A and the open path reads as a closed triangle. The camera's
pull-back peak lies on that line, and the alignment forms and breaks as it moves. These are real 3D beams; nothing is
drawn in screen space.

**Contradictory gravity.** Up-vectors: in variant 2 the walker's up is carried through every doorway with the pose,
and by every ray (lighting agrees across the roll seam). In variant 3 the up is the transported `S^λ` of the unit's
axis. Six floating clusters (variants 0–2) each have their own up-axis. They turn by quarter turns about it, between
compatible configurations, when a musical change arrives (and drift with the drone's evolution). Each stays inside a
bounding sphere that every camera path clears.

**Camera.** It walks the circuits and pulls back in the middle of every side (never at a doorway) to show them from
outside: out and up, looking back at the circuit (variant 0) or along the tribar's line (variant 1). In variant 2 it
glides to the frame's axis, where all four gravities are visible at once. In variant 3 it spirals through the levels.

**Tests.**
- `sg07_topology`: transforms rigid and undone by their reverse, the designed holonomies, the camera path continuous up
  to them, the traversal cap.
- `co05_paradox`:
  - the roll portal (rigid, order four, pose carried exactly through the door);
  - the similarity (scale ≠ 1, not rigid, a continuous power `S^a ∘ S^b = S^(a+b)`);
  - the recursive camera (continuous through its re-expression, bounded coordinates, clearance ≥ 1.29 of its own scale
    at every level and depth);
  - every eye's clearance: the frame ≥ 0.70, its pull-back to the axis, the clusters and the tribar on every circuit;
  - the tribar lines up only at the pull-back peak.
- `co05_paradox_gpu`: the kernel against the CPU twins (`hall_distance`, `rec_distance`): 100 % hit and crossing
  agreement on all four laps and at twelve recursion levels.
- `sg07_probes`: walking through every doorway, and through the recursion's re-expression, changes the picture no more
  than an ordinary step while the camera's coordinates jump by the holonomy (or by 1/0.45).

## 9 Chaotic Attractor — exact

Seeded particles (pool of 32768; 8192 / 16384 / 32768 per tier) integrated with classical fixed-step RK4 on

* Lorenz `ẋ = σ(y − x), ẏ = x(ρ − z) − y, ż = xy − βz`, σ = 10, β = 8/3, step 0.004;
* Rössler `ẋ = −y − z, ẏ = x + ay, ż = b + z(x − c)`, a = b = 0.2, step 0.02;
* Aizawa `ẋ = (z − b)x − dy, ẏ = dx + (z − b)y, ż = c + az − z³/3 − (x² + y²)(1 + ez) + fzx³`, b = 0.7, c = 0.6, d = 3.5,
  e = 0.25, f = 0.1, step 0.01;
* Thomas `ẋ = sin y − bx, ẏ = sin z − by, ż = sin x − bz`, step 0.1.

The Scale control moves the varied parameter (ρ, c, a, b) only through intervals where the largest Lyapunov exponent was
measured positive: Lorenz ρ ∈ [24.8, 34]; Rössler c ∈ [5.6, 5.95] ∪ [6.05, 6.62]; Aizawa a ∈ [0.949, 0.962] ∪
[0.978, 0.995]; Thomas b ∈ [0.035, 0.075] ∪ [0.196, 0.199]. The usual "safe" ranges contain periodic windows (Rössler
near c = 6.0 and 6.65, Aizawa below 0.948 and at 0.963–0.976, and Thomas at its often quoted b = 0.19), where the orbit
settles on a limit cycle; the intervals avoid them. Trails are each particle's own past samples, ageing continuously with
the sampling phase (no brightness pulse). An escaped or non-finite particle is reset deterministically to a living
particle's state, and its trail collapses. Tests: fourth-order convergence (error ratio 15.8–16.0 when halving the
step), Lorenz λ₁ = 0.903 (published ≈ 0.906), λ₁ > 0 at every reachable parameter, bounded orbits, deterministic seeding
and reset, a stopped clock (`sg08_attractors`).

0.2: the camera breathes in and out along its orbit, and the spectral peaks light the particles of their own slots. Both
are camera and material only; the integration, its step and the parameter intervals are unchanged (an audio-driven
integration speed was tried and rejected: it made the orbits pulse in silence).

## 10 Gyroid Ocean — exact

Walls are the solid `|f − c| < t` (level offset c, half thickness t) of, in cell coordinates `q = k·p`:

* gyroid `f = sin x cos y + sin y cos z + sin z cos x`,
* Schwarz P `f = cos x + cos y + cos z`,
* Schwarz D `f = sin x sin y sin z + sin x cos y cos z + cos x sin y cos z + cos x cos y sin z = cos(x − y) sin z + sin(x + y) cos z`,
* helicoid `F = x sin(z/a) − y cos(z/a)` (the surface `(r cos u, r sin u, a u)`), bounded to r ≤ 3.

A field value is not a distance. Each march step is `g/L` with `g = |f − c| − t` and L a proven bound of |∇f|: √6 for the
gyroid and D (Cauchy–Schwarz on each component), √3 for P, and `√(1 + r²/a²)` at the step's farthest radius for the
helicoid (whose distance is also at least `r − R`). A ray has hit once the bound is below `10⁻³·(1 + s/4)`; no step is
longer than the bound, so no wall is stepped over (a forced minimum step once tunnelled through a sliver at the helicoid's
rim). The camera flies along a line on which f ≤ −1 (gyroid along x at y = −π/2, z = 0; P along x at y = z = π; D along
(1, −1, 0) at z = 0 with x + y = −π/2), so its clearance `(1 + c − t)/L` is a bound, not a hope; it orbits outside the
helicoid. Tests: periodicity, the D product form, the helicoid parametrization and screw symmetry, gradients within the
bounds (the gyroid and D actually reach √3 of √6), clear paths, a march that never steps over a wall
(`sg08_fields`); GPU vs CPU march 100 % agreement, depth p95 0.07 % (`sg08_probes`).

0.2 ("Ocean of Consciousness"): the eye weaves around its clear line within half the proven clearance, so the bound
still holds with margin (`co06_gyroid`); the light is material only — iridescence by view angle and cell coordinate,
ribbons running along a cell axis chosen by the pitch-class balance (a chord change turns them), glints and depth fog.

## 11 Quasicrystal — exact

* **Penrose P3** by Robinson-triangle substitution: thin halves (apex 36°) and thick halves (apex 108°);
  `P = A + (B − A)/φ → (0, C, P, B), (1, P, C, A)` and `Q = B + (A − B)/φ, R = B + (C − B)/φ →
  (1, R, C, A), (1, Q, R, B), (0, R, Q, A)`, from a sun wheel 22 levels deep, pruning triangles whose bounding circle
  misses the region around the camera (a bounded hierarchy; regenerating elsewhere yields the same tiling).
* **Ammann–Beenker** cut and project from Z⁴: parallel basis `(cos iπ/4, sin iπ/4)`, perpendicular `(cos 3iπ/4,
  sin 3iπ/4)`, window `W = π⊥([−½, ½]⁴)` (a regular octagon, tested as a zonogon), phason shift γ in perpendicular space
  (the Dimension Rotation control). Vertices by breadth-first search over ±eᵢ from an accepted point near the camera;
  tiles are the squares and 45° rhombs whose four corners are accepted.

Tests: Robinson shapes and exact substitution counts, thick/thin → φ, exact coverage and edge-to-edge pairing, seven
undecorated vertex configurations (de Bruijn's eight decorated types; two differ only in their arrows), five-fold
symmetry, no translation repeats a patch, rhombs/squares → √2, eight equal Bragg peaks at the predicted
`k = π·Σ mᵢeᵢ` (intensity 0.504 against a background of 2·10⁻⁵), local phason flips, patches agree where they overlap
(`sg08_tilings`); the rasterized tiles equal the CPU tiling pixel by pixel (`sg08_probes`).

0.2 ("Crystalline Apocalypse"): each tile rises as a tower with a tapered cap over its rhomb's centre (the internal
diagonal is an unlit fold, never an edge). Heights come from the tiling's own hierarchy — the Penrose ancestors two and
four substitutions up, which are exact tiles of the inflated tilings, so a district is a real super-tile — or from an
Ammann–Beenker tile's depth in its window, and from the music: the twelve pitch classes are dealt over the tiles'
orientation classes, so an equal-loudness chord change redistributes the towers. Both halves of a rhomb get the same
district, heights are capped below the camera's lowest glide altitude, and the probe draws everything flat
(`co07_quasicrystal`).

## 12 Curvature Well — artistic approximation

Not Schwarzschild or Kerr relativity and not a real wormhole. Rays are integrated (velocity Verlet, speed renormalised,
steps bounded by the tier) through a softened point-mass field `a(r) = −2k·r/(|r|² + r_c²)^{3/2}`, one or two lenses.
In the Born approximation this deflects a ray of impact parameter b by `α(b) = 4kb/(b² + r_c²)`: the declared `θE²/b`
law away from the core (`θE² = 4k/D` for a lens at distance D), zero at b = 0, nothing divides by zero. Rays within a
cutoff radius are absorbed (a shadow). The throat variant glues two flat copies of space at a sphere: a ray reaching it
continues outward on the other copy under that copy's sky. Tests: the deflection is finite at every impact parameter and
converges to the declared law as k → 0 (the second-order term halves with k; the kernel's step adds about 1.4 %), the
Einstein ring forms within 7 % of θE and is round, the binary lens is mirror symmetric, throat crossings, the cutoff
(`sg08_lensing`); GPU vs CPU integration 100 % outcome agreement, direction p95 2.4·10⁻⁴ rad (`sg08_probes`).

0.2: a luminous accretion-like disk in the lens plane, met by the same bounded ray integration (so its far side is bent
into view), coloured by a temperature-like ramp and the pitch classes around it; an artistic photon ring at the
shadow's edge; seeded planets in the lensed sky; a camera that approaches and recedes, or (throat) passes radially
through the sphere into the other copy, glued exactly there (`co08_secondary`; the GPU twin starts on the camera's
side, `Lens::trace_from`).

## 13 Kaleidoscopic Infinity — artistic (exact symmetry)

Procedural fields folded by the dihedral group D_N. A screen point (after the global rotation) has log-polar
coordinates `ρ = ln r`, θ; after a log-spiral twist `θ' = θ − twist·ρ` the angle is folded into one mirror wedge,
`f(θ') = |mod(θ' + α, 2α) − α|`, α = π/N, and every field is evaluated on (ρ, f) only. Each frame is therefore exactly
invariant under the N rotations by 2π/N and the N reflections of D_N (in the twisted coordinates; with twist 0 the
ordinary mirrors through the centre). Variants: Chromatic Mandala (nested layers of contour rings on log scales, an
angular motif in the wedge), Infinite Mirror Tunnel (nested regular N-gon chambers in log depth, each turned by a
multiple of α, which keeps the mirrors), Fractal Prism (a 20-step Julia iteration `z ← z² + c` on the folded point,
its orbit trap as the field). The fields themselves are artistic.

N = 3 … 24 follows Symmetry with hysteresis (a change needs 0.85 of a step) plus a step chosen by musical changes
(0, +2, −2, +4, bounded), and changes only by a cross-fade of two exact patterns (0.8 s, 1.6 s with comfort; the mixture
during the fade is not symmetric and is not claimed to be). At most 6 layers; the centre is finite (a core of radius
0.02). Bass widens the pattern and speeds the log-depth travel, each spectral peak lights its own layer, transients send
a ripple outward. Tests: rotation and reflection invariance at 18 000 points for every variant, N and twist, a finite
centre, N matters, bounds, hysteresis and fades of at most 49 frames (`co09_kaleidoscope`); the kernel computes the
twin's field on 100 % of pixels for every variant (`co09_kaleidoscope_gpu`).

## 14 Cosmic Odyssey — artistic

A flight through a seeded universe (`crate::cosmos`, engine `engines/cosmic.rs`, kernel `shaders/cosmic.wgsl`). Scales
are compressed (bodies of tens of units, regions of a few hundred) and the speeds cinematic, apparently faster than
light in Relativistic Flight. It is not an astrophysical simulation and does not claim to be one.

* **World.** The camera flies along the z axis. Space is cut into chunks of 120 units; chunk k's content depends only on
  (seed, k, variant, tier), so a chunk revisited forward or in reverse is identical. Only chunks k − 2 … k + 8 around
  the camera's chunk exist, rebuilt when the camera changes chunk; their positions are uploaded relative to the camera
  chunk's origin (the integer chunk index carries the distance), so float32 never sees a large coordinate. Caps per
  chunk and tier: stars 300 / 700 / 1500, asteroids 40 / 100 / 200, veils 10 / 16 / 22, bodies 3.
* **Regions.** Three chunks each, in a per-variant cycle of stellar field, planet and moon fly-by, gas giant with rings
  and an asteroid belt in its ring plane, nebula, gravitational well, void (the seed shifts the start; no region
  follows itself). The sky blends toward the next region over the last chunk.
* **Clearance by construction.** Every body sits off the axis by its extent (ring or disk included) at the largest
  body scale (1.3) plus 10 units; asteroids by their radius plus 4; near stars by 6. The camera stays on the axis and
  only turns its view, so it never enters or clips anything. The exception is the throat of Singularity Passage,
  which sits on the axis: a camera that would enter the ball of radius 9 around it is carried across it (the ball is
  excised and its poles on the axis identified), an explicit passage. Inside its shadow the throat shows the next
  region's sky, so the view through it continues after the crossing; a soft glow from the centre marks the passage
  (never a full-screen flash).
* **Drawing.** Bodies and asteroids are analytic: camera-facing quads that cover the tangent cone (or the whole view
  when the eye is near a throat's disk), ray-cast per pixel against the sphere and its ring or disk annulus, or
  against the asteroid's ellipsoid tumbling about its own axis, with true depth (`frag_depth`). Planets and moons are
  lit by a key light with a soft terminator; a ring is shadowed by its planet. A disk's temperature-like ramp follows
  the thin-disk scaling T ∝ r^(−3/4), its streaks turn at the Kepler rate ∝ r^(−3/2), and the approaching side is
  brighter (Doppler-like, artistic). Near stars are world-anchored motion streaks: the segment between where the star
  is and where it was one exposure ago, dimmed by the inverse square of the distance. The sky is direction-seeded: two
  star layers on grids never finer than the pixels allow, nebula noise, a galactic band or (Beyond Andromeda) a spiral
  galaxy with two logarithmic arms. Relativistic Flight aberrates the distant sky with `cos θ' = (cos θ − β)/(1 −
  β cos θ)`, β ≤ 0.6 mapped from the cinematic speed. The strongest dark body lenses the sky with the softened point
  lens `β = θ − θE²·θ/(θ² + θc²)` (θE ≤ 0.6 rad), the same declared law as Curvature Well; the disk is drawn unlensed.
  Everything world-anchored fades out before the window's far edge, so a chunk entering it never pops in.
* **Motion and music.** Speed is `base · (travel + sign(travel) · boost · (0.3 + |travel|) / 2)` with base 140 / 700 /
  300 / 200 units/s per variant (×0.7 with comfort) and an audio boost from fast level, bass and its attacks, capped;
  it approaches its target with bounded acceleration (0.8 base/s, 0.45 with comfort), is signed (reverse travel backs
  up) and is zero at Travel 0 whatever the audio does. Musical changes surge the drive at most every 4 s; transients
  widen the streaks and send a ripple through the stars and veils; the spectral peaks light their own stars and veils;
  the low bands light the environment; the view turns toward the largest body ahead (Symmetry; halved by comfort, which
  also reduces speed, streaks and roll).

Tests: deterministic seeded chunks, per-tier bounds, no region following itself; every body, asteroid and star clears
the axis across 600 chunks × 3 seeds × 4 variants, and 60 000 random forward/back steps never leave the camera in a
throat; two hours of Relativistic Flight (3.5·10⁶ units) keep every uploaded coordinate below 1500 with an exact seam
at every window shift; reverse travel returns to identical chunks; speed smooth, signed, bounded and zero at Travel 0;
surges respect the cooldown; a 30 s flight crosses at least three regions and two kinds of object for every variant
(`co10_cosmic`); the kernel's bodies, rings, disks and tumbling asteroids, with their depth order, match the CPU ray
casts on 100 % of pixels for every variant (`co10_cosmic_gpu`).
