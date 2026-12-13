//! Engine 14 — Cosmic Odyssey: the procedural universe (CPU; the kernel
//! `shaders/cosmic.wgsl` draws what this module places).
//!
//! The camera flies along the z axis (x = y = 0). Space is cut into chunks
//! of [`CHUNK_LEN`] along z; the content of chunk k depends only on (seed,
//! k, variant, tier), so a chunk revisited — forward or in reverse — is
//! identical, and neither wall-clock time nor per-frame randomness enters.
//! Only the chunks from `k − BEHIND` to `k + AHEAD` around the camera's
//! chunk exist; their positions are uploaded relative to the camera chunk's
//! origin, so float32 never sees a large coordinate however far the flight
//! goes (the integer chunk index carries the distance).
//!
//! Chunks belong to regions ([`REGION_CHUNKS`] chunks each) following a
//! per-variant grammar: stellar field, planet and moon fly-by, gas giant
//! with rings and an asteroid belt, nebula, gravitational well (a dark body
//! with a disk), void. Every body is placed off the flight axis by its
//! extent at the largest body scale (rings and disks included) plus a
//! margin, so the camera never enters or clips a body: clearance by
//! construction, checked by the tests. The one exception is the throat of
//! Singularity Passage, which sits on the axis and is crossed by an
//! explicit passage (the camera is carried across the excised ball of
//! radius [`PASSAGE_R`] around it, see [`passage`]).
//!
//! Scale and speed are artistic: bodies are compressed to tens of units,
//! the regions to a few hundred, and the flight is cinematic (apparently
//! faster than light in Relativistic Flight). Not an astrophysical
//! simulation.

use crate::engines::SeedRng;
use crate::math::{add3, cross, dot3, norm3, scale3, sub3, V3};
use sg_core::state::Quality;
use std::f64::consts::TAU;

/// Length of a chunk along the flight axis.
pub const CHUNK_LEN: f64 = 120.0;
/// Chunks kept behind and ahead of the camera's chunk.
pub const BEHIND: i64 = 2;
pub const AHEAD: i64 = 8;
/// Chunks per region of the grammar.
pub const REGION_CHUNKS: i64 = 3;
/// Most bodies per chunk.
pub const MAX_BODIES_PER_CHUNK: usize = 3;
/// Least distance from any body surface (ring, disk) to the flight axis.
pub const AXIS_MARGIN: f64 = 10.0;
/// Least distance from an asteroid's surface to the axis.
pub const ASTEROID_MARGIN: f64 = 4.0;
/// Least distance from a near star to the axis.
pub const STAR_MARGIN: f64 = 6.0;
/// Largest factor the Scale control applies to body radii; placement
/// assumes it, so every scale keeps the clearance.
pub const BODY_SCALE_MAX: f64 = 1.3;
/// Largest asteroid semi-axis over its radius.
pub const ROCK_AXIS_MAX: f64 = 1.0;
/// The spin phase wraps here (16 turns: every tumble rate is a multiple
/// of 1/16, so the wrap is seamless).
pub const SPIN_WRAP: f64 = 16.0 * TAU;
/// Radius of the throat of Singularity Passage, and of the ball the
/// passage carries the camera across.
pub const THROAT_R: f64 = 6.0;
pub const PASSAGE_R: f64 = 1.5 * THROAT_R;
/// Outer and inner radius of a dark body's disk over its radius.
pub const DISK_OUT: f64 = 5.0;
pub const DISK_IN: f64 = 2.2;
/// Inner radius of a gas giant's ring over its radius.
pub const RING_IN: f64 = 1.2;

/// Per-tier caps per chunk: stars, asteroids, nebula veils.
pub fn caps(tier: Quality) -> (usize, usize, usize) {
    match tier {
        Quality::Low => (300, 40, 10),
        Quality::Medium => (700, 100, 16),
        Quality::High => (1500, 200, 22),
    }
}

/// Upper bounds of the instances alive at once: bodies, asteroids, stars,
/// veils (window × caps; a corona veil per star body).
pub fn max_instances(tier: Quality) -> (usize, usize, usize, usize) {
    let n = (BEHIND + AHEAD + 1) as usize;
    let (s, r, v) = caps(tier);
    (n * MAX_BODIES_PER_CHUNK, n * r, n * s, n * (v + MAX_BODIES_PER_CHUNK))
}

/// A region of the grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    StellarField = 0,
    PlanetFlyby = 1,
    GasGiant = 2,
    Nebula = 3,
    Well = 4,
    Void = 5,
}

/// The region sequence of a variant (Interstellar Drift, Relativistic
/// Flight, Beyond Andromeda, Singularity Passage).
pub fn grammar(variant: usize) -> &'static [Region] {
    use Region::*;
    match variant {
        0 => &[StellarField, PlanetFlyby, Nebula, GasGiant, StellarField, Void, Nebula, PlanetFlyby],
        1 => &[PlanetFlyby, GasGiant, StellarField, Nebula, PlanetFlyby, Well, GasGiant, Void],
        2 => &[StellarField, Nebula, Void, StellarField, Nebula, PlanetFlyby, StellarField, Well],
        _ => &[StellarField, Nebula, Well, Void, PlanetFlyby, Well, Nebula, GasGiant],
    }
}

/// The region of chunk `k` (the seed shifts where the sequence starts).
pub fn region_of(variant: usize, seed: u32, k: i64) -> Region {
    let g = grammar(variant);
    let shift = (seed % g.len() as u32) as i64;
    g[((k.div_euclid(REGION_CHUNKS) + shift).rem_euclid(g.len() as i64)) as usize]
}

/// Body kinds (the kernel's shading switch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Planet = 0,
    Moon = 1,
    GasGiant = 2,
    Star = 3,
    DarkBody = 4,
}

/// One celestial body (world coordinates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub centre: V3,
    /// Radius at body scale 1.
    pub radius: f64,
    pub kind: Kind,
    /// Outer radius of its ring or disk over the body's radius (1: none).
    pub ring: f64,
    /// Ring / disk / spin axis (unit).
    pub normal: V3,
    /// Palette coordinate of its materials.
    pub tone: f64,
    /// The on-axis throat of Singularity Passage (not scaled by Scale).
    pub throat: bool,
}

impl Body {
    /// Radius drawn at body scale `s`.
    pub fn drawn_radius(&self, s: f64) -> f64 {
        if self.throat {
            self.radius
        } else {
            self.radius * s
        }
    }

    /// Radius of everything the body draws at scale `s` (ring or disk
    /// included).
    pub fn extent(&self, s: f64) -> f64 {
        self.drawn_radius(s) * self.ring.max(1.0)
    }

    /// Distance from the flight axis to the body's farthest-reaching part
    /// at the largest body scale.
    pub fn axis_clearance(&self) -> f64 {
        self.centre[0].hypot(self.centre[1]) - self.extent(BODY_SCALE_MAX)
    }

    /// Inner radius of the ring or disk over the radius.
    pub fn ring_inner(&self) -> f64 {
        if self.kind == Kind::DarkBody {
            DISK_IN
        } else {
            RING_IN
        }
    }
}

/// An asteroid: an ellipsoid (world coordinates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rock {
    pub centre: V3,
    pub radius: f64,
    /// Orientation (unit quaternion x, y, z, w).
    pub quat: [f64; 4],
    /// Semi-axes over the radius (each ≤ [`ROCK_AXIS_MAX`]).
    pub axes: V3,
    /// Tumble rate (radians per radian of the engine's spin phase; a
    /// multiple of 1/16).
    pub spin: f64,
}

/// A chunk's content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chunk {
    pub bodies: Vec<Body>,
    pub rocks: Vec<Rock>,
    /// World-anchored stars: position and brightness 0…1.
    pub stars: Vec<(V3, f64)>,
    /// Nebula veils: centre, size, palette coordinate.
    pub veils: Vec<(V3, f64, f64)>,
}

fn unit(rng: &mut SeedRng) -> V3 {
    let z = rng.range(-1.0, 1.0);
    let a = rng.range(0.0, TAU);
    let s = (1.0 - z * z).sqrt();
    [s * a.cos(), s * a.sin(), z]
}

/// A unit vector within `max_tilt` radians of +z.
fn tilted(rng: &mut SeedRng, max_tilt: f64) -> V3 {
    let t = rng.range(0.0, max_tilt);
    let a = rng.range(0.0, TAU);
    [t.sin() * a.cos(), t.sin() * a.sin(), t.cos()]
}

/// An orthonormal pair spanning the plane normal to the unit vector `n`.
pub fn plane_frame(n: V3) -> (V3, V3) {
    let t = norm3(if n[0].abs() < 0.9 { cross([1.0, 0.0, 0.0], n) } else { cross([0.0, 1.0, 0.0], n) });
    (t, cross(n, t))
}

/// The z of the throat in chunk `k`, if it holds one (Singularity Passage
/// only: the last chunk of each well region).
pub fn throat_of(variant: usize, seed: u32, k: i64) -> Option<f64> {
    (variant == 3 && region_of(variant, seed, k) == Region::Well && k.rem_euclid(REGION_CHUNKS) == REGION_CHUNKS - 1)
        .then_some((k as f64 + 0.55) * CHUNK_LEN)
}

/// The passage of Singularity Passage: moving from `from` to `to` along the
/// axis, a camera that would enter the ball of radius [`PASSAGE_R`] around
/// a throat is carried across it — the ball is excised and its two poles
/// on the axis identified, so the throat is a gateway to the space beyond.
/// Returns the new position and whether a passage happened. Other variants
/// move freely.
pub fn passage(variant: usize, seed: u32, from: f64, to: f64) -> (f64, bool) {
    if variant != 3 || from == to {
        return (to, false);
    }
    let (lo, hi) = (from.min(to), from.max(to));
    let (k0, k1) = (chunk_of(lo - PASSAGE_R), chunk_of(hi + PASSAGE_R));
    // A step crosses a few chunks at most; throats are a region apart.
    for k in k0..=k1.min(k0 + 64) {
        if let Some(zt) = throat_of(variant, seed, k) {
            if to > from && from <= zt - PASSAGE_R && to > zt - PASSAGE_R {
                return (to + 2.0 * PASSAGE_R, true);
            }
            if to < from && from >= zt + PASSAGE_R && to < zt + PASSAGE_R {
                return (to - 2.0 * PASSAGE_R, true);
            }
        }
    }
    (to, false)
}

/// The content of chunk `k` (deterministic in seed, k, variant, tier).
pub fn chunk(variant: usize, seed: u32, k: i64, tier: Quality) -> Chunk {
    let region = region_of(variant, seed, k);
    let salt = (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(variant as u64 * 0x632B_E5AB);
    let mut rng = SeedRng::new(seed, (salt ^ (salt >> 29)) as u32);
    let z0 = k as f64 * CHUNK_LEN;
    let (star_cap, rock_cap, veil_cap) = caps(tier);
    let mut c = Chunk::default();
    // Beyond Andromeda compresses the bodies further (galaxy scale).
    let compress = if variant == 2 { 0.7 } else { 1.0 };
    // A body whose extent at the largest scale clears the axis by the
    // margin plus `extra`.
    let body = |rng: &mut SeedRng, kind: Kind, radius: f64, ring: f64, extra: f64, zf: f64, normal: V3| {
        let a = rng.range(0.0, TAU);
        let d = radius * ring.max(1.0) * BODY_SCALE_MAX + AXIS_MARGIN + extra;
        Body { centre: [d * a.cos(), d * a.sin(), z0 + zf * CHUNK_LEN], radius, kind, ring, normal, tone: rng.unit(), throat: false }
    };
    let in_region = k.rem_euclid(REGION_CHUNKS);
    match region {
        Region::PlanetFlyby if in_region != 2 => {
            let r = rng.range(9.0, 20.0) * compress;
            let n = unit(&mut rng);
            let (extra, zf) = (rng.range(0.0, 20.0), rng.range(0.3, 0.7));
            let p = body(&mut rng, Kind::Planet, r, 1.0, extra, zf, n);
            c.bodies.push(p);
            // Moons beside the planet, on its side away from the axis.
            let moons = 1 + (rng.unit() * 1.99) as usize;
            for _ in 0..moons {
                let mr = rng.range(2.5, 5.0) * compress;
                let len = p.centre[0].hypot(p.centre[1]).max(1e-9);
                let push = (r + mr) * BODY_SCALE_MAX + rng.range(6.0, 20.0);
                let side = rng.range(-1.0, 1.0);
                let (ox, oy) = (p.centre[0] / len, p.centre[1] / len);
                let centre =
                    [p.centre[0] + (ox - side * oy) * push, p.centre[1] + (oy + side * ox) * push, p.centre[2] + rng.range(-25.0, 25.0)];
                let m = Body { centre, radius: mr, kind: Kind::Moon, ring: 1.0, normal: unit(&mut rng), tone: rng.unit(), throat: false };
                if m.axis_clearance() >= AXIS_MARGIN && c.bodies.len() < MAX_BODIES_PER_CHUNK {
                    c.bodies.push(m);
                }
            }
        }
        Region::GasGiant if in_region == 1 => {
            let r = rng.range(22.0, 32.0) * compress;
            let ring = rng.range(1.8, 2.3);
            let n = tilted(&mut rng, 1.2);
            let extra = rng.range(0.0, 25.0);
            c.bodies.push(body(&mut rng, Kind::GasGiant, r, ring, extra, 0.5, n));
        }
        Region::StellarField if in_region == 1 => {
            let r = rng.range(5.0, 10.0) * compress;
            let n = unit(&mut rng);
            let extra = rng.range(20.0, 60.0);
            let zf = rng.range(0.2, 0.8);
            c.bodies.push(body(&mut rng, Kind::Star, r, 1.0, extra, zf, n));
        }
        Region::Well if in_region == 1 && variant != 3 => {
            let n = tilted(&mut rng, 1.1);
            let extra = rng.range(15.0, 35.0);
            c.bodies.push(body(&mut rng, Kind::DarkBody, 5.0, DISK_OUT, extra, 0.5, n));
        }
        Region::Nebula if rng.unit() < 0.35 => {
            let r = rng.range(6.0, 12.0) * compress;
            let n = unit(&mut rng);
            let (extra, zf) = (rng.range(10.0, 40.0), rng.range(0.2, 0.8));
            c.bodies.push(body(&mut rng, Kind::Planet, r, 1.0, extra, zf, n));
        }
        _ => {}
    }
    if let Some(zt) = throat_of(variant, seed, k) {
        let n = tilted(&mut rng, 0.6);
        c.bodies.push(Body {
            centre: [0.0, 0.0, zt],
            radius: THROAT_R,
            kind: Kind::DarkBody,
            ring: DISK_OUT,
            normal: n,
            tone: rng.unit(),
            throat: true,
        });
    }
    // Asteroids: a belt in a gas giant's ring plane, a loose cluster beside
    // a fly-by planet. Each keeps its own clearance from the axis.
    let giant = c.bodies.iter().find(|b| b.kind == Kind::GasGiant).copied();
    let flyby = region == Region::PlanetFlyby && !c.bodies.is_empty();
    let n_rocks = if giant.is_some() {
        rock_cap
    } else if flyby {
        rock_cap / 2
    } else {
        0
    };
    for i in 0..n_rocks {
        let r = rng.range(0.4, 2.0);
        let p = match giant {
            Some(g) => {
                let (t, b) = plane_frame(g.normal);
                let a = rng.range(0.0, TAU);
                let rr = g.extent(BODY_SCALE_MAX) * rng.range(1.08, 1.45);
                let h = rng.range(-2.0, 2.0);
                std::array::from_fn(|j| g.centre[j] + rr * (a.cos() * t[j] + a.sin() * b[j]) + h * g.normal[j])
            }
            None => {
                let p0 = c.bodies[0].centre;
                let s = c.bodies[0].extent(BODY_SCALE_MAX) + 6.0;
                let a = rng.range(0.0, TAU);
                let d = s + rng.range(0.0, 22.0);
                [p0[0] + d * a.cos(), p0[1] + d * a.sin(), p0[2] + rng.range(-40.0, 40.0)]
            }
        };
        let q = unit(&mut rng);
        let w = rng.range(-1.0, 1.0);
        let qn = (1.0 + w * w).sqrt();
        let axes = [1.0, rng.range(0.6, 1.0), rng.range(0.45, 0.85)];
        // Tumble rates are multiples of 1/16, so the spin phase wraps at
        // 16 turns without a jump.
        let spin = (rng.range(-1.0, 1.0) * if i % 3 == 0 { 2.0 } else { 0.7 } * 16.0).round() / 16.0;
        let rock = Rock { centre: p, radius: r, quat: [q[0] / qn, q[1] / qn, q[2] / qn, w / qn], axes, spin };
        if p[0].hypot(p[1]) - r * ROCK_AXIS_MAX >= ASTEROID_MARGIN {
            c.rocks.push(rock);
        }
    }
    // World-anchored stars in a wide cylinder around the axis (Beyond
    // Andromeda gathers most of them into clouds).
    let density = match region {
        Region::Void => 0.2,
        Region::StellarField => 1.0,
        Region::Nebula => 0.6,
        _ => 0.45,
    };
    let n = (star_cap as f64 * density) as usize;
    let clouds: [V3; 4] = std::array::from_fn(|_| {
        let a = rng.range(0.0, TAU);
        let rr = rng.range(40.0, 260.0);
        [rr * a.cos(), rr * a.sin(), z0 + rng.unit() * CHUNK_LEN]
    });
    for i in 0..n {
        let p = if variant == 2 && i % 4 != 0 {
            let cl = clouds[i % clouds.len()];
            let s = 35.0 * rng.unit().powi(2);
            add3(cl, scale3(unit(&mut rng), s))
        } else {
            let a = rng.range(0.0, TAU);
            let rr = 8.0 + 400.0 * rng.unit().powi(2);
            [rr * a.cos(), rr * a.sin(), z0 + rng.unit() * CHUNK_LEN]
        };
        let b = rng.unit();
        if p[0].hypot(p[1]) >= STAR_MARGIN {
            c.stars.push((p, b));
        }
    }
    // Nebula veils.
    let veils = match region {
        Region::Nebula => veil_cap,
        Region::Well => veil_cap / 2,
        Region::Void => 0,
        _ => veil_cap / 5,
    };
    for _ in 0..veils {
        let a = rng.range(0.0, TAU);
        let rr = rng.range(30.0, 220.0);
        c.veils.push(([rr * a.cos(), rr * a.sin(), z0 + rng.unit() * CHUNK_LEN], rng.range(60.0, 160.0), rng.unit()));
    }
    c
}

/// The chunk holding position `z` along the axis.
pub fn chunk_of(z: f64) -> i64 {
    (z / CHUNK_LEN).floor() as i64
}

/// The region at a position along the axis, the next region, and the blend
/// toward it over the region's last chunk (0 … 1, smooth), for the sky.
pub fn region_blend(variant: usize, seed: u32, z: f64) -> (Region, Region, f64) {
    let k = chunk_of(z);
    let start = k.div_euclid(REGION_CHUNKS) * REGION_CHUNKS;
    let here = region_of(variant, seed, k);
    let next = region_of(variant, seed, start + REGION_CHUNKS);
    let in_region = (z / CHUNK_LEN - start as f64) / REGION_CHUNKS as f64;
    let last = 1.0 - 1.0 / REGION_CHUNKS as f64;
    let t = ((in_region - last) / (1.0 - last)).clamp(0.0, 1.0);
    (here, next, t * t * (3.0 - 2.0 * t))
}

/// Rotates `v` by the unit quaternion `q` (x, y, z, w).
pub fn quat_rotate(q: [f64; 4], v: V3) -> V3 {
    let u = [q[0], q[1], q[2]];
    let t = scale3(cross(u, v), 2.0);
    add3(add3(v, scale3(t, q[3])), cross(u, t))
}

/// The nearest hit of a ray with a body drawn at scale `s` (sphere, then
/// its ring or disk annulus), as the kernel's probe mode draws it: the ray
/// parameter t (unit `rd`), or `None`.
pub fn ray_body(ro: V3, rd: V3, b: &Body, s: f64) -> Option<f64> {
    let r = b.drawn_radius(s);
    let oc = sub3(ro, b.centre);
    let hb = dot3(oc, rd);
    let disc = hb * hb - (dot3(oc, oc) - r * r);
    let mut best = None;
    if disc >= 0.0 {
        let t = -hb - disc.sqrt();
        if t > 0.0 {
            best = Some(t);
        }
    }
    if b.ring > 1.0 {
        let dn = dot3(rd, b.normal);
        if dn.abs() > 1e-6 {
            let t = -dot3(oc, b.normal) / dn;
            let q = add3(oc, scale3(rd, t));
            let rr = dot3(q, q).sqrt();
            if t > 0.0 && rr >= r * b.ring_inner() && rr <= r * b.ring && best.is_none_or(|bt| t < bt) {
                best = Some(t);
            }
        }
    }
    best
}

/// The nearest hit of a ray with an asteroid at tumble phase `phase` (the
/// ellipsoid turned by its quaternion after a tumble of `spin · phase`
/// about its own z axis), or `None`.
pub fn ray_rock(ro: V3, rd: V3, k: &Rock, phase: f64) -> Option<f64> {
    // World → rock frame: the inverse quaternion, then the inverse tumble.
    let qi = [-k.quat[0], -k.quat[1], -k.quat[2], k.quat[3]];
    let a = -k.spin * phase;
    let (ca, sa) = (a.cos(), a.sin());
    let to_local = |v: V3| {
        let w = quat_rotate(qi, v);
        [ca * w[0] - sa * w[1], sa * w[0] + ca * w[1], w[2]]
    };
    let s = scale3(k.axes, k.radius);
    let o = to_local(sub3(ro, k.centre));
    let d = to_local(rd);
    let o = [o[0] / s[0], o[1] / s[1], o[2] / s[2]];
    let d = [d[0] / s[0], d[1] / s[1], d[2] / s[2]];
    let aa = dot3(d, d);
    let hb = dot3(o, d);
    let disc = hb * hb - aa * (dot3(o, o) - 1.0);
    if disc < 0.0 {
        return None;
    }
    let t = (-hb - disc.sqrt()) / aa;
    (t > 0.0).then_some(t)
}
