//! The five convex regular 4-polytopes used by Hyperspace (and the
//! 600-cell's vertices used by Spherical Continuum): genuine 4D vertex sets
//! with edges derived from the metric (pairs at the minimum vertex
//! distance), never a 3D mesh.
//!
//! Coordinates: tesseract (±1,±1,±1,±1); 16-cell permutations of
//! (±1,0,0,0); 24-cell permutations of (±1,±1,0,0); 600-cell the 120 unit
//! quaternions of the binary icosahedral group (8 of (±1,0,0,0), 16 of
//! (±½,±½,±½,±½), 96 even permutations of ½(±φ,±1,±1/φ,0)); 120-cell the
//! duals of the 600-cell's 600 tetrahedral cells (normalized cell centres),
//! with edges between cells that share a face.

use crate::math::{dot4, len4, norm4, scale4, sub4, V4};

#[derive(Clone, Debug, PartialEq)]
pub struct Polytope {
    pub name: &'static str,
    pub vertices: Vec<V4>,
    pub edges: Vec<(usize, usize)>,
}

fn edges_at_min_distance(v: &[V4]) -> Vec<(usize, usize)> {
    let mut min = f64::INFINITY;
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            min = min.min(len4(sub4(v[i], v[j])));
        }
    }
    let mut e = Vec::new();
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            if (len4(sub4(v[i], v[j])) - min).abs() < 1e-9 * min.max(1.0) {
                e.push((i, j));
            }
        }
    }
    e
}

fn perms_of(base: V4, even_only: bool) -> Vec<V4> {
    let mut out: Vec<V4> = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    let p = [a, b, c, d];
                    let distinct = (0..4).all(|i| (i + 1..4).all(|j| p[i] != p[j]));
                    if !distinct {
                        continue;
                    }
                    // Parity by counting inversions.
                    let inversions = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).filter(|&(i, j)| p[i] > p[j]).count();
                    if even_only && inversions % 2 == 1 {
                        continue;
                    }
                    for signs in 0..16u32 {
                        let mut v = [0.0; 4];
                        for k in 0..4 {
                            let x = base[p[k]];
                            v[k] = if signs >> k & 1 == 1 { -x } else { x };
                        }
                        if !out.iter().any(|w: &V4| len4(sub4(*w, v)) < 1e-12) {
                            out.push(v);
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn tesseract() -> Polytope {
    let v = perms_of([1.0, 1.0, 1.0, 1.0], false);
    Polytope { name: "Tesseract", edges: edges_at_min_distance(&v), vertices: v }
}

pub fn cell16() -> Polytope {
    let v = perms_of([1.0, 0.0, 0.0, 0.0], false);
    Polytope { name: "16-cell", edges: edges_at_min_distance(&v), vertices: v }
}

pub fn cell24() -> Polytope {
    let v = perms_of([1.0, 1.0, 0.0, 0.0], false);
    Polytope { name: "24-cell", edges: edges_at_min_distance(&v), vertices: v }
}

/// The golden ratio.
pub const PHI: f64 = std::f64::consts::GOLDEN_RATIO;

/// The 120 unit vertices of the 600-cell.
pub fn vertices600() -> Vec<V4> {
    let mut v = perms_of([1.0, 0.0, 0.0, 0.0], false);
    v.extend(perms_of([0.5, 0.5, 0.5, 0.5], false));
    v.extend(perms_of([PHI / 2.0, 0.5, 0.5 / PHI, 0.0], true));
    v
}

pub fn cell600() -> Polytope {
    let v = vertices600();
    Polytope { name: "600-cell", edges: edges_at_min_distance(&v), vertices: v }
}

/// The tetrahedral cells of the 600-cell (4-cliques of its edge graph).
pub fn cells600(p: &Polytope) -> Vec<[usize; 4]> {
    let n = p.vertices.len();
    let mut adj = vec![vec![false; n]; n];
    for &(a, b) in &p.edges {
        adj[a][b] = true;
        adj[b][a] = true;
    }
    let mut cells = Vec::new();
    for a in 0..n {
        let nb: Vec<usize> = (a + 1..n).filter(|&j| adj[a][j]).collect();
        for (i, &b) in nb.iter().enumerate() {
            for (j, &c) in nb.iter().enumerate().skip(i + 1) {
                if !adj[b][c] {
                    continue;
                }
                for &d in nb.iter().skip(j + 1) {
                    if adj[b][d] && adj[c][d] {
                        cells.push([a, b, c, d]);
                    }
                }
            }
        }
    }
    cells
}

pub fn cell120() -> Polytope {
    let p600 = cell600();
    let cells = cells600(&p600);
    let vertices: Vec<V4> = cells
        .iter()
        .map(|c| {
            let s = c.iter().fold([0.0; 4], |acc, &i| {
                let v = p600.vertices[i];
                [acc[0] + v[0], acc[1] + v[1], acc[2] + v[2], acc[3] + v[3]]
            });
            norm4(s)
        })
        .collect();
    // Two cells are adjacent (an edge of the 120-cell) iff they share a face
    // (three vertices).
    let mut edges = Vec::new();
    for i in 0..cells.len() {
        for j in i + 1..cells.len() {
            let shared = cells[i].iter().filter(|x| cells[j].contains(x)).count();
            if shared == 3 {
                edges.push((i, j));
            }
        }
    }
    Polytope { name: "120-cell", vertices, edges }
}

/// The variants of Hyperspace, in variant order.
pub fn variant(i: usize) -> Polytope {
    match i {
        0 => tesseract(),
        1 => cell16(),
        2 => cell24(),
        3 => cell120(),
        _ => cell600(),
    }
}

/// Scales vertices to unit circumradius.
pub fn normalized(p: &Polytope) -> Vec<V4> {
    let r = p.vertices.iter().map(|v| len4(*v)).fold(0.0, f64::max);
    p.vertices.iter().map(|v| scale4(*v, 1.0 / r)).collect()
}

/// Perspective projection 4D→3D from an eye at distance `d` on the +w axis,
/// blended with the orthographic projection by `ortho` (0…1). Returns the
/// projected point and a visibility weight that falls to 0 as the point
/// approaches the projection pole (`w → d`): the TDD's pole clipping.
pub fn project(v: V4, d: f64, ortho: f64) -> ([f64; 3], f64) {
    let denom = d - v[3];
    let pole = (denom / (0.25 * d)).clamp(0.0, 1.0);
    let k = d / denom.max(0.25 * d);
    let persp = [v[0] * k, v[1] * k, v[2] * k];
    let o = ortho.clamp(0.0, 1.0);
    ([persp[0] * (1.0 - o) + v[0] * o, persp[1] * (1.0 - o) + v[1] * o, persp[2] * (1.0 - o) + v[2] * o], pole.max(o))
}

/// `dot4` re-exported for tests.
pub fn dot(a: V4, b: V4) -> f64 {
    dot4(a, b)
}
