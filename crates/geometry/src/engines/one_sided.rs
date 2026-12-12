//! Engine 7 — One-Sided Universe (`shaders/one_sided.wgsl`, CPU reference
//! `crate::topology`): the Möbius strip and two Klein bottle immersions as
//! tessellated parametric meshes with their seam identifications, lit on
//! both faces, with travelling markers that change sides each time they
//! cross the seam — the orientation reversal made visible. The Klein
//! immersions intersect themselves (no embedding in R³ exists).

use super::{look_at, orbit, set_camera, AttrFormat, Blend, DrawData, Engine, PassSpec, QualityLimits, SeedRng, Topology};
use crate::topology::{mesh, Marker, Surface};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

const MESH_ATTRS: [(AttrFormat, u64, u32); 3] = [(AttrFormat::F32x3, 0, 0), (AttrFormat::F32x3, 12, 1), (AttrFormat::F32x2, 24, 2)];
const MARKER_ATTRS: [(AttrFormat, u64, u32); 2] = [(AttrFormat::F32x4, 0, 0), (AttrFormat::F32x4, 16, 1)];

pub const PASSES: [PassSpec; 2] = [
    PassSpec {
        vs_entry: "vs_surface",
        fs_entry: "fs_surface",
        topology: Topology::TriangleList,
        blend: Blend::Alpha,
        depth_test: true,
        depth_write: true,
        slot: Some(0),
        vertex_stride: 32,
        vertex_attrs: &MESH_ATTRS,
        instance_stride: 0,
        instance_attrs: &[],
        vertices_per_instance: 0,
    },
    PassSpec {
        vs_entry: "vs_marker",
        fs_entry: "fs_marker",
        topology: Topology::TriangleList,
        blend: Blend::Additive,
        depth_test: true,
        depth_write: false,
        slot: Some(1),
        vertex_stride: 0,
        vertex_attrs: &[],
        instance_stride: 32,
        instance_attrs: &MARKER_ATTRS,
        vertices_per_instance: 6,
    },
];

/// Grid of each tessellation tier (u, v).
pub fn tier_grid(s: Surface, detail: f64) -> (usize, usize) {
    let t = if detail < 0.34 {
        0
    } else if detail < 0.67 {
        1
    } else {
        2
    };
    match s {
        Surface::Mobius => [(96, 16), (160, 24), (256, 40)][t],
        _ => [(96, 48), (160, 72), (240, 112)][t],
    }
}

#[derive(Clone, Debug)]
pub struct OneSided {
    surface: Surface,
    markers: Vec<Marker>,
    mesh_key: (usize, usize, i64),
    surface_data: DrawData,
    marker_data: DrawData,
    yaw: f64,
    ripple_phase: f64,
    version: u64,
}

impl OneSided {
    pub fn new(variant: usize, seed: u32) -> OneSided {
        let mut rng = SeedRng::new(seed, 7);
        let surface = Surface::of_variant(variant);
        let (v0, v1, _) = surface.v_range();
        let markers = (0..12)
            .map(|k| Marker {
                u: rng.range(0.0, surface.u_period()),
                v: v0 + (v1 - v0) * (0.2 + 0.6 * rng.unit()),
                side: 1.0,
                hue: k as f64 / 12.0,
            })
            .collect();
        OneSided {
            surface,
            markers,
            mesh_key: (0, 0, i64::MIN),
            surface_data: DrawData::default(),
            marker_data: DrawData::default(),
            yaw: rng.range(0.0, TAU),
            ripple_phase: 0.0,
            version: 0,
        }
    }

    pub fn surface(&self) -> Surface {
        self.surface
    }

    pub fn markers(&self) -> &[Marker] {
        &self.markers
    }

    fn width(scale: f64) -> f64 {
        (0.6 * scale.clamp(0.25, 8.0).powf(0.3)).clamp(0.3, 1.2)
    }
}

impl Engine for OneSided {
    fn scene(&self) -> SceneId {
        SceneId::OneSidedUniverse
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        let dt = vs.dt;
        let width = Self::width(c.scale);
        let (nu, nv) = tier_grid(self.surface, c.detail);
        let key = (nu, nv, (width * 64.0).round() as i64);
        if key != self.mesh_key {
            let m = mesh(self.surface, nu, nv, width);
            self.version += 1;
            self.surface_data = DrawData { vertices: m.vertices, indices: m.indices, instances: Vec::new(), version: self.version };
            self.mesh_key = key;
        }
        let speed = (0.25 + 0.6 * c.motion) * (1.0 + c.travel);
        for m in &mut self.markers {
            m.advance(self.surface, dt * speed * 0.35);
        }
        self.yaw = (self.yaw + dt * (0.08 * c.motion + 0.2 * c.view_roll)).rem_euclid(TAU);
        self.ripple_phase = (self.ripple_phase + dt * (0.5 + c.motion)).rem_euclid(TAU * 2.0);
        let count = 3 + (c.symmetry * 9.0).round() as usize;
        let mut inst = Vec::with_capacity(count * 8);
        for m in self.markers.iter().take(count) {
            let p = m.position(self.surface, width, 0.06);
            inst.extend([p[0] as f32, p[1] as f32, p[2] as f32, m.side as f32, m.hue as f32, 0.0, 0.0, 0.0]);
        }
        self.version += 1;
        self.marker_data = DrawData { instances: inst, version: self.version, ..DrawData::default() };
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        // Framing distance per surface (their extents differ: the Möbius ring
        // and the bottle are about half the figure-8's size).
        let base = match self.surface {
            Surface::Mobius => 2.4,
            Surface::Klein8 => 3.1,
            Surface::KleinBottle => 2.3,
        };
        let eye = orbit([0.0, 0.0, 0.0], base - 0.5 * c.travel.abs(), self.yaw + vs.view[0], 0.45 + vs.view[1]);
        let (eye, frame) = look_at(eye, [0.0, 0.0, 0.0], 0.0);
        set_camera(u, eye, &frame);
        let kind = match self.surface {
            Surface::Mobius => 0.0,
            Surface::Klein8 => 1.0,
            Surface::KleinBottle => 2.0,
        };
        u.extra[0] = [
            Self::width(c.scale) as f32,
            (0.08 * c.deformation + 0.06 * c.ripple) as f32,
            self.ripple_phase as f32,
            (0.45 + 0.55 * c.density) as f32,
        ];
        u.extra[1] = [kind, self.surface.u_period() as f32, 0.0, 0.0];
    }

    fn passes(&self) -> &'static [PassSpec] {
        &PASSES
    }

    fn slot(&self, i: usize) -> Option<&DrawData> {
        match i {
            0 => Some(&self.surface_data),
            1 => Some(&self.marker_data),
            _ => None,
        }
    }
}
