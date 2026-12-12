# ADR 0003 — Geometry engines, metrics and honesty labels

Status: accepted · 2026-12-12 (engine details are filled in per slice; `docs/GEOMETRY.md` is the reference)

## Decision

* One WGSL kernel per engine (`crates/geometry/shaders/<engine>.wgsl`) behind a shared prelude with the uniform block;
  the renderer, the headless tool and the tests compile exactly the strings `sg_geometry::shader_source` returns.
* Each engine has a CPU reference (`crates/geometry/src/...`) for its invariants; GPU probes compare rendered or
  probe-shader output with the CPU reference within documented tolerance.
* Every engine carries a `Fidelity` label shown in the editor: exact (bounded sampling), projection (declared),
  immersion, non-physical identification, artistic approximation. Nothing artistic is labelled as physics.
* Camera state is geometry-aware: Euclidean scenes use an orthonormal basis; H²×R a Lorentz frame on the hyperboloid
  plus a height; S³ an orthonormal 4-frame; 4D scenes plane rotations. Frames are re-orthonormalized on the render
  owner thread and positions that could grow are recentred by an isometry or wrapped by a period.
* Curvature: in H²×R and S³ the `curvature_radius` R scales the metric (K = −1/R² or +1/R²) with geodesics
  parameterized by arc length; R ∈ [0.5, 8]. Changing between engines is a fade through dark, never presented as a
  continuous change of topology.
* Bounds: every shader loop has a fixed maximum and early exit; iterations/steps never exceed the quality tier's hard
  cap; distance estimators are called estimators; scalar fields that are not distances use Lipschitz-bounded steps
  and bisection; singularities have explicit epsilons.
* An engine that does not exist in the build returns `None` from the factory and draws nothing — there is no
  stand-in routing to another engine.
