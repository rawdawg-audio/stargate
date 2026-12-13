//! CO-05 (geometry): Paradox (engine 8). Gravity Paradox: a rigid
//! quarter-roll portal undone by its reverse, a non-identity holonomy of
//! order four, a camera pose carried exactly through the doorway, an eye
//! that keeps its clearance on every face (and on the way to the frame's
//! axis) for every spacing. Recursive Megastructure: a validated similarity
//! (scale ≠ 1, not a rigid transform), a camera continuous through its
//! re-expression, bounded coordinates, clearance at every level. All
//! circuits: clear of the floating clusters and the tribar, which lines up
//! from the pull-back peak.

use sg_geometry::engines::paradox::{eye_pose, pull_back, recursion_depth};
use sg_geometry::math::{add3, dot3, len3, norm3, scale3, sub3};
use sg_geometry::portals::{
    camera_frame, cluster_centres, hall_distance, hall_face, loop_holonomy, loop_similarity, portals, quarter_roll, rec_camera,
    rec_distance, rec_similarity, rise, transport, Rigid, CLUSTER_RADIUS, HALL_A, HALL_DOOR, HALL_EYE, HALL_L, MAX_TRAVERSALS, REC_CAM_R,
    REC_CAM_Y, REC_S, TRIBAR_A, TRIBAR_L,
};

fn close(a: [f64; 3], b: [f64; 3], eps: f64) -> bool {
    len3(sub3(a, b)) < eps
}

fn crate_t0() -> f64 {
    sg_geometry::portals::T0
}

#[test]
fn the_roll_portal_is_rigid_reversible_and_of_order_four() {
    let ps = portals(2, 0.0);
    assert_eq!(ps.len(), 2);
    for p in &ps {
        assert!(p.to.is_rigid(1e-12));
    }
    assert!(ps[0].to.compose(&ps[1].to).is_identity(1e-12), "each doorway is undone by its reverse");
    let h = loop_holonomy(2, 0.0);
    assert!(!h.is_identity(1e-6), "one lap is a contradiction");
    // Rolling four times about the axis is the identity rotation; the
    // translations add up to four lengths of the hall.
    let r = quarter_roll();
    let r4 = r.compose(&r).compose(&r).compose(&r);
    assert!(r4.is_identity(1e-12));
    let h4 = h.compose(&h).compose(&h).compose(&h);
    assert!(Rigid { t: [0.0; 3], ..h4 }.is_identity(1e-12));
    assert!((h4.t[0] + 4.0 * HALL_L).abs() < 1e-9);
    // The doorway is a square on the axis: the roll maps it onto itself.
    for (y, z) in [(HALL_DOOR, 0.0), (0.0, -HALL_DOOR), (HALL_DOOR, HALL_DOOR), (-3.0, 4.0)] {
        let q = r.point([0.0, y, z]);
        assert!(q[1].abs() <= HALL_DOOR + 1e-12 && q[2].abs() <= HALL_DOOR + 1e-12);
    }
}

#[test]
fn the_camera_pose_is_carried_through_the_doorway_exactly() {
    let to = portals(2, 0.0)[0].to;
    for lap in 0..4 {
        let k = lap as f64;
        let (pb, db, ub) = camera_frame(2, 0.0, k + 1.0 - 1e-9);
        let (pa, da, ua) = camera_frame(2, 0.0, k + 1.0 + 1e-9);
        // Before the door, mapped by the portal, equals after the door.
        assert!(close(to.point(pb), pa, 1e-6), "lap {lap}: {pb:?} → {:?} vs {pa:?}", to.point(pb));
        assert!(close(to.dir(db), da, 1e-9) && close(to.dir(ub), ua, 1e-9), "lap {lap}: frame not transported");
        // Gravity turned onto the next face.
        let (_, _, fb) = hall_face(add3(pb, scale3(ub, 0.5)));
        let (_, _, fa) = hall_face(add3(pa, scale3(ua, 0.5)));
        assert_eq!(fa, (fb + 1) % 4);
    }
    // A ray straight down the hall from the eye crosses the doorway and
    // comes out rolled, at most MAX_TRAVERSALS times.
    let (p, d, up) = camera_frame(2, 0.0, 0.5);
    let eye = add3(p, scale3(up, HALL_EYE));
    // From mid-hall, 3 L forward crosses at L/2, 3L/2 and 5L/2.
    let (_, d2, n) = transport(2, 0.0, eye, d, 3.0 * HALL_L, 0.25);
    assert_eq!(n, 3);
    assert!(close(d2, d, 1e-9), "the hall's direction is the roll's axis");
    let (_, _, capped) = transport(2, 0.0, eye, d, 40.0 * HALL_L, 0.25);
    assert_eq!(capped, MAX_TRAVERSALS);
}

#[test]
fn the_eye_keeps_its_clearance_on_every_face_for_every_spacing() {
    let mut worst = f64::INFINITY;
    for spacing in [1.4, 2.0, 2.7, 3.6] {
        for i in 0..4000 {
            let tau = i as f64 / 1000.0;
            let (p, _, up) = camera_frame(2, 0.0, tau);
            let eye = add3(p, scale3(up, HALL_EYE));
            let d = hall_distance(eye, spacing);
            worst = worst.min(d);
            assert!(d > 0.5, "spacing {spacing}, tau {tau}: clearance {d}");
            // And it is on the axis side of its face, inside the doorway.
            assert!(eye[1].abs().max(eye[2].abs()) <= HALL_DOOR - 0.5 && dot3(up, up) > 0.99);
        }
    }
    println!("smallest eye clearance in the gravity frame: {worst:.3}");
    const { assert!(HALL_A - HALL_EYE < HALL_DOOR) };
    // The pull-back to the frame's axis stays clear too (near the axis the
    // twin's lower bound is its conservative wedge term, 0.35; the faces'
    // structures are farther).
    for spacing in [1.4, 3.6] {
        for i in 0..4000 {
            let tau = i as f64 / 1000.0;
            let (eye, _, _) = eye_pose(2, 0.0, tau, 1.0);
            let d = hall_distance(eye, spacing);
            assert!(d > 0.3, "pull-back at tau {tau}: clearance {d}");
        }
    }
}

#[test]
fn the_recursion_is_a_similarity_with_scale_and_twist() {
    let s = rec_similarity(1.0);
    assert!(s.is_similarity(1e-12));
    assert!((s.s - REC_S).abs() < 1e-12 && s.s < 1.0, "the recursion changes scale");
    assert!(!s.is_identity(1e-6));
    assert!(s.compose(&s.inverse()).is_identity(1e-12) && s.inverse().compose(&s).is_identity(1e-12));
    // Not rigid: distances are multiplied by the scale.
    let (a, b) = ([1.0, 2.0, 3.0], [-4.0, 0.5, 2.0]);
    let d0 = len3(sub3(a, b));
    let d1 = len3(sub3(s.point(a), s.point(b)));
    assert!((d1 - REC_S * d0).abs() < 1e-12);
    // A continuous power: S^a ∘ S^b = S^(a + b).
    for (x, y) in [(0.3, 0.45), (-0.7, 1.2), (0.5, 0.5)] {
        let lhs = rec_similarity(x).compose(&rec_similarity(y));
        let rhs = rec_similarity(x + y);
        assert!(lhs.compose(&rhs.inverse()).is_identity(1e-9), "{x} + {y}");
    }
    // The loop's holonomy is S itself: scale and orientation change.
    let h = loop_similarity(3, 0.0);
    assert!((h.s - REC_S).abs() < 1e-12);
    assert!((loop_similarity(0, rise(0.5)).s - 1.0).abs() < 1e-12, "the doorways stay rigid");
}

#[test]
fn the_recursive_camera_is_continuous_through_its_re_expression() {
    let s = rec_similarity(1.0);
    let (p1, d1, u1) = rec_camera(1.0 - 1e-9);
    let (p0, d0, u0) = rec_camera(0.0);
    // Just before re-expression, the pose is S of the base pose.
    assert!(len3(sub3(p1, s.point(p0))) < 1e-6);
    assert!(len3(sub3(d1, s.dir(d0))) < 1e-6 && len3(sub3(u1, s.dir(u0))) < 1e-6);
    // Re-expressed by S⁻¹ it is the base pose again.
    let inv = s.inverse();
    assert!(len3(sub3(inv.point(p1), p0)) < 1e-6);
    // Coordinates stay bounded however long the camera travels.
    for i in 0..1000 {
        let (p, d, u) = rec_camera(i as f64 / 1000.0);
        let r0 = (REC_CAM_R * REC_CAM_R + REC_CAM_Y * REC_CAM_Y).sqrt();
        assert!(len3(p) <= r0 + 1e-9 && len3(p) >= r0 * REC_S - 1e-9);
        assert!((len3(d) - 1.0).abs() < 1e-9 && (len3(u) - 1.0).abs() < 1e-9);
    }
}

#[test]
fn the_recursive_camera_keeps_its_clearance_at_every_level_and_depth() {
    let mut worst = f64::INFINITY;
    for detail in [0.0, 0.5, 1.0] {
        let depth = recursion_depth(detail);
        for i in 0..2000 {
            let lambda = i as f64 / 2000.0;
            let (p, _, _) = rec_camera(lambda);
            // Relative to the camera's own scale (the picture is the same at
            // every level).
            worst = worst.min(rec_distance(p, lambda, depth) / REC_S.powf(lambda));
        }
    }
    // Report the true minimum (an assertion inside the loop once hid a
    // negative one behind the first failure).
    println!("smallest recursive clearance: {worst:.3} (camera scale)");
    assert!(worst > 1.0, "the spiral comes within {worst} (camera scale) of the structure");
}

#[test]
fn every_circuit_stays_clear_of_the_clusters_and_the_tribar_lines_up_once() {
    for v in 0..3usize {
        let h = rise(1.0);
        let centres = cluster_centres(v);
        for i in 0..8000 {
            let tau = i as f64 / 2000.0;
            for room in [0.75, 1.0, 1.6] {
                let (eye, _, _) = eye_pose(v, h, tau, room);
                for c in centres {
                    let d = len3(sub3(eye, c));
                    assert!(d > CLUSTER_RADIUS + 2.0, "variant {v}, tau {tau}: {d} from a cluster");
                }
                if v == 1 {
                    let d = len3(sub3(eye, TRIBAR_A));
                    assert!(d > 2.0 * TRIBAR_L, "the tribar is too near the path");
                }
            }
        }
    }
    // At the pull-back peak of Spatial Contradiction the eye lies on the
    // tribar's alignment line: its far end D = A + L(1,1,1) hides behind A.
    // Measured as the angle A–D over the angle of one beam (A–B).
    let far = [TRIBAR_A[0] + TRIBAR_L, TRIBAR_A[1] + TRIBAR_L, TRIBAR_A[2] + TRIBAR_L];
    let b = [TRIBAR_A[0] + TRIBAR_L, TRIBAR_A[1], TRIBAR_A[2]];
    let gap = |tau: f64| {
        let (eye, _, _) = eye_pose(1, 0.0, tau, 1.0);
        let dir = |x: [f64; 3]| norm3(sub3(x, eye));
        dot3(dir(TRIBAR_A), dir(far)).clamp(-1.0, 1.0).acos() / dot3(dir(TRIBAR_A), dir(b)).clamp(-1.0, 1.0).acos()
    };
    assert!((pull_back(1, 1.5) - 1.0).abs() < 1e-12);
    println!("tribar gap / beam: peak {:.4}, walk {:.3}, {:.3}", gap(1.5), gap(0.3), gap(2.6));
    assert!(gap(1.5) < 0.01, "A and D do not line up from the peak");
    // Elsewhere along the walk the path is visibly open.
    assert!(gap(0.3) > 0.15 && gap(2.6) > 0.15);
    // The pull-back never happens at a doorway (weight 0 at every crossing).
    for v in 0..3usize {
        let crossings: &[f64] = if v == 2 {
            &[0.0, 1.0, 2.0, 3.0]
        } else if v == 1 {
            &[0.0, 3.0, crate_t0()]
        } else {
            &[0.0, 4.0, crate_t0()]
        };
        for c in crossings {
            assert_eq!(pull_back(v, *c), 0.0);
            assert_eq!(pull_back(v, c + 1e-3), 0.0);
        }
    }
}
