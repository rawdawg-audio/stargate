//! CO-08 (geometry): the 0.2 cameras of the polished engines keep their
//! invariants — the Curvature Well eye stays outside the horizon and the
//! throat sphere and passes the throat only by the declared gluing.

use sg_geometry::engines::curvature_well::{approach_distance, lens, throat_path, DISTANCE};
use std::f64::consts::TAU;

#[test]
fn the_well_camera_stays_clear_and_crosses_the_throat_only_at_the_sphere() {
    for scale in [0.25, 1.0, 8.0] {
        // Variants 0 and 1: the approach never reaches the horizon.
        for v in 0..2 {
            let l = lens(v, scale, 0.5, 0.5);
            for i in 0..1000 {
                let d = approach_distance(i as f64 / 1000.0 * TAU);
                assert!(d >= 0.6 * DISTANCE - 1e-9 && d > 3.0 * l.horizon, "variant {v}: eye at {d}");
            }
        }
        // Variant 2: never inside the sphere; the copy flips exactly where
        // the radius returns to the sphere (continuous through the glue).
        let l = lens(2, scale, 0.5, 0.5);
        let mut prev = throat_path(0.0, l.throat);
        let n = 20_000;
        for i in 1..=n {
            let cur = throat_path(i as f64 / n as f64 * TAU, l.throat);
            assert!(cur.0 >= l.throat + 0.05 - 1e-12);
            if cur.1 != prev.1 {
                assert!(cur.0 < l.throat + 0.1 && prev.0 < l.throat + 0.1, "copy changed away from the sphere ({} → {})", prev.0, cur.0);
            } else {
                assert!((cur.0 - prev.0).abs() < 0.01, "the radius jumped");
            }
            prev = cur;
        }
    }
}
