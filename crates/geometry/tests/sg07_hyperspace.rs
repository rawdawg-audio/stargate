//! SG-07 (4D part): the five regular 4-polytopes, the six-plane rotations
//! and the 4D→3D projection with pole clipping.

use sg_geometry::engines::hyperspace::{rotation, PLANES};
use sg_geometry::math::{len4, mul_mv, orthogonality_error, sub4};
use sg_geometry::polytopes::*;

#[test]
fn vertex_and_edge_counts_degrees_and_edge_lengths() {
    let expected =
        [("Tesseract", 16, 32, 4), ("16-cell", 8, 24, 6), ("24-cell", 24, 96, 8), ("120-cell", 600, 1200, 4), ("600-cell", 120, 720, 12)];
    for (i, (name, v, e, deg)) in expected.iter().enumerate() {
        let p = variant(i);
        assert_eq!(p.name, *name);
        assert_eq!(p.vertices.len(), *v, "{name} vertices");
        assert_eq!(p.edges.len(), *e, "{name} edges");
        let mut d = vec![0; p.vertices.len()];
        for (a, b) in &p.edges {
            d[*a] += 1;
            d[*b] += 1;
        }
        assert!(d.iter().all(|x| x == deg), "{name}: every vertex has degree {deg}");
        // All vertices on one 3-sphere; all edges the same length.
        let r0 = len4(p.vertices[0]);
        assert!(p.vertices.iter().all(|x| (len4(*x) - r0).abs() < 1e-9), "{name} is not inscribed");
        let l0 = len4(sub4(p.vertices[p.edges[0].0], p.vertices[p.edges[0].1]));
        assert!(p.edges.iter().all(|(a, b)| (len4(sub4(p.vertices[*a], p.vertices[*b])) - l0).abs() < 1e-9), "{name} edges differ");
        // No duplicate vertices.
        for a in 0..p.vertices.len() {
            for b in a + 1..p.vertices.len() {
                assert!(len4(sub4(p.vertices[a], p.vertices[b])) > 1e-6);
            }
        }
    }
    // Known edge lengths at unit circumradius.
    let unit = |i: usize| {
        let p = variant(i);
        let v = normalized(&p);
        len4(sub4(v[p.edges[0].0], v[p.edges[0].1]))
    };
    assert!((unit(0) - 1.0).abs() < 1e-9, "tesseract: edge = circumradius");
    assert!((unit(1) - 2f64.sqrt()).abs() < 1e-9);
    assert!((unit(2) - 1.0).abs() < 1e-9);
    assert!((unit(4) - 1.0 / PHI).abs() < 1e-9, "600-cell edge 1/φ");
    assert!((unit(3) - 0.270_090_756_737_074_8).abs() < 1e-6, "120-cell edge (3 − √5)/(2√2)");
}

#[test]
fn six_plane_rotations_are_orthogonal_and_preserve_distances() {
    assert_eq!(PLANES.len(), 6);
    let p = cell24();
    for k in 0..50 {
        let angles = std::array::from_fn(|i| 0.37 * k as f64 + 1.3 * i as f64);
        let m = rotation(&angles);
        assert!(orthogonality_error(&m) < 1e-12);
        for (a, b) in p.edges.iter().take(20) {
            let (ra, rb) = (mul_mv(&m, p.vertices[*a]), mul_mv(&m, p.vertices[*b]));
            assert!((len4(ra) - len4(p.vertices[*a])).abs() < 1e-12);
            assert!((len4(sub4(ra, rb)) - len4(sub4(p.vertices[*a], p.vertices[*b]))).abs() < 1e-12);
        }
    }
}

#[test]
fn projection_is_finite_and_clips_at_the_pole() {
    let d = 2.0;
    for w in [-1.0, 0.0, 1.0, 1.4, 1.5, 1.9, 1.999, 2.0, 2.5, 10.0] {
        let (p, vis) = project([0.3, -0.2, 0.1, w], d, 0.0);
        assert!(p.iter().all(|x| x.is_finite()), "w {w}");
        assert!((0.0..=1.0).contains(&vis));
        if w >= d {
            assert_eq!(vis, 0.0, "at or beyond the pole the point is clipped");
        }
    }
    let (_, far) = project([0.0, 0.0, 0.0, -1.0], d, 0.0);
    assert_eq!(far, 1.0);
    // Orthographic blend keeps everything visible.
    let (p, vis) = project([0.3, -0.2, 0.1, 1.99], d, 1.0);
    assert_eq!(vis, 1.0);
    assert!((p[0] - 0.3).abs() < 1e-12);
    // Perspective magnifies points closer to the eye (larger w).
    let (near, _) = project([1.0, 0.0, 0.0, 0.5], d, 0.0);
    let (farp, _) = project([1.0, 0.0, 0.0, -0.5], d, 0.0);
    assert!(near[0] > farp[0]);
}
