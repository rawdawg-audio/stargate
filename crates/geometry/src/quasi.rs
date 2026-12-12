//! Quasicrystal tilings (CPU; the kernel only draws the tiles): the Penrose
//! P3 rhomb tiling by Robinson-triangle substitution, and the Ammann–Beenker
//! tiling cut and projected from Z⁴. Both are generated around a point of
//! interest, so the camera can travel without the patch running out.
//!
//! **Penrose P3.** Robinson triangles `(kind, A, B, C)`: kind 0 is half a
//! thin rhomb (apex A = 36°, base BC its short diagonal), kind 1 half a
//! thick rhomb (apex A = 108°, base BC its long diagonal); rhomb edges are
//! AB and AC. Substitution (φ the golden ratio):
//! * kind 0: `P = A + (B − A)/φ` → `(0, C, P, B)`, `(1, P, C, A)`;
//! * kind 1: `Q = B + (A − B)/φ`, `R = B + (C − B)/φ` →
//!   `(1, R, C, A)`, `(1, Q, R, B)`, `(0, R, Q, A)`.
//!
//! The seed is the "sun" wheel of ten kind-0 triangles (every second one
//! mirrored) of radius `edge·φ^LEVELS`; after `LEVELS` substitutions every
//! rhomb edge is `edge`. Triangles whose bounding circle misses the region
//! of interest are dropped at each level (the hierarchy stays bounded), and
//! regenerating around another point yields the same tiling where the
//! regions overlap.
//!
//! **Ammann–Beenker.** Lattice Z⁴, parallel basis `e_i = (cos iπ/4,
//! sin iπ/4)`, perpendicular basis `e⊥_i = (cos 3iπ/4, sin 3iπ/4)`
//! (i = 0…3). A point `n` is a vertex when `π⊥(n) − γ` lies in the window
//! `W = π⊥([−½, ½]⁴)`, a regular octagon (the zonogon of the `e⊥_i`); `γ`
//! is the phason shift. Tiles are the squares (`e_i, e_{i+2}`) and 45°
//! rhombs whose four corners are vertices. Vertices are found by a
//! breadth-first search over `±e_i` from an accepted point near the region.

use std::collections::{HashMap, HashSet, VecDeque};
use std::f64::consts::{FRAC_PI_4, PI};

pub type P2 = [f64; 2];

pub const PHI: f64 = std::f64::consts::GOLDEN_RATIO;
/// Substitution levels from the seed wheel (patch radius `edge·φ^LEVELS`).
pub const LEVELS: u32 = 22;

fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn scale(a: P2, s: f64) -> P2 {
    [a[0] * s, a[1] * s]
}
fn dist(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}
fn lerp(a: P2, b: P2, t: f64) -> P2 {
    add(a, scale(sub(b, a), t))
}

/// A Robinson triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Robinson {
    pub kind: u8,
    pub a: P2,
    pub b: P2,
    pub c: P2,
}

impl Robinson {
    fn bounds(&self) -> (P2, f64) {
        let m = scale(add(add(self.a, self.b), self.c), 1.0 / 3.0);
        (m, dist(m, self.a).max(dist(m, self.b)).max(dist(m, self.c)))
    }

    pub fn area(&self) -> f64 {
        let (u, v) = (sub(self.b, self.a), sub(self.c, self.a));
        0.5 * (u[0] * v[1] - u[1] * v[0]).abs()
    }

    pub fn contains(&self, p: P2) -> bool {
        let s = |a: P2, b: P2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let (d1, d2, d3) = (s(self.a, self.b), s(self.b, self.c), s(self.c, self.a));
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(neg && pos)
    }

    pub fn subdivide(&self, out: &mut Vec<Robinson>) {
        let (a, b, c) = (self.a, self.b, self.c);
        if self.kind == 0 {
            let p = lerp(a, b, 1.0 / PHI);
            out.push(Robinson { kind: 0, a: c, b: p, c: b });
            out.push(Robinson { kind: 1, a: p, b: c, c: a });
        } else {
            let q = lerp(b, a, 1.0 / PHI);
            let r = lerp(b, c, 1.0 / PHI);
            out.push(Robinson { kind: 1, a: r, b: c, c: a });
            out.push(Robinson { kind: 1, a: q, b: r, c: b });
            out.push(Robinson { kind: 0, a: r, b: q, c: a });
        }
    }
}

/// The seed wheel of radius `r` about the origin.
pub fn sun(r: f64) -> Vec<Robinson> {
    (0..10)
        .map(|i| {
            let (t0, t1) = ((2 * i - 1) as f64 * PI / 10.0, (2 * i + 1) as f64 * PI / 10.0);
            let mut b = [r * t0.cos(), r * t0.sin()];
            let mut c = [r * t1.cos(), r * t1.sin()];
            if i % 2 == 0 {
                std::mem::swap(&mut b, &mut c);
            }
            Robinson { kind: 0, a: [0.0, 0.0], b, c }
        })
        .collect()
}

/// `levels` substitutions of `seed`, keeping only triangles whose bounding
/// circle meets the disk (`centre`, `radius`). Stops early (returning
/// `None`) if more than `cap` triangles would be kept.
pub fn deflate(seed: Vec<Robinson>, levels: u32, centre: P2, radius: f64, cap: usize) -> Option<Vec<Robinson>> {
    let mut tris = seed;
    let mut next = Vec::new();
    for _ in 0..levels {
        next.clear();
        for t in &tris {
            t.subdivide(&mut next);
        }
        next.retain(|t| {
            let (m, r) = t.bounds();
            dist(m, centre) <= radius + r
        });
        if next.len() > cap {
            return None;
        }
        std::mem::swap(&mut tris, &mut next);
    }
    Some(tris)
}

/// The Penrose patch around `centre` (world units) for rhomb edge `edge`.
pub fn penrose(edge: f64, centre: P2, radius: f64, cap: usize) -> Option<Vec<Robinson>> {
    deflate(sun(edge * PHI.powi(LEVELS as i32)), LEVELS, centre, radius, cap)
}

/// A stable identity of a triangle (its vertices on a grid of `q`).
pub fn tri_id(t: &Robinson, q: f64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ t.kind as u64;
    for p in [t.a, t.b, t.c] {
        for v in p {
            h ^= ((v / q).round() as i64) as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// [`penrose`] with, for every triangle, the identities of its ancestors
/// two and four substitutions up: the tiles of the φ²- and φ⁴-inflated
/// tilings that contain it (substitution is exact, so these "districts"
/// are tiles of the same tiling at larger scales, and the same everywhere
/// the patch is regenerated). The triangles equal those of [`penrose`].
pub fn penrose_hierarchy(edge: f64, centre: P2, radius: f64, cap: usize) -> Option<Vec<(Robinson, u64, u64)>> {
    let coarse = deflate(sun(edge * PHI.powi(LEVELS as i32)), LEVELS - 4, centre, radius, cap)?;
    let q4 = edge * PHI.powi(4) * 1e-3;
    let q2 = edge * PHI.powi(2) * 1e-3;
    let mut out = Vec::new();
    for t4 in &coarse {
        let id4 = tri_id(t4, q4);
        for t2 in deflate(vec![*t4], 2, centre, radius, cap)? {
            let id2 = tri_id(&t2, q2);
            for t in deflate(vec![t2], 2, centre, radius, cap)? {
                out.push((t, id2, id4));
            }
        }
        if out.len() > cap {
            return None;
        }
    }
    Some(out)
}

/// A hash of `x` in 0…1.
pub fn unit_hash(x: u64) -> f64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Circumradius of the Ammann–Beenker window (a regular octagon of unit
/// side): `1 / (2 sin(π/8))`.
pub fn window_radius() -> f64 {
    1.0 / (2.0 * (PI / 8.0).sin())
}

/// How deep the tile lies in the acceptance window, 0 (edge) … 1 (centre):
/// one minus the distance of its centre's perpendicular image from the
/// window centre over the window's circumradius. A structural, aperiodic
/// scalar of the cut-and-project tiling (deep tiles sit in the most
/// symmetric neighbourhoods).
pub fn window_depth(t: &AbTile, gamma: P2) -> f64 {
    let c = t.corners();
    let m = scale(c.iter().fold([0.0, 0.0], |acc, z| add(acc, perp(*z))), 0.25);
    let d = dist(m, gamma);
    (1.0 - d / window_radius()).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------
// Ammann–Beenker

pub type Z4 = [i64; 4];

pub fn e_par(i: usize) -> P2 {
    let t = i as f64 * FRAC_PI_4;
    [t.cos(), t.sin()]
}

pub fn e_perp(i: usize) -> P2 {
    let t = 3.0 * i as f64 * FRAC_PI_4;
    [t.cos(), t.sin()]
}

pub fn par(n: Z4) -> P2 {
    (0..4).fold([0.0, 0.0], |acc, i| add(acc, scale(e_par(i), n[i] as f64)))
}

pub fn perp(n: Z4) -> P2 {
    (0..4).fold([0.0, 0.0], |acc, i| add(acc, scale(e_perp(i), n[i] as f64)))
}

/// `p` inside the window `π⊥([−½, ½]⁴)` (a zonogon: for each generator's
/// normal, the support is half the sum of the projections).
pub fn in_window(p: P2) -> bool {
    (0..4).all(|k| {
        let v = e_perp(k);
        let n = [-v[1], v[0]];
        let h: f64 = (0..4).map(|i| (n[0] * e_perp(i)[0] + n[1] * e_perp(i)[1]).abs()).sum::<f64>() * 0.5;
        (n[0] * p[0] + n[1] * p[1]).abs() <= h
    })
}

pub fn accepted(n: Z4, gamma: P2) -> bool {
    in_window(sub(perp(n), gamma))
}

/// An Ammann–Beenker tile: corners `n, n + e_i, n + e_i + e_j, n + e_j`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AbTile {
    pub n: Z4,
    pub i: usize,
    pub j: usize,
}

impl AbTile {
    pub fn is_square(&self) -> bool {
        self.j - self.i == 2
    }

    pub fn corners(&self) -> [Z4; 4] {
        let mut a = self.n;
        a[self.i] += 1;
        let mut b = a;
        b[self.j] += 1;
        let mut c = self.n;
        c[self.j] += 1;
        [self.n, a, b, c]
    }
}

/// Ammann–Beenker vertices within `radius` (edge units) of `centre`, and
/// the tiles among them. `None` if more than `cap` vertices.
pub fn ammann_beenker(centre: P2, radius: f64, gamma: P2, cap: usize) -> Option<(Vec<Z4>, Vec<AbTile>)> {
    // Lift the centre: P·Pᵀ = 2·I for P = [e_i; e⊥_i], so n ≈ Pᵀ(x, y)/2;
    // search around it for an accepted point.
    let lift: [f64; 4] = std::array::from_fn(|i| {
        0.5 * (e_par(i)[0] * centre[0] + e_par(i)[1] * centre[1] + e_perp(i)[0] * gamma[0] + e_perp(i)[1] * gamma[1])
    });
    let base: Z4 = std::array::from_fn(|i| lift[i].round() as i64);
    let mut start = None;
    'search: for r in 0..4i64 {
        for d0 in -r..=r {
            for d1 in -r..=r {
                for d2 in -r..=r {
                    for d3 in -r..=r {
                        let n = [base[0] + d0, base[1] + d1, base[2] + d2, base[3] + d3];
                        if accepted(n, gamma) && dist(par(n), centre) < radius {
                            start = Some(n);
                            break 'search;
                        }
                    }
                }
            }
        }
    }
    let start = start?;
    let mut seen: HashSet<Z4> = HashSet::new();
    let mut queue = VecDeque::new();
    seen.insert(start);
    queue.push_back(start);
    let mut verts = Vec::new();
    while let Some(n) = queue.pop_front() {
        verts.push(n);
        if verts.len() > cap {
            return None;
        }
        for i in 0..4 {
            for s in [-1i64, 1] {
                let mut m = n;
                m[i] += s;
                if !seen.contains(&m) && accepted(m, gamma) && dist(par(m), centre) <= radius + 1.5 {
                    seen.insert(m);
                    queue.push_back(m);
                }
            }
        }
    }
    let set: HashSet<Z4> = verts.iter().copied().collect();
    let mut tiles = Vec::new();
    for &n in &verts {
        for i in 0..4 {
            for j in i + 1..4 {
                let t = AbTile { n, i, j };
                if t.corners().iter().all(|c| set.contains(c)) {
                    tiles.push(t);
                }
            }
        }
    }
    Some((verts, tiles))
}

/// Vertices at which the given corner angles of the tiles meet with full
/// rotational symmetry: `count` equal corners (Penrose: 10 thin-rhomb
/// apexes = a five-fold star; Ammann–Beenker: 8 rhomb acute corners).
pub fn star_centres(points: impl Iterator<Item = P2>, count: usize, quantum: f64) -> Vec<P2> {
    let mut hits: HashMap<(i64, i64), (P2, usize)> = HashMap::new();
    for p in points {
        let key = ((p[0] / quantum).round() as i64, (p[1] / quantum).round() as i64);
        hits.entry(key).or_insert((p, 0)).1 += 1;
    }
    hits.into_values().filter(|(_, n)| *n == count).map(|(p, _)| p).collect()
}
