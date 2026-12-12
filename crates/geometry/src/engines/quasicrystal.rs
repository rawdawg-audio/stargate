//! Engine 11 — Quasicrystal (`shaders/quasicrystal.wgsl`, CPU construction
//! `crate::quasi`): a Penrose P3 rhomb tiling by Robinson-triangle
//! substitution, or an Ammann–Beenker tiling cut and projected from Z⁴,
//! generated around the camera and regenerated (as the same tiling) when it
//! has moved. Tiles are raised as prisms; vertices with full rotational
//! symmetry (Penrose suns: five thick rhombs; Ammann–Beenker stars: eight
//! rhombs) can be emphasised.

use super::{look_at, set_camera, AttrFormat, Blend, DrawData, Engine, PassSpec, QualityLimits, SeedRng, Topology, FULLSCREEN};
use crate::quasi::{self, ammann_beenker, par, penrose, star_centres, Robinson, P2, PHI};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use sg_core::state::Quality;
use std::collections::HashMap;
use std::f64::consts::TAU;

const TILE_ATTRS: [(AttrFormat, u64, u32); 2] = [(AttrFormat::F32x4, 0, 0), (AttrFormat::F32x4, 16, 1)];

pub const PASSES: [PassSpec; 2] = [
    PassSpec { fs_entry: "fs_sky", ..FULLSCREEN },
    PassSpec {
        vs_entry: "vs_tile",
        fs_entry: "fs_tile",
        topology: Topology::TriangleList,
        blend: Blend::Replace,
        depth_test: true,
        depth_write: true,
        slot: Some(0),
        vertex_stride: 0,
        vertex_attrs: &[],
        instance_stride: 32,
        instance_attrs: &TILE_ATTRS,
        // Top triangle, then the side walls under its two tile edges.
        vertices_per_instance: 15,
    },
];

/// Default phason shift: generic (no lattice point on the window boundary).
pub const GAMMA0: P2 = [0.031_416, 0.018_257];
/// Triangle budget (Penrose) and vertex budget (Ammann–Beenker).
pub const MAX_TRIANGLES: usize = 200_000;
pub const MAX_VERTICES: usize = 60_000;

/// View radius (world units) for the detail control within the tier.
pub fn view_radius(tier: Quality, detail: f64) -> f64 {
    let cap = match tier {
        Quality::Low => 22.0,
        Quality::Medium => 34.0,
        Quality::High => 48.0,
    };
    (12.0 + (cap - 12.0) * detail.clamp(0.0, 1.0)).min(cap)
}

/// Rhomb edge (world units) for the scale control.
pub fn edge_length(scale: f64) -> f64 {
    0.8 * scale.clamp(0.25, 8.0).sqrt()
}

/// Phason shift for the dimension-rotation control (−1 … 1).
pub fn phason(dim_rotation: f64) -> P2 {
    let a = 0.6 * dim_rotation.clamp(-1.0, 1.0);
    [GAMMA0[0] + a * 0.7f64.cos(), GAMMA0[1] + a * 0.7f64.sin()]
}

/// One generated patch, in world units.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    /// Triangles `(kind, A, B, C)`; kind 0 thin / 1 thick (Penrose), 2
    /// square / 3 rhomb (Ammann–Beenker). Edges AB and AC are tile edges.
    pub tris: Vec<(u8, P2, P2, P2)>,
    pub stars: Vec<P2>,
}

pub fn penrose_patch(edge: f64, centre: P2, radius: f64) -> Option<Patch> {
    let tris = penrose(edge, centre, radius, MAX_TRIANGLES)?;
    // Suns: five thick rhombs meet with their 72° corners (B, C of the
    // thick halves): ten triangle corners at one vertex.
    let stars = star_centres(tris.iter().filter(|t| t.kind == 1).flat_map(|t| [t.b, t.c]), 10, edge * 1e-3);
    Some(Patch { tris: tris.iter().map(|t: &Robinson| (t.kind, t.a, t.b, t.c)).collect(), stars })
}

pub fn ab_patch(edge: f64, centre: P2, radius: f64, gamma: P2) -> Option<Patch> {
    let c = [centre[0] / edge, centre[1] / edge];
    let (_, tiles) = ammann_beenker(c, radius / edge, gamma, MAX_VERTICES)?;
    let w = |p: P2| [p[0] * edge, p[1] * edge];
    let mut tris = Vec::with_capacity(tiles.len() * 2);
    let mut acute = Vec::new();
    for t in &tiles {
        let [n, a, b, cc] = t.corners().map(|z| w(par(z)));
        let kind = if t.is_square() { 2 } else { 3 };
        tris.push((kind, n, a, cc));
        tris.push((kind, b, a, cc));
        if !t.is_square() {
            // 45° corners: at n and b when e_i, e_j are 45° apart, else at a, c.
            if t.j - t.i == 1 {
                acute.extend([n, b]);
            } else {
                acute.extend([a, cc]);
            }
        }
    }
    let stars = star_centres(acute.into_iter(), 8, edge * 1e-3);
    Some(Patch { tris, stars })
}

#[derive(Clone, Debug)]
pub struct Quasicrystal {
    variant: usize,
    pos: P2,
    heading: f64,
    turn: f64,
    key: Option<(i64, i64, i64, i64, i64)>,
    origin: P2,
    regen_at: P2,
    data: DrawData,
    version: u64,
    patch_tris: usize,
    patch_stars: usize,
}

impl Quasicrystal {
    pub fn new(variant: usize, seed: u32) -> Quasicrystal {
        let mut rng = SeedRng::new(seed, 11);
        let r = rng.range(0.0, 200.0);
        let a = rng.range(0.0, TAU);
        Quasicrystal {
            variant: variant.min(1),
            pos: [r * a.cos(), r * a.sin()],
            heading: rng.range(0.0, TAU),
            turn: rng.range(0.0, TAU),
            key: None,
            origin: [0.0; 2],
            regen_at: [f64::MAX; 2],
            data: DrawData::default(),
            version: 0,
            patch_tris: 0,
            patch_stars: 0,
        }
    }

    pub fn patch_size(&self) -> (usize, usize) {
        (self.patch_tris, self.patch_stars)
    }

    /// The camera's ground position (world units, not origin-relative).
    pub fn ground(&self) -> P2 {
        self.pos
    }

    /// The local origin the uploaded tiles are relative to.
    pub fn origin(&self) -> P2 {
        self.origin
    }

    fn upload(&mut self, patch: &Patch, edge: f64) {
        // Nearest sun/star per triangle (grid of cells 4 edges wide).
        let cell = 4.0 * edge;
        let mut grid: HashMap<(i64, i64), Vec<P2>> = HashMap::new();
        for s in &patch.stars {
            grid.entry(((s[0] / cell).floor() as i64, (s[1] / cell).floor() as i64)).or_default().push(*s);
        }
        let o = self.origin;
        let mut inst = Vec::with_capacity(patch.tris.len() * 8);
        for &(kind, a, b, c) in &patch.tris {
            // Measured from the rhomb's centre (the midpoint of the shared
            // diagonal BC), so both halves of a tile get the same height.
            let m = [(b[0] + c[0]) / 2.0, (b[1] + c[1]) / 2.0];
            let (gx, gy) = ((m[0] / cell).floor() as i64, (m[1] / cell).floor() as i64);
            let mut best = f64::MAX;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for s in grid.get(&(gx + dx, gy + dy)).into_iter().flatten() {
                        best = best.min(((s[0] - m[0]).powi(2) + (s[1] - m[1]).powi(2)).sqrt());
                    }
                }
            }
            let star = (-(best / (2.2 * edge)).powi(2)).exp();
            let f = |p: P2| [(p[0] - o[0]) as f32, (p[1] - o[1]) as f32];
            let (fa, fb, fc) = (f(a), f(b), f(c));
            inst.extend([fa[0], fa[1], fb[0], fb[1], fc[0], fc[1], kind as f32, star as f32]);
        }
        self.version += 1;
        self.data = DrawData { instances: inst, version: self.version, ..DrawData::default() };
        self.patch_tris = patch.tris.len();
        self.patch_stars = patch.stars.len();
    }
}

impl Engine for Quasicrystal {
    fn scene(&self) -> SceneId {
        SceneId::Quasicrystal
    }

    fn advance(&mut self, vs: &VisualState, limits: &QualityLimits) {
        let c = &vs.controls;
        let edge = edge_length(c.scale);
        // Wander: a slowly turning heading; Penrose stays well inside its
        // (huge, finite) seed wheel by steering back toward the centre.
        self.turn = (self.turn + vs.dt * 0.05 * (0.3 + c.motion)).rem_euclid(TAU);
        self.heading += vs.dt * 0.06 * self.turn.sin();
        if self.variant == 0 {
            let limit = 0.3 * edge * PHI.powi(quasi::LEVELS as i32);
            let r = (self.pos[0].powi(2) + self.pos[1].powi(2)).sqrt();
            if r > limit {
                self.heading = (-self.pos[1]).atan2(-self.pos[0]);
            }
        }
        let v = 1.4 * edge * c.travel;
        self.pos = [self.pos[0] + vs.dt * v * self.heading.cos(), self.pos[1] + vs.dt * v * self.heading.sin()];
        // Regenerate when the camera has moved a quarter of the view radius,
        // or the tile size, radius or phason changed.
        let radius = view_radius(limits.tier, c.detail);
        let gamma = phason(c.dim_rotation);
        let key = (
            (edge * 1e3).round() as i64,
            (radius * 10.0).round() as i64,
            if self.variant == 1 { (gamma[0] * 2e3).round() as i64 } else { 0 },
            if self.variant == 1 { (gamma[1] * 2e3).round() as i64 } else { 0 },
            self.variant as i64,
        );
        let moved = ((self.pos[0] - self.regen_at[0]).powi(2) + (self.pos[1] - self.regen_at[1]).powi(2)).sqrt();
        if self.key != Some(key) || moved > 0.25 * radius {
            let gen_r = radius * 1.3 + 2.0 * edge;
            let patch = if self.variant == 0 { penrose_patch(edge, self.pos, gen_r) } else { ab_patch(edge, self.pos, gen_r, gamma) };
            if let Some(p) = patch {
                self.origin = [(self.pos[0] / edge).round() * edge, (self.pos[1] / edge).round() * edge];
                self.upload(&p, edge);
            }
            self.regen_at = self.pos;
            self.key = Some(key);
        }
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let edge = edge_length(c.scale);
        let relief = c.deformation.clamp(0.0, 1.0);
        let eye_h = edge * (3.2 + 2.2 * relief);
        let g = [self.pos[0] - self.origin[0], self.pos[1] - self.origin[1]];
        let yaw = self.heading + vs.view[0];
        let pitch = -0.5 + 0.12 * (0.5 * self.turn).sin() + vs.view[1];
        let eye = [g[0], eye_h, g[1]];
        let dir = [yaw.cos() * pitch.cos(), pitch.sin(), yaw.sin() * pitch.cos()];
        let (eye, frame) = look_at(eye, [eye[0] + dir[0], eye[1] + dir[1], eye[2] + dir[2]], 0.15 * c.view_roll);
        set_camera(u, eye, &frame);
        u.extra[0] = [edge as f32, relief as f32, c.symmetry as f32, c.density as f32];
        u.extra[1] = [self.variant as f32, view_radius(limits.tier, c.detail) as f32, 0.0, 0.0];
    }

    fn passes(&self) -> &'static [PassSpec] {
        &PASSES
    }

    fn slot(&self, i: usize) -> Option<&DrawData> {
        (i == 0).then_some(&self.data)
    }
}
