//! CO-07 (geometry): the 0.2 crystal city keeps the tiling exact — the
//! hierarchy adds labels, never tiles; districts are the same tiles of the
//! inflated tiling wherever the patch is regenerated; both halves of a
//! rhomb share their orientation class; the towers stay under the camera.

use sg_geometry::engines::quasicrystal::{orientation_class, Quasicrystal, MAX_GLIDE_EDGES, MAX_TOWER_EDGES, MIN_GLIDE_EDGES};
use sg_geometry::quasi::{ammann_beenker, penrose, penrose_hierarchy, window_depth};
use std::collections::HashMap;

fn key(p: [f64; 2]) -> (i64, i64) {
    ((p[0] * 1e4).round() as i64, (p[1] * 1e4).round() as i64)
}

#[test]
fn the_hierarchy_labels_exactly_the_tiles_of_the_plain_substitution() {
    let (edge, centre, r) = (0.8, [12.0, -7.0], 25.0);
    let plain = penrose(edge, centre, r, 400_000).unwrap();
    let tagged = penrose_hierarchy(edge, centre, r, 400_000).unwrap();
    let mut a: Vec<_> = plain.iter().map(|t| (t.kind, key(t.a), key(t.b), key(t.c))).collect();
    let mut b: Vec<_> = tagged.iter().map(|t| (t.0.kind, key(t.0.a), key(t.0.b), key(t.0.c))).collect();
    a.sort();
    b.sort();
    assert_eq!(a, b, "the hierarchy must not change the tiling");
    // A φ⁴ district holds many tiles; a φ² district fewer; both are many.
    let mut d4: HashMap<u64, usize> = HashMap::new();
    let mut d2: HashMap<u64, usize> = HashMap::new();
    for (_, id2, id4) in &tagged {
        *d4.entry(*id4).or_default() += 1;
        *d2.entry(*id2).or_default() += 1;
    }
    let mean4 = tagged.len() as f64 / d4.len() as f64;
    let mean2 = tagged.len() as f64 / d2.len() as f64;
    println!("{} triangles, {} φ² districts (mean {mean2:.1}), {} φ⁴ districts (mean {mean4:.1})", tagged.len(), d2.len(), d4.len());
    assert!(mean4 > 2.0 * mean2 && mean2 > 1.5 && d4.len() > 20);
}

#[test]
fn both_halves_of_a_rhomb_get_the_same_districts() {
    let p = sg_geometry::engines::quasicrystal::penrose_patch(0.8, [2.0, 1.0], 15.0).unwrap();
    let mut by_diag: HashMap<((i64, i64), (i64, i64)), Vec<(f64, f64)>> = HashMap::new();
    for (i, (_, _, b, c)) in p.tris.iter().enumerate() {
        let (b, c) = (key(*b), key(*c));
        by_diag.entry(if b < c { (b, c) } else { (c, b) }).or_default().push(p.hier[i]);
    }
    let pairs = by_diag.values().filter(|v| v.len() == 2).inspect(|v| assert_eq!(v[0], v[1], "a rhomb split into two districts")).count();
    assert!(pairs > 300);
}

#[test]
fn districts_are_the_same_wherever_the_patch_is_generated() {
    let edge = 0.8;
    let a = penrose_hierarchy(edge, [0.0, 0.0], 20.0, 400_000).unwrap();
    let b = penrose_hierarchy(edge, [9.0, 4.0], 20.0, 400_000).unwrap();
    let ids: HashMap<_, _> = a.iter().map(|t| ((t.0.kind, key(t.0.a), key(t.0.b), key(t.0.c)), (t.1, t.2))).collect();
    let mut shared = 0;
    for t in &b {
        if let Some(x) = ids.get(&(t.0.kind, key(t.0.a), key(t.0.b), key(t.0.c))) {
            assert_eq!(*x, (t.1, t.2), "a tile changed district between regenerations");
            shared += 1;
        }
    }
    assert!(shared > 1000, "only {shared} shared tiles");
}

#[test]
fn both_halves_of_a_rhomb_share_their_orientation_class() {
    let tris = penrose(0.8, [3.0, 3.0], 15.0, 400_000).unwrap();
    // Halves of one rhomb share the diagonal BC.
    let mut by_diag: HashMap<((i64, i64), (i64, i64)), Vec<usize>> = HashMap::new();
    for t in &tris {
        let (b, c) = (key(t.b), key(t.c));
        let k = if b < c { (b, c) } else { (c, b) };
        by_diag.entry(k).or_default().push(orientation_class(t.a, t.b, t.c, 5));
    }
    let mut pairs = 0;
    let mut seen = [false; 5];
    for v in by_diag.values() {
        if v.len() == 2 {
            assert_eq!(v[0], v[1]);
            pairs += 1;
            seen[v[0]] = true;
        }
    }
    assert!(pairs > 300 && seen.iter().all(|x| *x), "{pairs} rhombs, classes seen {seen:?}");
    // Ammann–Beenker: window depth is a structural scalar in 0…1.
    let gamma = [0.031416, 0.018257];
    let (_, tiles) = ammann_beenker([0.0, 0.0], 12.0, gamma, 60_000).unwrap();
    let depths: Vec<f64> = tiles.iter().map(|t| window_depth(t, gamma)).collect();
    assert!(depths.iter().all(|d| (0.0..=1.0).contains(d)));
    let spread = depths.iter().cloned().fold(0.0, f64::max) - depths.iter().cloned().fold(1.0, f64::min);
    assert!(spread > 0.5, "window depth hardly varies ({spread})");
}

#[test]
fn the_towers_stay_under_the_gliding_camera() {
    // The kernel caps every tower (and its apex) at MAX_TOWER_EDGES edges;
    // the camera never glides lower than MIN_GLIDE_EDGES.
    const { assert!(MAX_TOWER_EDGES < MIN_GLIDE_EDGES && MIN_GLIDE_EDGES < MAX_GLIDE_EDGES) };
    let mut q = Quasicrystal::new(0, 2001);
    for i in 0..2000 {
        let a = q.altitude_edges();
        assert!((MIN_GLIDE_EDGES - 1e-9..=MAX_GLIDE_EDGES + 1e-9).contains(&a), "altitude {a} at step {i}");
        let mut p = sg_core::params::ParamValues::default();
        p.select_scene(sg_core::scenes::SceneId::Quasicrystal);
        let mut sim = sg_core::sim::Simulation::with_params(&p);
        let vs = sim.step(&sg_core::sim::StepInput {
            params: &p,
            routes: &[],
            prefs: &Default::default(),
            features: None,
            dt: 0.1,
            view: [0.0, 0.0],
        });
        use sg_geometry::engines::Engine;
        q.advance(&vs, &sg_geometry::engines::QualityLimits::for_tier(sg_core::state::Quality::Low));
    }
}
