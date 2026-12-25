#!/usr/bin/env python3
"""Mutation check: break one behaviour at a time and confirm its test fails.

Each entry changes production code (one or more exact text replacements),
runs the test that is supposed to guard that behaviour, expects it to FAIL,
and restores the file. A mutation whose test still passes is SURVIVED (a
gap in the tests). GPU tests run on Mesa's software rasterizer
(LIBGL_ALWAYS_SOFTWARE=1) unless the environment says otherwise.

    python3 scripts/mutation_check.py [--out docs/verification/mutation.md] [--only NAME]

Every file is restored from the copy read before the mutation, also on
interruption. Run it on a clean working tree.
"""
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

C = ["-p", "stargate-core"]
G = ["-p", "stargate-geometry"]
R = ["-p", "stargate-render"]

# (name, gate, what breaks, file, old text(s), new text(s), cargo test args)
MUTATIONS = [
    # ---- audio path and core (SG-01 … SG-04, SG-10, SG-12)
    ("audio-copy", "SG-01", "the output is sanitised instead of copied",
     "crates/core/src/audio.rs", "    output.copy_from_slice(input);",
     "    for (o, i) in output.iter_mut().zip(input) {\n        *o = if i.is_finite() { *i } else { 0.0 };\n    }",
     ["-p", "stargate-clap", "--test", "sg01_clap_abi", "audio_is_bit_exact"]),
    ("bypass-capture", "SG-02", "audio is captured while bypassed",
     "crates/core/src/audio.rs", "        let want = !bypassed && ring.is_active();", "        let want = ring.is_active() || bypassed;",
     ["-p", "stargate-vst3", "--test", "sg01_vst3_abi", "capture_follows_the_editor_and_bypass"]),
    # The worker's own discontinuity() call after skipping a backlog is redundant (the
    # analyzer sees the index gap itself), so the analyzer's check is what is broken here.
    ("queue-gap", "SG-02", "the analyzer splices non-contiguous audio as if it were contiguous",
     "crates/core/src/analysis.rs", "        if self.next_index != Some(start) || self.generation != generation {",
     "        if self.generation != generation {",
     C + ["--test", "sg03_analyzer", "a_discontinuity_needs_a_whole_fresh_window"]),
    ("worker-join", "SG-02", "stopping the worker does not join its thread",
     "crates/core/src/worker.rs", "            let _ = h.join();", "            drop(h);",
     C + ["--test", "sg02_worker", "leaves_no_thread_behind"]),
    ("antiphase", "SG-03", "correlation loses its sign (antiphase reads as in phase)",
     "crates/core/src/analysis.rs", "            let corr = (slr / (sll * srr).sqrt()).clamp(-1.0, 1.0);",
     "            let corr = (slr / (sll * srr).sqrt()).abs().clamp(-1.0, 1.0);",
     C + ["--test", "sg03_analyzer", "antiphase"]),
    ("mapping-amount", "SG-04", "routes add a little even at amount 0",
     "crates/core/src/modulation.rs", "                out.0[r.dest.index()] += self.smoothed[i] * gain;",
     "                out.0[r.dest.index()] += self.smoothed[i] * gain + 1e-6;",
     C + ["--test", "sg04_modulation", "amount_zero_and_master_zero"]),
    ("unsupported-destination", "SG-04", "routes drive destinations the scene does not have",
     "crates/core/src/modulation.rs", "            if r.dest.applies(scene, variant) {", "            if r.dest.applies(scene, variant) || true {",
     C + ["--test", "sg04_modulation", "unsupported_destinations"]),
    ("event-order", "SG-10", "timed events apply in reverse order",
     "crates/core/src/offline.rs", "        events.sort_by_key(|e| e.sample);", "        events.sort_by_key(|e| std::cmp::Reverse(e.sample));",
     C + ["--lib", "same_position_last_event_wins"]),
    ("frame-bounds", "SG-10", "frame n reads one sample of the future",
     "crates/core/src/offline.rs", "        ((n as u128 * self.sample_rate as u128) / self.fps as u128) as u64",
     "        ((n as u128 * self.sample_rate as u128) / self.fps as u128) as u64 + 1",
     C + ["--lib", "boundaries_are_exact_and_monotone"]),
    ("state-version", "SG-12", "the state loader accepts any version",
     "crates/core/src/state.rs", "        Some(J::Num(v)) if v.fract() == 0.0 && *v >= MIN_STATE_VERSION as f64 && *v <= STATE_VERSION as f64 => Ok(*v as u64),", "        Some(J::Num(v)) => Ok(*v as u64),",
     C + ["--lib", "rejections_are_whole"]),
    ("preset-gestures", "SG-12", "applying a preset sends no begin gestures",
     "crates/editor/src/ui.rs", "            ctx.port.begin(id);\n            ctx.port.set(id, v);", "            ctx.port.set(id, v);",
     ["-p", "stargate-editor", "--lib", "a_preset_is_one_coherent_update"]),
    ("preset-overwrite", "SG-12", "saving a user preset replaces an existing file silently",
     "crates/core/src/library.rs", "    if path.exists() && !replace {", "    if false && path.exists() && !replace {",
     C + ["--lib", "existing_files_are_not_replaced_silently"]),
    # ---- curved spaces and 4D (SG-06, SG-07)
    ("lorentz-sign", "SG-06", "the Lorentz form loses its minus sign",
     "crates/geometry/src/hyperbolic.rs", "    -a[0] * b[0] + a[1] * b[1] + a[2] * b[2]", "    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]",
     G + ["--test", "sg06_curved", "hyperboloid_points"]),
    ("hyperbolic-wall-rise", "SG-06", "the camera's rise ignores the actual wall height",
     "crates/geometry/src/engines/hyperbolic.rs", "        let over = walls.height + 0.2;", "        let over = 1.12 * WALL_HEIGHT;",
     G + ["--test", "sg06_curved", "hyperbolic_camera_stays_bounded_and_out_of_walls"]),
    # The ray direction is normalised twice (camera space, then the tangent built from an
    # orthonormal frame); either one alone keeps it a unit tangent, so both are removed.
    ("spherical-ray-normalization", "SG-06", "S³ ray directions are not unit tangents",
     "crates/geometry/shaders/spherical.wgsl",
     ["    let local = normalize(vec3(pv.x, pv.y, focal));", "    let d = normalize(F.cam[2] * local.x + F.cam[3] * local.y + F.cam[1] * local.z);"],
     ["    let local = vec3(pv.x, pv.y, focal);", "    let d = F.cam[2] * local.x + F.cam[3] * local.y + F.cam[1] * local.z;"],
     R + ["--test", "sg06_probes", "spherical"]),
    ("projection-pole", "SG-07", "the 4D projection is not guarded at the pole",
     "crates/geometry/src/polytopes.rs", "    let k = d / denom.max(0.25 * d);", "    let k = d / denom;",
     G + ["--test", "sg07_hyperspace", "projection_is_finite_and_clips_at_the_pole"]),
    ("mobius-seam", "SG-07", "the Möbius strip gets a full twist (orientable)",
     "crates/geometry/src/topology.rs",
     "let r = 1.0 + width * v * 0.5 * (u / 2.0).cos();\n                [r * u.cos(), r * u.sin(), width * v * 0.5 * (u / 2.0).sin()]",
     "let r = 1.0 + width * v * 0.5 * u.cos();\n                [r * u.cos(), r * u.sin(), width * v * 0.5 * u.sin()]",
     G + ["--test", "sg07_topology", "each_seam_identifies_points_and_reverses_the_normal"]),
    ("mobius-seam-gpu", "SG-07", "the Möbius strip gets a full twist (rasterized check)",
     "crates/geometry/src/topology.rs",
     "let r = 1.0 + width * v * 0.5 * (u / 2.0).cos();\n                [r * u.cos(), r * u.sin(), width * v * 0.5 * (u / 2.0).sin()]",
     "let r = 1.0 + width * v * 0.5 * u.cos();\n                [r * u.cos(), r * u.sin(), width * v * 0.5 * u.sin()]",
     R + ["--test", "sg07_probes", "rasterized_surfaces_flip_orientation"]),
    ("portal-cap", "SG-07", "portal traversals are not capped",
     "crates/geometry/src/portals.rs", "        if crossed < MAX_TRAVERSALS {", "        if crossed < u32::MAX {",
     G + ["--test", "sg07_topology", "crossings_are_capped"]),
    ("portal-direction", "SG-07", "the doorway moves rays but does not turn them",
     "crates/geometry/shaders/paradox.wgsl", "d = portal_rot(c.k) * d;", "d = d;",
     R + ["--test", "sg07_probes", "walking_through_the_doorway"]),
    ("portal-rise", "SG-07", "the ascending loop's doorway drops by the wrong height",
     "crates/geometry/src/portals.rs", "let to = Rigid::translation([0.0, -h, 0.0]);", "let to = Rigid::translation([0.0, -h + 0.5, 0.0]);",
     R + ["--test", "sg07_probes", "walking_through_the_doorway"]),
    ("paradox-roll-up", "CO-05", "the walker's up is not carried through the roll doorway",
     "crates/geometry/shaders/paradox.wgsl", "ray_up = portal_rot(c.k) * ray_up;", "ray_up = ray_up;",
     R + ["--test", "sg07_probes", "walking_through_the_doorway"]),
    ("paradox-similarity-scale", "CO-05", "the recursion's similarity loses its scale (a rigid twist)",
     "crates/geometry/src/portals.rs", "Similarity { s: REC_S.powf(lambda), r: axis_rotation(REC_AXIS, lambda * REC_THETA), t: [0.0; 3] }",
     "Similarity { s: 1.0, r: axis_rotation(REC_AXIS, lambda * REC_THETA), t: [0.0; 3] }",
     G + ["--test", "co05_paradox", "the_recursion_is_a_similarity"]),
    ("paradox-spiral-height", "CO-05", "the recursive camera spirals in the ring plane",
     "crates/geometry/src/portals.rs", "pub const REC_CAM_Y: f64 = -1.6;", "pub const REC_CAM_Y: f64 = 0.0;",
     G + ["--test", "co05_paradox", "the_recursive_camera_keeps_its_clearance"]),
    ("paradox-level-weight", "CO-05", "recursion levels are weighted by their absolute index (popping at re-expression)",
     "crates/geometry/shaders/paradox.wgsl", "        let x = f32(k) - lambda;", "        let x = f32(k);",
     R + ["--test", "sg07_probes", "the_recursive_re_expression_is_seamless"]),
    # ---- Kaleidoscopic Infinity (CO-09)
    ("kaleido-fold", "CO-09", "the dihedral fold loses its mirror (rotations only)",
     "crates/geometry/src/kaleido.rs", "    (m - a).abs()\n}", "    m - a\n}",
     G + ["--test", "co09_kaleidoscope", "every_variant_is_invariant_under_the_dihedral_group"]),
    ("kaleido-kernel-fold", "CO-09", "the kernel's fold differs from the twin's",
     "crates/geometry/shaders/kaleidoscope.wgsl", "    return abs(m - a);", "    return m - a;",
     R + ["--test", "co09_kaleidoscope_gpu"]),
    ("kaleido-hysteresis", "CO-09", "N follows the control without hysteresis (flicker at a boundary)",
     "crates/geometry/src/engines/kaleidoscope.rs", "            if (req - self.n_to as f64).abs() > 0.85 {", "            if (req - self.n_to as f64).abs() > 0.0 {",
     G + ["--test", "co09_kaleidoscope", "n_is_bounded_has_hysteresis"]),
    # ---- Cosmic Odyssey (CO-10)
    ("cosmic-clearance", "CO-10", "bodies are placed for scale 1, so a larger Scale brings them onto the flight axis",
     "crates/geometry/src/cosmos.rs", "        let d = radius * ring.max(1.0) * BODY_SCALE_MAX + AXIS_MARGIN + extra;",
     "        let d = radius * ring.max(1.0) + AXIS_MARGIN + extra;",
     G + ["--test", "co10_cosmic", "every_body_clears_the_axis"]),
    ("cosmic-passage", "CO-10", "the passage reports a crossing but leaves the camera inside the throat",
     "crates/geometry/src/cosmos.rs", "                return (to + 2.0 * PASSAGE_R, true);", "                return (to, true);",
     G + ["--test", "co10_cosmic", "every_body_clears_the_axis"]),
    ("cosmic-recentre", "CO-10", "instances are uploaded in world coordinates (no recentring)",
     "crates/geometry/src/engines/cosmic.rs", "        let o = k as f64 * CHUNK_LEN;", "        let o = 0.0 * k as f64;",
     G + ["--test", "co10_cosmic", "the_window_recentres"]),
    ("cosmic-acceleration", "CO-10", "the speed jumps to its target (no bounded acceleration)",
     "crates/geometry/src/engines/cosmic.rs", "        self.speed += dv;", "        self.speed = target + 0.0 * dv;",
     G + ["--test", "co10_cosmic", "speed_is_smooth"]),
    ("cosmic-cooldown", "CO-10", "every musical change surges the flight (no cooldown)",
     "crates/geometry/src/engines/cosmic.rs", "        if d.change > self.last_change + 0.3 && self.since_surge >= SURGE_COOLDOWN {",
     "        if d.change > self.last_change + 0.3 {",
     G + ["--test", "co10_cosmic", "surges_respect_their_cooldown"]),
    ("cosmic-kernel-tumble", "CO-10", "the kernel draws the asteroids without their tumble",
     "crates/geometry/shaders/cosmic.wgsl", "    let an = ax.w * spin_phase();", "    let an = 0.0 * ax.w * spin_phase();",
     R + ["--test", "co10_cosmic_gpu"]),
    ("cosmic-kernel-depth", "CO-10", "the bodies' true depth is replaced by a constant (occlusion by draw order)",
     "crates/geometry/shaders/cosmic.wgsl",
     "    o.depth = clamp(lin_depth(t * dot(rd, F.cam[2].xyz)), 0.0, 1.0);\n    if (probe_on()) {\n        o.color = vec4(t, f32(kind)",
     "    o.depth = 0.5;\n    if (probe_on()) {\n        o.color = vec4(t, f32(kind)",
     R + ["--test", "co10_cosmic_gpu"]),
    # ---- attractors, fields, tilings, lensing (SG-08)
    ("rk4-weights", "SG-08", "RK4 with wrong weights",
     "crates/geometry/src/attractors.rs", "add3(add3(k1, scale3(k2, 2.0)), add3(scale3(k3, 2.0), k4))", "add3(add3(k1, scale3(k2, 1.0)), add3(scale3(k3, 3.0), k4))",
     G + ["--test", "sg08_attractors", "rk4_matches"]),
    ("periodic-window", "SG-08", "Thomas's range reaches into a periodic window",
     "crates/geometry/src/attractors.rs", "System::Thomas => &[(0.035, 0.075), (0.196, 0.199)],", "System::Thomas => &[(0.035, 0.08), (0.196, 0.199)],",
     G + ["--test", "sg08_attractors", "every_reachable_parameter_is_chaotic"]),
    ("attractor-reset", "SG-08", "escaped particles are not reset",
     "crates/geometry/src/engines/attractor.rs", "        self.reset_escaped(p);\n", "",
     G + ["--test", "sg08_attractors", "escaped"]),
    ("attractor-trail-collapse", "SG-08", "a reset particle keeps its old trail (streak)",
     "crates/geometry/src/engines/attractor.rs",
     "            for k in 0..HISTORY {\n                self.history[i * HISTORY + k] = f32x3(self.states[i]);\n            }\n            self.resets += 1;",
     "            self.resets += 1;",
     G + ["--test", "sg08_attractors", "escaped"]),
    ("gyroid-lipschitz", "SG-08", "the gyroid's gradient bound is too small",
     "crates/geometry/src/periodic.rs", "            Field::Gyroid | Field::SchwarzD => 6f64.sqrt(),", "            Field::Gyroid | Field::SchwarzD => 1.2,",
     G + ["--test", "sg08_fields"]),
    ("helicoid-lipschitz", "SG-08", "the helicoid's bound ignores the radius",
     "crates/geometry/src/periodic.rs", "                let r = (q[0] * q[0] + q[1] * q[1]).sqrt() + reach;\n                (1.0 + r * r / (HELIX_A * HELIX_A)).sqrt()",
     "                let _ = reach;\n                1.0",
     G + ["--test", "sg08_fields"]),
    ("clear-line", "SG-08", "the Schwarz P camera line is off the clear line",
     "crates/geometry/src/periodic.rs", "            Field::SchwarzP => ([0.0, PI, PI], [1.0, 0.0, 0.0]),", "            Field::SchwarzP => ([0.0, PI, 2.0], [1.0, 0.0, 0.0]),",
     G + ["--test", "sg08_fields", "the_camera_paths_are_clear"]),
    ("gyroid-kernel-step", "SG-08", "the gyroid kernel steps past its bound",
     "crates/geometry/shaders/gyroid.wgsl", "        s = s + bound;", "        s = s + bound * 4.0;",
     R + ["--test", "sg08_probes", "gyroid_kernel"]),
    ("schwarz-d-kernel", "SG-08", "the kernel's Schwarz D field is wrong",
     "crates/geometry/shaders/gyroid.wgsl", "if (k == 2) { return cos(q.x - q.y) * sin(q.z) + sin(q.x + q.y) * cos(q.z); }",
     "if (k == 2) { return cos(q.x - q.y) * sin(q.z) + sin(q.x - q.y) * cos(q.z); }",
     R + ["--test", "sg08_probes", "gyroid_kernel"]),
    ("robinson-split", "SG-08", "the Robinson split point is not at 1/φ",
     "crates/geometry/src/quasi.rs", "            let p = lerp(a, b, 1.0 / PHI);", "            let p = lerp(a, b, 0.6);",
     G + ["--test", "sg08_tilings"]),
    ("robinson-kind", "SG-08", "the thick half's substitution yields the wrong kind",
     "crates/geometry/src/quasi.rs", "            out.push(Robinson { kind: 0, a: r, b: q, c: a });", "            out.push(Robinson { kind: 1, a: r, b: q, c: a });",
     G + ["--test", "sg08_tilings"]),
    ("ab-window", "SG-08", "the Ammann–Beenker window is shrunk",
     "crates/geometry/src/quasi.rs", ".sum::<f64>() * 0.5;\n        (n[0] * p[0] + n[1] * p[1]).abs() <= h", ".sum::<f64>() * 0.45;\n        (n[0] * p[0] + n[1] * p[1]).abs() <= h",
     G + ["--test", "sg08_tilings"]),
    ("ab-perpendicular", "SG-08", "the perpendicular basis is wrong",
     "crates/geometry/src/quasi.rs", "    let t = 3.0 * i as f64 * FRAC_PI_4;", "    let t = 5.0 * i as f64 * FRAC_PI_4 + 0.1;",
     G + ["--test", "sg08_tilings"]),
    ("penrose-culling", "SG-08", "culling drops triangles that reach the region",
     "crates/geometry/src/quasi.rs", "            dist(m, centre) <= radius + r", "            dist(m, centre) <= radius",
     G + ["--test", "sg08_tilings", "agree_where_they_overlap"]),
    ("tile-diagonal-glow", "SG-08", "the kernel glows along the rhombs' internal diagonals (the reviewed bug)",
     "crates/geometry/shaders/quasicrystal.wgsl",
     "    let d_raw = min(seg_dist(g, in.ab.xy, in.ab.zw), seg_dist(g, in.ab.xy, in.cc));",
     "    let d_raw = min(min(seg_dist(g, in.ab.xy, in.ab.zw), seg_dist(g, in.ab.xy, in.cc)), seg_dist(g, in.ab.zw, in.cc));",
     R + ["--test", "sg08_probes", "edge_glow_lights_only_tile_edges"]),
    ("tile-edge-distance", "SG-08", "the kernel measures the edge distance to the wrong edge",
     "crates/geometry/shaders/quasicrystal.wgsl", "    let d_raw = min(seg_dist(g, in.ab.xy, in.ab.zw), seg_dist(g, in.ab.xy, in.cc));",
     "    let d_raw = min(seg_dist(g, in.ab.zw, in.cc), seg_dist(g, in.ab.xy, in.cc));",
     R + ["--test", "sg08_probes", "the_rasterized_tiling_is_the_cpu_tiling"]),
    ("deflection-law", "SG-08", "the lens deflects by half the declared law",
     "crates/geometry/src/lensing.rs", "            a = add3(a, scale3(d, -2.0 * k / (s * s.sqrt())));", "            a = add3(a, scale3(d, -1.0 * k / (s * s.sqrt())));",
     G + ["--test", "sg08_lensing"]),
    ("throat-reflection", "SG-08", "the throat does not send rays outward on the other side",
     "crates/geometry/src/lensing.rs", "                v = norm3(sub3(v, scale3(n, 2.0 * dot3(v, n))));", "                let _ = n;",
     G + ["--test", "sg08_lensing", "throat"]),
    ("lens-cutoff", "SG-08", "nothing is absorbed inside the cutoff",
     "crates/geometry/src/lensing.rs", "            if self.horizon > 0.0 && r < self.horizon {", "            if self.horizon > 1e9 && r < self.horizon {",
     G + ["--test", "sg08_lensing", "absorbed"]),
    ("lens-kernel-core", "SG-08", "the lensing kernel drops the core softening",
     "crates/geometry/shaders/curvature_well.wgsl", "    let rc2 = F.extra[0].z * F.extra[0].z;", "    let rc2 = 0.0 * F.extra[0].z;",
     R + ["--test", "sg08_probes", "curvature_well_kernel"]),
    # ---- shader no-op and strobing (SG-09, SG-11)
    ("shader-no-op", "SG-09", "a kernel ignores its audio inputs (Slit Gate draws a constant)",
     "crates/geometry/shaders/slit_gate.wgsl", "    o.color = vec4(finite3(col), 1.0);", "    o.color = vec4(finite3(col * 0.0 + vec3(0.2)), 1.0);",
     R + ["--release", "--test", "sg09_reactivity"]),
    ("strobe", "SG-09", "a kernel alternates brightness every frame",
     "crates/geometry/shaders/slit_gate.wgsl", "    o.color = vec4(finite3(col), 1.0);", "    o.color = vec4(finite3(col * (1.0 + 0.15 * f32(i32(F.time.z) % 2))), 1.0);",
     R + ["--release", "--test", "sg09_reactivity"]),
    ("kernel-inlining", "SG-11", "the Paradox kernel inlines its distance function three more times",
     "crates/geometry/shaders/paradox.wgsl", "        let r = sdf(q);",
     "        let r = sdf(q + vec3(0.0 * (sdf(q + vec3(1.0)).d + sdf(q.yzx).d + sdf(q.zxy).d)));",
     R + ["--test", "sg11_shaders", "kernels_stay_small_after_inlining"]),
    ("render-size-clamp", "SG-11", "render targets are not clamped to the caps",
     "crates/render/src/renderer.rs", "        let ow = output.0.clamp(1, MAX_WIDTH.min(cap));", "        let ow = output.0.max(1);",
     R + ["--test", "sg11_robustness", "every_size"]),
    # ---- editor window (SG-13; these two need an X display with the Present extension)
    ("hidden-editor-timer", "SG-13", "the frame timer requests a redraw before the window is first shown",
     "crates/editor/src/window.rs", "        // alive across hide/show and host focus changes.\n        self.request_redraw();",
     "        // alive across hide/show and host focus changes.\n        self.ctx.request_redraw();",
     ["-p", "stargate-clap", "--test", "sg13_clap_gui"]),
    ("hidden-editor-resize", "SG-13", "a resize requests a redraw before the window is first shown",
     "crates/editor/src/window.rs", "        self.request_redraw();\n        Ok(())", "        self.ctx.request_redraw();\n        Ok(())",
     ["-p", "stargate-clap", "--test", "sg13_clap_gui"]),
]


def run_test(args):
    env = dict(os.environ)
    env.setdefault("LIBGL_ALWAYS_SOFTWARE", "1")
    cmd = ["cargo", "test", "--locked"] + args
    p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, env=env)
    out = p.stdout + p.stderr
    ran = "test result:" in out
    compiled = "error[E" not in out and "could not compile" not in out
    return p.returncode, ran, compiled, out


def main():
    argv = sys.argv[1:]
    only = argv[argv.index("--only") + 1] if "--only" in argv else None
    out_path = ROOT / argv[argv.index("--out") + 1] if "--out" in argv else None
    rows, ok = [], True
    for name, gate, what, rel, old, new, args in MUTATIONS:
        if only and name != only:
            continue
        path = ROOT / rel
        original = path.read_text()
        olds = old if isinstance(old, list) else [old]
        news = new if isinstance(new, list) else [new]
        counts = [original.count(o) for o in olds]
        if any(c != 1 for c in counts):
            rows.append((name, gate, what, " ".join(args), f"NOT APPLIED (pattern found {counts} times)"))
            ok = False
            print(f"{name}: pattern found {counts} times", flush=True)
            continue
        mutated = original
        for o, n in zip(olds, news):
            mutated = mutated.replace(o, n)
        t0 = time.time()
        try:
            path.write_text(mutated)
            code, ran, compiled, out = run_test(args)
        finally:
            path.write_text(original)
        took = time.time() - t0
        if not compiled:
            verdict = "COMPILE ERROR (not evidence)"
            ok = False
        elif code != 0 and ran:
            failed = [l.strip() for l in out.splitlines() if l.strip().startswith("test ") and l.strip().endswith("FAILED")]
            verdict = "KILLED: " + (", ".join(f.split()[1] for f in failed[:2]) or "test failed")
        elif code != 0:
            verdict = "ERROR (no test result)"
            ok = False
        else:
            verdict = "SURVIVED"
            ok = False
        rows.append((name, gate, what, " ".join(args), verdict))
        print(f"{name:28} {verdict}  ({took:.0f} s)", flush=True)
    if out_path:
        lines = [
            "# Mutation check",
            "",
            "Generated by `python3 scripts/mutation_check.py --out docs/verification/mutation.md` (GPU tests on Mesa llvmpipe).",
            "Each row breaks one behaviour in production code, runs the test that guards it and expects it to fail;",
            "the file is restored afterwards. KILLED means the targeted test failed on the mutated code.",
            "",
            "| Mutation | Gate | What is broken | Test run | Result |",
            "|---|---|---|---|---|",
        ]
        for name, gate, what, args, verdict in rows:
            lines.append(f"| `{name}` | {gate} | {what} | `cargo test --locked {args}` | {verdict} |")
        out_path.write_text("\n".join(lines) + "\n")
        print(f"wrote {out_path}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
