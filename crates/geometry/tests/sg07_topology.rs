//! SG-07 (CPU): the One-Sided Universe identifications and the Impossible
//! Cathedral portal graph, checked on the parametrizations and transforms
//! the engines use.

use sg_core::scenes::SceneId;
use sg_geometry::math::{add3, dot3, len3, sub3, V3};
use sg_geometry::portals::{
    self as pg, camera_path, loop_holonomy, portals, rise, stair_ramp, transport, transport_through, Portal, Rigid, MAX_TRAVERSALS, T0,
};
use sg_geometry::topology::{mesh, Marker, Surface};

const SURFACES: [Surface; 3] = [Surface::Mobius, Surface::Klein8, Surface::KleinBottle];

fn dist(a: V3, b: V3) -> f64 {
    len3(sub3(a, b))
}

fn v_samples(s: Surface) -> Vec<f64> {
    let (v0, v1, _) = s.v_range();
    (0..=40).map(|k| v0 + (v1 - v0) * k as f64 / 40.0).collect()
}

#[test]
fn each_seam_identifies_points_and_reverses_the_normal() {
    for s in SURFACES {
        let p = s.u_period();
        let mut worst_pos: f64 = 0.0;
        let mut worst_flip: f64 = 0.0;
        for v in v_samples(s) {
            let w = s.seam_v(v);
            // (u + period, v) and (0, seam_v(v)) are the same point …
            worst_pos = worst_pos.max(dist(s.point(p, v, 0.6), s.point(0.0, w, 0.6)));
            // … and the parameter normal arrives reversed: one-sided.
            let (na, nb) = (s.normal(p - 1e-4, v, 0.6), s.normal(1e-4, w, 0.6));
            worst_flip = worst_flip.max((dot3(na, nb) + 1.0).abs());
        }
        println!("{s:?}: seam position error {worst_pos:.2e}, normal reversal error {worst_flip:.2e}");
        assert!(worst_pos < 1e-9, "{s:?}: the seam does not close ({worst_pos})");
        assert!(worst_flip < 1e-2, "{s:?}: the normal is not reversed across the seam ({worst_flip})");
        // A loop in u that keeps orientation would come back with the same
        // normal: that is exactly what must not happen.
        let v = v_samples(s)[13];
        assert!(dot3(s.normal(0.0, v, 0.6), s.normal(p, v, 0.6)) < 0.99 || s.seam_v(v) != v);
    }
}

#[test]
fn the_mesh_seam_column_coincides_with_the_first_and_is_flipped() {
    for s in SURFACES {
        let (nu, nv) = (64, 32);
        let m = mesh(s, nu, nv, 0.6);
        let at = |i: usize, j: usize| -> ([f64; 3], [f64; 3], [f64; 2]) {
            let b = (i * (nv + 1) + j) * 8;
            let f = |k: usize| m.vertices[b + k] as f64;
            ([f(0), f(1), f(2)], [f(3), f(4), f(5)], [f(6), f(7)])
        };
        let (v0, v1, _) = s.v_range();
        for j in 0..=nv {
            let v = v0 + (v1 - v0) * j as f64 / nv as f64;
            let w = s.seam_v(v);
            let jj = ((w - v0) / (v1 - v0) * nv as f64).round() as usize % (nv + 1);
            let (pa, na, uva) = at(nu, j);
            let (pb, nb, uvb) = at(0, jj);
            assert!(dist(pa, pb) < 1e-5, "{s:?} j {j}: seam vertex mismatch");
            assert!(dot3(na, nb) < -0.98 || len3(na) < 0.5, "{s:?} j {j}: stored normals not reversed ({})", dot3(na, nb));
            assert_eq!((uva[0], uvb[0]), (1.0, 0.0));
        }
    }
}

#[test]
fn ripple_is_odd_across_the_seam_so_the_displaced_surface_closes() {
    for s in SURFACES {
        let p = s.u_period();
        for phase in [0.0, 0.7, 2.9] {
            for v in v_samples(s) {
                let (a, b) = (s.ripple(p, v, phase), s.ripple(0.0, s.seam_v(v), phase));
                // Displacement r·n: n flips, so r must flip for the points to agree.
                assert!((a + b).abs() < 1e-9, "{s:?} v {v} phase {phase}: ripple {a} vs {b}");
            }
        }
    }
}

#[test]
fn a_marker_changes_face_each_lap_and_its_position_is_continuous() {
    for s in SURFACES {
        let (v0, v1, _) = s.v_range();
        let mut m = Marker { u: 0.1, v: v0 + 0.3 * (v1 - v0), side: 1.0, hue: 0.0 };
        let du = s.u_period() / 400.0;
        let mut last = m.position(s, 0.6, 0.06);
        let mut flips = 0;
        for _ in 0..800 {
            let side = m.side;
            m.advance(s, du);
            let pos = m.position(s, 0.6, 0.06);
            // No jump at the seam: the lifted point moves continuously.
            assert!(dist(pos, last) < 0.08, "{s:?}: marker jumped {}", dist(pos, last));
            last = pos;
            if m.side != side {
                flips += 1;
            }
        }
        // Two laps: on the other face after one, back after two.
        assert_eq!(flips, 2, "{s:?}");
        assert_eq!(m.side, 1.0);
    }
}

#[test]
fn portal_transforms_are_rigid_and_each_door_is_undone_by_its_reverse() {
    for variant in 0..2 {
        for h in [rise(0.0), rise(0.2), rise(1.0)] {
            let ps = portals(variant, h);
            assert_eq!(ps.len(), 2);
            for p in &ps {
                assert!(p.to.is_rigid(1e-12), "variant {variant}: non-rigid portal");
                assert!((len3(p.normal) - 1.0).abs() < 1e-12 && dot3(p.normal, p.u).abs() < 1e-12);
            }
            assert!(ps[0].to.compose(&ps[1].to).is_identity(1e-12) && ps[1].to.compose(&ps[0].to).is_identity(1e-12));
            // The reverse doorway is the image of the source, facing back.
            assert!(dist(ps[1].center, ps[0].to.point(ps[0].center)) < 1e-12);
            assert!(dist(ps[1].normal, ps[0].to.dir(ps[0].normal).map(|x| -x)) < 1e-12);
        }
    }
}

#[test]
fn the_closed_loop_composes_to_the_designed_contradiction() {
    // Variant 0: once around is a pure descent by the rise H (≠ identity):
    // climbing four flights brings you back to where you started.
    for def in [0.0, 0.2, 1.0] {
        let h = rise(def);
        let g = loop_holonomy(0, h);
        assert!(!g.is_identity(1e-6));
        assert!(g.compose(&Rigid::translation([0.0, h, 0.0])).is_identity(1e-12), "rise {h}");
        // The walk: the ramp gains exactly H over the loop, then the portal
        // removes it.
        let before = stair_ramp(T0 - 1e-9, h);
        let after = stair_ramp(T0 + 1e-9, h);
        assert!((before - h).abs() < 1e-6 && after.abs() < 1e-6, "{before} {after}");
        let mut t = T0 + 1e-6;
        let mut last = stair_ramp(t, h);
        while t + 1e-3 < 4.0 + T0 {
            t += 1e-3;
            let y = stair_ramp(t, h);
            assert!(y >= last - 1e-12, "the loop descends somewhere (t {t})");
            last = y;
        }
    }
    // Variant 1: two right turns and a half turn close the loop: the
    // holonomy is a rotation by π (its square is the identity, it is not).
    let g = loop_holonomy(1, 0.0);
    assert!(!g.is_identity(1e-6) && g.compose(&g).is_identity(1e-12));
    let fwd = g.dir([1.0, 0.0, 0.0]);
    assert!(dist(fwd, [-1.0, 0.0, 0.0]) < 1e-12);
}

#[test]
fn the_camera_path_is_continuous_up_to_the_holonomy() {
    for variant in 0..2 {
        let h = rise(0.2);
        let g = loop_holonomy(variant, h);
        let n = pg::sides(variant);
        let seam = if variant == 0 { T0 } else { 0.0 };
        let mut t = seam + 1e-4;
        let (mut lp, mut ld) = camera_path(variant, h, t);
        let mut jumps = 0;
        while t + 2e-4 < seam + n {
            t += 2e-4;
            let (p, d) = camera_path(variant, h, t);
            if dist(p, lp) > 0.05 {
                jumps += 1;
            }
            assert!(dist(d, ld) < 0.02, "variant {variant}: heading jumps at {t}");
            (lp, ld) = (p, d);
        }
        assert_eq!(jumps, 0, "variant {variant}: the path jumps inside the loop");
        // Across the seam the path jumps in the chart by exactly the
        // holonomy: the image of the pose before is the pose after.
        let (pb, db) = camera_path(variant, h, seam - 1e-7);
        let (pa, da) = camera_path(variant, h, seam + 1e-7);
        assert!(dist(g.point(pb), pa) < 1e-4 && dist(g.dir(db), da) < 1e-4, "variant {variant}: {pb:?} → {pa:?}");
        assert!(dist(pb, pa) > 1.0, "variant {variant}: no contradiction to see");
    }
}

#[test]
fn rays_are_transported_by_the_door_and_crossings_are_capped() {
    let h = rise(0.2);
    // From the top landing straight through the door: the ray continues
    // one rise lower, same direction.
    let ps = portals(0, h);
    let start = [ps[0].center[0] - 2.0, ps[0].center[1], ps[0].center[2]];
    let (p, d, n) = transport(0, h, start, [1.0, 0.0, 0.0], 5.0, 0.05);
    assert_eq!(n, 1);
    assert!(dist(p, [start[0] + 5.0, start[1] - h, start[2]]) < 1e-5 && dist(d, [1.0, 0.0, 0.0]) < 1e-12);
    // Missing the door (above it): no crossing.
    let (_, _, n) = transport(0, h, add3(start, [0.0, 4.0, 0.0]), [1.0, 0.0, 0.0], 5.0, 0.05);
    assert_eq!(n, 0);
    // Variant 1: through the door the ray comes back the other way along
    // the opposite corridor.
    let ps = portals(1, h);
    let start = [ps[0].center[0] + 1.0, ps[0].center[1], ps[0].center[2]];
    let (p, d, n) = transport(1, h, start, [-1.0, 0.0, 0.0], 3.0, 0.05);
    assert_eq!(n, 1);
    assert!(dist(d, [1.0, 0.0, 0.0]) < 1e-12 && (p[2] + ps[0].center[2]).abs() < 1e-5, "{p:?}");
    // A door that feeds the ray back into itself: crossings stop at the cap
    // and the ray then simply continues.
    let looping = Portal {
        center: [0.0, 0.0, 0.0],
        normal: [1.0, 0.0, 0.0],
        half_u: 1.0,
        half_v: 1.0,
        u: [0.0, 0.0, 1.0],
        to: Rigid::translation([-10.0, 0.0, 0.0]),
    };
    let (p, _, n) = transport_through(&[looping], [-5.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0, 0.25);
    assert_eq!(n, MAX_TRAVERSALS);
    let expected = -10.0 + (100.0 - 5.0 - 10.0 * (MAX_TRAVERSALS as f64 - 1.0));
    assert!((p[0] - expected).abs() < 1e-4, "{} vs {expected}", p[0]);
    // The kernel's own cap is the same number, within the TDD's 6, and it
    // guards the crossing.
    let src = sg_geometry::kernel(SceneId::ImpossibleCathedral).unwrap();
    let cap: u32 =
        src.lines().find_map(|l| l.trim().strip_prefix("const MAX_PORTALS: i32 = ")).unwrap().trim_end_matches(';').parse().unwrap();
    assert_eq!(cap, MAX_TRAVERSALS);
    assert!(cap <= 6 && src.contains("if (crossings < MAX_PORTALS) {"));
}
