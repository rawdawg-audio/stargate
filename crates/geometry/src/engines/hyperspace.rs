//! Engine 6 — Hyperspace (`shaders/hyperspace.wgsl`, CPU reference
//! `crate::polytopes`): the tesseract, 16-cell, 24-cell, 120-cell and
//! 600-cell as genuine 4D vertex/edge sets. The vertex shader rotates them
//! in the six coordinate planes (XY, XZ, XW, YZ, YW, ZW), projects 4D→3D
//! (perspective from an eye on the +w axis, blended with orthographic by
//! Symmetry) with fading near the projection pole, then 3D→screen.

use super::{look_at, orbit, set_camera, AttrFormat, Blend, DrawData, Engine, PassSpec, QualityLimits, SeedRng, Topology};
use crate::math::{identity4, mul_mm, plane_rotation, to_f32_m4, M4};
use crate::polytopes::{normalized, variant};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// The six rotation planes, in (i, j) coordinate pairs: XY XZ XW YZ YW ZW.
pub const PLANES: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

/// The rotation for the six plane angles, applied in `PLANES` order.
pub fn rotation(angles: &[f64; 6]) -> M4 {
    let mut m = identity4();
    for (k, (i, j)) in PLANES.iter().enumerate() {
        m = mul_mm(&plane_rotation(*i, *j, angles[k]), &m);
    }
    m
}

const EDGE_ATTRS: [(AttrFormat, u64, u32); 2] = [(AttrFormat::F32x4, 0, 0), (AttrFormat::F32x4, 16, 1)];
const VERT_ATTRS: [(AttrFormat, u64, u32); 1] = [(AttrFormat::F32x4, 0, 0)];

pub const PASSES: [PassSpec; 2] = [
    PassSpec {
        vs_entry: "vs_edge",
        fs_entry: "fs_glow",
        topology: Topology::TriangleList,
        blend: Blend::Additive,
        depth_test: false,
        depth_write: false,
        slot: Some(0),
        vertex_stride: 0,
        vertex_attrs: &[],
        instance_stride: 32,
        instance_attrs: &EDGE_ATTRS,
        vertices_per_instance: 6,
    },
    PassSpec {
        vs_entry: "vs_vertex",
        fs_entry: "fs_glow",
        topology: Topology::TriangleList,
        blend: Blend::Additive,
        depth_test: false,
        depth_write: false,
        slot: Some(1),
        vertex_stride: 0,
        vertex_attrs: &[],
        instance_stride: 16,
        instance_attrs: &VERT_ATTRS,
        vertices_per_instance: 6,
    },
];

#[derive(Clone, Debug)]
pub struct Hyperspace {
    angles: [f64; 6],
    rates: [f64; 6],
    yaw: f64,
    edges: DrawData,
    verts: DrawData,
    pub vertex_count: usize,
    pub edge_count: usize,
}

impl Hyperspace {
    pub fn new(variant_index: usize, seed: u32) -> Hyperspace {
        let mut rng = SeedRng::new(seed, 6);
        let p = variant(variant_index);
        let v = normalized(&p);
        let mut edges = DrawData { version: 1, ..DrawData::default() };
        for &(a, b) in &p.edges {
            edges.instances.extend(v[a].iter().map(|x| *x as f32));
            edges.instances.extend(v[b].iter().map(|x| *x as f32));
        }
        let mut verts = DrawData { version: 1, ..DrawData::default() };
        for x in &v {
            verts.instances.extend(x.iter().map(|c| *c as f32));
        }
        // 3D-plane rates are slow; w-plane rates follow Dimension Rotation.
        let rates = std::array::from_fn(|k| rng.range(0.6, 1.4) * if PLANES[k].1 == 3 { 0.35 } else { 0.05 });
        Hyperspace {
            angles: std::array::from_fn(|_| rng.range(0.0, TAU)),
            rates,
            yaw: rng.range(0.0, TAU),
            vertex_count: v.len(),
            edge_count: p.edges.len(),
            edges,
            verts,
        }
    }

    pub fn rotation(&self) -> M4 {
        rotation(&self.angles)
    }
}

impl Engine for Hyperspace {
    fn scene(&self) -> SceneId {
        SceneId::Hyperspace
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        let dt = vs.dt;
        for k in 0..6 {
            let w_plane = PLANES[k].1 == 3;
            let speed = if w_plane { c.dim_rotation * (1.0 + 0.5 * vs.direct.bands[k % 3]) } else { c.motion * 0.4 };
            self.angles[k] = (self.angles[k] + dt * self.rates[k] * speed).rem_euclid(TAU);
        }
        self.yaw = (self.yaw + dt * (0.04 * c.motion + 0.2 * c.view_roll)).rem_euclid(TAU);
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        u.aux = to_f32_m4(&self.rotation());
        let dist = 3.1 - 0.5 * c.travel;
        let eye = orbit([0.0, 0.0, 0.0], dist, self.yaw + vs.view[0], 0.25 + vs.view[1]);
        let (eye, frame) = look_at(eye, [0.0, 0.0, 0.0], 0.0);
        set_camera(u, eye, &frame);
        let d4 = 1.6 + 1.4 * c.scale.clamp(0.25, 8.0).powf(0.3);
        u.extra[0] = [d4 as f32, c.symmetry as f32, (0.6 + 2.4 * c.detail) as f32, c.deformation as f32];
        u.extra[1] = [c.density as f32, self.vertex_count as f32, 0.0, 0.0];
    }

    fn passes(&self) -> &'static [PassSpec] {
        &PASSES
    }

    fn slot(&self, i: usize) -> Option<&DrawData> {
        match i {
            0 => Some(&self.edges),
            1 => Some(&self.verts),
            _ => None,
        }
    }
}
