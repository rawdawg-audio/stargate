//! CO-05 (geometry): the 0.2 cross halls of Impossible Cathedral — a
//! rigid quarter-roll portal undone by its reverse, a non-identity holonomy
//! of order four, a camera pose carried exactly through the doorway, and an
//! eye that keeps its clearance on every face for every column spacing.

use sg_geometry::math::{add3, dot3, len3, scale3, sub3};
use sg_geometry::portals::{
    camera_frame, hall_distance, hall_face, loop_holonomy, portals, quarter_roll, transport, Rigid, HALL_A, HALL_DOOR, HALL_EYE, HALL_L,
    MAX_TRAVERSALS,
};

fn close(a: [f64; 3], b: [f64; 3], eps: f64) -> bool {
    len3(sub3(a, b)) < eps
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
    println!("smallest eye clearance in the cross halls: {worst:.3}");
    const { assert!(HALL_A - HALL_EYE < HALL_DOOR) };
}
