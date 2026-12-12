//! SG-08 (CPU): the quasicrystal tilings — Penrose P3 by substitution and
//! Ammann–Beenker by cut and project: tile shapes, exact coverage,
//! edge-to-edge adjacency, substitution counts and frequencies, rotational
//! symmetry, no translational repeat, Bragg peaks, and patches that agree
//! where they overlap.

use sg_geometry::engines::quasicrystal::{ab_patch, penrose_patch, GAMMA0};
use sg_geometry::quasi::{accepted, ammann_beenker, deflate, e_perp, in_window, par, perp, sun, Robinson, P2, PHI, Z4};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

fn d(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn angle_at(p: P2, q: P2, r: P2) -> f64 {
    let (u, v) = ([q[0] - p[0], q[1] - p[1]], [r[0] - p[0], r[1] - p[1]]);
    ((u[0] * v[0] + u[1] * v[1]) / (d(p, q) * d(p, r))).clamp(-1.0, 1.0).acos().to_degrees()
}

fn key(p: P2, q: f64) -> (i64, i64) {
    ((p[0] / q).round() as i64, (p[1] / q).round() as i64)
}

fn edge_key(a: P2, b: P2, q: f64) -> ((i64, i64), (i64, i64)) {
    let (ka, kb) = (key(a, q), key(b, q));
    if ka < kb {
        (ka, kb)
    } else {
        (kb, ka)
    }
}

/// Full (unculled) wheel of radius 1 after `n` substitutions.
fn wheel(n: u32) -> Vec<Robinson> {
    deflate(sun(1.0), n, [0.0, 0.0], 10.0, usize::MAX).unwrap()
}

#[test]
fn penrose_triangles_have_the_robinson_shapes_and_counts() {
    let mut counts = (10u64, 0u64);
    for n in 1..=9u32 {
        let t = wheel(n);
        counts = (counts.0 + counts.1, counts.0 + 2 * counts.1);
        let k0 = t.iter().filter(|x| x.kind == 0).count() as u64;
        let k1 = t.len() as u64 - k0;
        // Substitution matrix: thin half → thin + thick, thick half → thin + 2 thick.
        assert_eq!((k0, k1), counts, "level {n}");
    }
    let n = 7;
    let t = wheel(n);
    let edge = PHI.powi(-(n as i32));
    for x in &t {
        assert!((d(x.a, x.b) - edge).abs() < 1e-9 && (d(x.a, x.c) - edge).abs() < 1e-9, "legs are rhomb edges");
        let (base, apex) = if x.kind == 0 { (edge / PHI, 36.0) } else { (edge * PHI, 108.0) };
        assert!((d(x.b, x.c) - base).abs() < 1e-9 && (angle_at(x.a, x.b, x.c) - apex).abs() < 1e-6);
    }
    // Thick/thin ratio tends to φ.
    let k0 = t.iter().filter(|x| x.kind == 0).count() as f64;
    let ratio = (t.len() as f64 - k0) / k0;
    println!("level {n}: {} triangles, thick/thin {ratio:.5} (φ = {PHI:.5})", t.len());
    assert!((ratio - PHI).abs() < 2e-3);
}

#[test]
fn penrose_covers_the_wheel_exactly_once_edge_to_edge() {
    let n = 6;
    let t = wheel(n);
    let area: f64 = t.iter().map(|x| x.area()).sum();
    assert!((area - 5.0 * (36f64).to_radians().sin()).abs() < 1e-9, "area {area}");
    // Points of the inner disk lie in exactly one triangle.
    let mut s = 1u64;
    for _ in 0..4000 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let r = 0.85 * ((s >> 11) as f64 / (1u64 << 53) as f64).sqrt();
        let a = ((s >> 7) % 1_000_000) as f64 / 1e6 * 2.0 * PI;
        let p = [r * a.cos(), r * a.sin()];
        let hits = t.iter().filter(|x| x.contains(p)).count();
        assert!(hits == 1 || t.iter().any(|x| x.contains(p) && near_edge(x, p)), "point covered {hits} times");
    }
    // Rhombs: every half meets exactly one mirror half of its kind across BC.
    let q = 1e-9;
    let mut bases: HashMap<_, Vec<&Robinson>> = HashMap::new();
    for x in &t {
        bases.entry(edge_key(x.b, x.c, q)).or_default().push(x);
    }
    let mut paired = 0;
    for v in bases.values() {
        assert!(v.len() <= 2);
        if v.len() == 2 {
            assert_eq!(v[0].kind, v[1].kind, "a rhomb made of two different halves");
            paired += 2;
        }
    }
    // Unpaired halves only on the wheel's rim.
    for x in &t {
        if bases[&edge_key(x.b, x.c, q)].len() == 1 {
            let m = [(x.b[0] + x.c[0]) / 2.0, (x.b[1] + x.c[1]) / 2.0];
            assert!(d(m, [0.0, 0.0]) > 0.75, "unpaired half inside the patch");
        }
    }
    // Rhomb edges (the legs) are shared by exactly two tiles inside.
    let mut legs: HashMap<_, usize> = HashMap::new();
    for x in &t {
        *legs.entry(edge_key(x.a, x.b, q)).or_default() += 1;
        *legs.entry(edge_key(x.a, x.c, q)).or_default() += 1;
    }
    for x in &t {
        for (p0, p1) in [(x.a, x.b), (x.a, x.c)] {
            let m = [(p0[0] + p1[0]) / 2.0, (p0[1] + p1[1]) / 2.0];
            if d(m, [0.0, 0.0]) < 0.75 {
                assert_eq!(legs[&edge_key(p0, p1, q)], 2, "an inner tile edge not shared by exactly two tiles");
            }
        }
    }
    println!("{} halves, {paired} paired into rhombs", t.len());
}

fn near_edge(x: &Robinson, p: P2) -> bool {
    let seg = |a: P2, b: P2| {
        let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
        let t = ((ab[0] * ap[0] + ab[1] * ap[1]) / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0);
        d(p, [a[0] + t * ab[0], a[1] + t * ab[1]])
    };
    seg(x.a, x.b).min(seg(x.b, x.c)).min(seg(x.c, x.a)) < 1e-9
}

/// The cyclic sequence of rhomb corners (tile kind, angle in units of 36°)
/// around each inner vertex, canonical up to rotation and reflection.
fn penrose_vertex_types(t: &[Robinson], inner: f64) -> HashSet<Vec<(u8, u32)>> {
    let q = 1e-9;
    // (vertex, rhomb) → (kind, total angle, bisector directions)
    let mut corners: HashMap<((i64, i64), ((i64, i64), (i64, i64)), u8), (u8, f64, Vec<f64>)> = HashMap::new();
    let mut pos: HashMap<(i64, i64), P2> = HashMap::new();
    for x in t {
        let rhomb = edge_key(x.b, x.c, q);
        for (slot, (p, a, b)) in [(x.a, x.b, x.c), (x.b, x.c, x.a), (x.c, x.a, x.b)].into_iter().enumerate() {
            let k = key(p, q);
            pos.insert(k, p);
            let ua = (a[1] - p[1]).atan2(a[0] - p[0]);
            let ub = (b[1] - p[1]).atan2(b[0] - p[0]);
            let bis = (ua.sin() + ub.sin()).atan2(ua.cos() + ub.cos());
            // Apex corners are whole rhomb corners (one per half, distinct
            // rhomb vertices); B/C corners of the two halves merge.
            let id = (k, rhomb, if slot == 0 { 1 + (x.a[0] > 0.0) as u8 } else { 0 });
            let e = corners.entry(id).or_insert((x.kind, 0.0, Vec::new()));
            e.1 += angle_at(p, a, b);
            e.2.push(bis);
        }
    }
    let mut around: HashMap<(i64, i64), Vec<(f64, (u8, u32))>> = HashMap::new();
    for ((k, _, _), (kind, ang, dirs)) in corners {
        let dir = dirs.iter().map(|a| a.sin()).sum::<f64>().atan2(dirs.iter().map(|a| a.cos()).sum::<f64>());
        around.entry(k).or_default().push((dir, (kind, (ang / 36.0).round() as u32)));
    }
    let mut types = HashSet::new();
    for (k, mut cs) in around {
        if d(pos[&k], [0.0, 0.0]) > inner {
            continue;
        }
        let total: u32 = cs.iter().map(|c| c.1 .1).sum();
        assert_eq!(total, 10, "angles around an inner vertex do not sum to 360°");
        cs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let seq: Vec<(u8, u32)> = cs.into_iter().map(|c| c.1).collect();
        let n = seq.len();
        let mut best: Option<Vec<(u8, u32)>> = None;
        for rev in [false, true] {
            let base: Vec<_> = if rev { seq.iter().rev().copied().collect() } else { seq.clone() };
            for r in 0..n {
                let cand: Vec<_> = (0..n).map(|i| base[(i + r) % n]).collect();
                if best.as_ref().is_none_or(|b| cand < *b) {
                    best = Some(cand);
                }
            }
        }
        types.insert(best.unwrap());
    }
    types
}

#[test]
fn penrose_has_the_seven_vertex_configurations_five_fold_symmetry_and_no_period() {
    let t = wheel(8);
    let types = penrose_vertex_types(&t, 0.7);
    println!("distinct vertex configurations: {}", types.len());
    for ty in &types {
        println!("  {ty:?}");
    }
    // de Bruijn (1981) lists eight vertex types of the rhomb tiling with
    // their matching-rule arrows; two of them (the five-thick-rhomb stars)
    // differ only in the arrows, so without decorations there are seven.
    // The count is stable from this patch (15 970 halves) to 286 570.
    assert_eq!(types.len(), 7);
    // Five-fold rotational symmetry of the wheel patch.
    let q = 1e-7;
    let set: HashSet<(u8, (i64, i64))> = t.iter().map(|x| (x.kind, key(centroid(x), q))).collect();
    let (s, c) = (2.0 * PI / 5.0).sin_cos();
    for x in &t {
        let m = centroid(x);
        let r = [c * m[0] - s * m[1], s * m[0] + c * m[1]];
        assert!(set.contains(&(x.kind, key(r, q))), "not five-fold symmetric");
    }
    no_translational_period(&t.iter().map(|x| (x.kind, centroid(x))).collect::<Vec<_>>(), 0.6, PHI.powi(-8));
}

fn centroid(x: &Robinson) -> P2 {
    [(x.a[0] + x.b[0] + x.c[0]) / 3.0, (x.a[1] + x.b[1] + x.c[1]) / 3.0]
}

/// No translation between two same-kind tiles of the central region maps
/// the region onto the tiling: the best overlap stays well below 100 %.
fn no_translational_period(tiles: &[(u8, P2)], radius: f64, edge: f64) {
    let q = edge * 1e-3;
    let set: HashSet<(u8, (i64, i64))> = tiles.iter().map(|(k, p)| (*k, key(*p, q))).collect();
    let centre: Vec<&(u8, P2)> = tiles.iter().filter(|(_, p)| d(*p, [0.0, 0.0]) < radius / 2.0).collect();
    let probe = centre.iter().filter(|(_, p)| d(*p, [0.0, 0.0]) < radius / 4.0).take(200);
    let mut best: f64 = 0.0;
    for (k0, p0) in probe {
        for (k1, p1) in &centre {
            if k0 != k1 || d(*p0, *p1) < 0.5 * edge {
                continue;
            }
            let t = [p1[0] - p0[0], p1[1] - p0[1]];
            let inside: Vec<_> = centre.iter().filter(|(_, p)| d([p[0] + t[0], p[1] + t[1]], [0.0, 0.0]) < radius * 0.9).collect();
            if inside.len() < 50 {
                continue;
            }
            let hit = inside.iter().filter(|(k, p)| set.contains(&(*k, key([p[0] + t[0], p[1] + t[1]], q)))).count();
            best = best.max(hit as f64 / inside.len() as f64);
        }
    }
    // A periodic patch has a translation matching every tile; a
    // quasicrystal matches large fractions (local isomorphism), never all.
    println!("best overlap of the central region with a translate of itself: {:.1}%", 100.0 * best);
    assert!(best < 0.99, "the patch repeats under a translation ({best})");
}

#[test]
fn penrose_patches_around_different_points_agree_where_they_overlap() {
    let edge = 0.8;
    let a = penrose_patch(edge, [120.0, -40.0], 20.0).unwrap();
    let b = penrose_patch(edge, [132.0, -35.0], 20.0).unwrap();
    let q = 1e-6;
    let set: HashSet<_> = b.tris.iter().map(|(k, a, b, c)| (*k, key(*a, q), key(*b, q), key(*c, q))).collect();
    let mut shared = 0;
    for (k, p, r, s) in &a.tris {
        let m = [(p[0] + r[0] + s[0]) / 3.0, (p[1] + r[1] + s[1]) / 3.0];
        if d(m, [126.0, -37.5]) < 10.0 {
            assert!(set.contains(&(*k, key(*p, q), key(*r, q), key(*s, q))), "patches disagree in their overlap");
            shared += 1;
        }
    }
    assert!(shared > 500);
    assert!(!a.stars.is_empty());
}

#[test]
fn ammann_beenker_window_is_the_regular_octagon() {
    // A regular octagon: equal supports along the four edge normals' eight
    // directions, and equal supports along the eight vertex directions.
    let support = |t: f64| -> f64 { (0..4).map(|i| (t.cos() * e_perp(i)[0] + t.sin() * e_perp(i)[1]).abs()).sum::<f64>() * 0.5 };
    for k in 0..8 {
        let t = k as f64 * PI / 4.0;
        assert!((support(t) - 0.5 * (1.0 + 2f64.sqrt())).abs() < 1e-12, "edge support {}", support(t));
        assert!((support(t + PI / 8.0) - support(PI / 8.0)).abs() < 1e-12);
    }
    // It is the projection of the cube [−½, ½]⁴: every corner's image lies
    // in it, and points slightly beyond its supports do not.
    for bits in 0..16u32 {
        let c: [f64; 4] = std::array::from_fn(|i| if bits >> i & 1 == 1 { 0.5 } else { -0.5 });
        let p = (0..4).fold([0.0, 0.0], |acc, i| [acc[0] + c[i] * e_perp(i)[0], acc[1] + c[i] * e_perp(i)[1]]);
        assert!(in_window([p[0] * (1.0 - 1e-9), p[1] * (1.0 - 1e-9)]));
    }
    for k in 0..8 {
        let t = k as f64 * PI / 4.0;
        let r = 0.5 * (1.0 + 2f64.sqrt());
        assert!(in_window([0.999 * r * t.cos(), 0.999 * r * t.sin()]) && !in_window([1.001 * r * t.cos(), 1.001 * r * t.sin()]));
    }
}

#[test]
fn ammann_beenker_tiles_cover_the_plane_once_with_the_right_frequencies() {
    let (verts, tiles) = ammann_beenker([0.0, 0.0], 30.0, GAMMA0, 100_000).unwrap();
    assert!(verts.iter().all(|n| accepted(*n, GAMMA0)));
    let squares = tiles.iter().filter(|t| t.is_square()).count() as f64;
    let rhombs = tiles.len() as f64 - squares;
    println!("{} vertices, {} tiles, rhombs/squares {:.4} (√2 = {:.4})", verts.len(), tiles.len(), rhombs / squares, 2f64.sqrt());
    assert!((rhombs / squares - 2f64.sqrt()).abs() < 0.04);
    // Coverage of the inner disk: sample points are covered exactly once.
    let inner: Vec<_> = tiles.iter().filter(|t| d(par(t.corners()[0]), [0.0, 0.0]) < 20.0).collect();
    let quad = |t: &&sg_geometry::quasi::AbTile| t.corners().map(par);
    let mut s = 7u64;
    for _ in 0..3000 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let r = 15.0 * ((s >> 11) as f64 / (1u64 << 53) as f64).sqrt();
        let a = ((s >> 7) % 1_000_000) as f64 / 1e6 * 2.0 * PI;
        let p = [r * a.cos(), r * a.sin()];
        let n = inner.iter().filter(|t| in_quad(quad(t), p)).count();
        assert_eq!(n, 1, "point {p:?} covered {n} times");
    }
    // Edges ±e_i between vertices are shared by exactly two tiles inside.
    let mut edges: HashMap<(Z4, usize), usize> = HashMap::new();
    for t in &tiles {
        let [n, a, _, c] = t.corners();
        *edges.entry((n, t.i)).or_default() += 1;
        *edges.entry((n, t.j)).or_default() += 1;
        *edges.entry((a, t.j)).or_default() += 1;
        *edges.entry((c, t.i)).or_default() += 1;
    }
    for ((n, i), count) in &edges {
        if d(par(*n), [0.0, 0.0]) < 20.0 {
            assert_eq!(*count, 2, "edge at {n:?} along e{i} in {count} tiles");
        }
    }
}

fn in_quad(q: [P2; 4], p: P2) -> bool {
    let s = |a: P2, b: P2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let v = [s(q[0], q[1]), s(q[1], q[2]), s(q[2], q[3]), s(q[3], q[0])];
    v.iter().all(|x| *x > 1e-12) || v.iter().all(|x| *x < -1e-12)
}

#[test]
fn ammann_beenker_diffraction_has_eight_fold_bragg_peaks() {
    let (verts, _) = ammann_beenker([0.0, 0.0], 25.0, GAMMA0, 100_000).unwrap();
    let pts: Vec<P2> = verts.iter().map(|n| par(*n)).collect();
    let n = pts.len() as f64;
    let s = |k: P2| -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for p in &pts {
            let ph = k[0] * p[0] + k[1] * p[1];
            re += ph.cos();
            im += ph.sin();
        }
        (re * re + im * im) / (n * n)
    };
    // Bragg peaks sit at k = π·Σ m_i e_i for m ∈ Z⁴ (the dual of P·Z⁴, as
    // P·Pᵀ = 2·I), with intensity |Ŵ(π·Σ m_i e⊥_i)|² / |W|²: strong when the
    // perpendicular part is small. m = (0, 1, 1, 1): parallel length 1 + √2,
    // perpendicular √2 − 1 (silver ratio). Its seven images under the
    // eight-fold rotation, at 45° steps.
    let len = PI * (1.0 + 2f64.sqrt());
    let peaks: Vec<f64> = (0..8)
        .map(|j| {
            let t = PI / 2.0 + j as f64 * PI / 4.0;
            s([len * t.cos(), len * t.sin()])
        })
        .collect();
    let generic = s([1.234, 0.567]);
    println!("Bragg intensities {peaks:.4?}, generic {generic:.2e}");
    let (lo, hi) = peaks.iter().fold((f64::MAX, 0.0f64), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(lo > 0.2, "no Bragg peak where the projection predicts one");
    assert!(hi / lo < 1.1, "the peaks are not eight-fold symmetric");
    assert!(lo > 100.0 * generic, "peaks not sharp against the background");
}

#[test]
fn ammann_beenker_has_no_translational_period_and_phasons_flip_locally() {
    let (_, tiles) = ammann_beenker([0.0, 0.0], 22.0, GAMMA0, 100_000).unwrap();
    let cents: Vec<(u8, P2)> = tiles
        .iter()
        .map(|t| {
            let c = t.corners().map(par);
            ((t.i * 4 + t.j) as u8, [(c[0][0] + c[2][0]) / 2.0, (c[0][1] + c[2][1]) / 2.0])
        })
        .collect();
    no_translational_period(&cents, 22.0, 1.0);
    // A small phason shift changes a few vertices (local flips), not the
    // whole tiling; both are valid (every vertex in its window).
    let a: HashSet<Z4> = ammann_beenker([0.0, 0.0], 15.0, GAMMA0, 100_000).unwrap().0.into_iter().collect();
    let g2 = [GAMMA0[0] + 0.05, GAMMA0[1] - 0.03];
    let b: HashSet<Z4> = ammann_beenker([0.0, 0.0], 15.0, g2, 100_000).unwrap().0.into_iter().collect();
    let inner = |s: &HashSet<Z4>| s.iter().filter(|n| d(par(**n), [0.0, 0.0]) < 12.0).copied().collect::<HashSet<_>>();
    let (ia, ib) = (inner(&a), inner(&b));
    let changed = ia.symmetric_difference(&ib).count();
    println!("phason shift (0.05, −0.03): {changed} of {} inner vertices changed", ia.len());
    assert!(changed > 0 && changed * 5 < ia.len());
    assert!(ib.iter().all(|n| in_window([perp(*n)[0] - g2[0], perp(*n)[1] - g2[1]])));
    // Patches around different points agree on their overlap.
    let p = ab_patch(1.0, [300.0, 10.0], 12.0, GAMMA0).unwrap();
    let r = ab_patch(1.0, [308.0, 14.0], 12.0, GAMMA0).unwrap();
    let q = 1e-6;
    let set: HashSet<_> = r.tris.iter().map(|(k, a, b, c)| (*k, key(*a, q), key(*b, q), key(*c, q))).collect();
    let mut shared = 0;
    for (k, x, y, z) in &p.tris {
        if d(*x, [304.0, 12.0]) < 5.0 {
            assert!(set.contains(&(*k, key(*x, q), key(*y, q), key(*z, q))));
            shared += 1;
        }
    }
    assert!(shared > 50 && !p.stars.is_empty());
}
