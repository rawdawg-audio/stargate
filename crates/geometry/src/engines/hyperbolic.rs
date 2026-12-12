//! Engine 4 — Hyperbolic Labyrinth (`shaders/hyperbolic.wgsl`, CPU
//! reference `crate::hyperbolic`): H²×R with H² on the hyperboloid, tiled by
//! a hyperbolic triangle reflection group. Walls are the images of the
//! group's third mirror extruded along R as arches of fixed *absolute*
//! height and thickness, so the curvature radius R (K = −1/R² on the H²
//! factor only) changes the geometry, not just the zoom. The camera moves
//! along H² geodesics with parallel transport and is recentred by group
//! reflections (the tiling is invariant, so the view does not jump).

use super::{Engine, QualityLimits, SeedRng};
use crate::hyperbolic::{lorentz, Frame, TriangleGroup, GROUPS};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// Height of the walls' tops above the floor (absolute units).
pub const WALL_HEIGHT: f64 = 1.4;
/// Recentre when the camera is this far (cosh of the distance) from the origin.
pub const RECENTER_COSH: f64 = 2.5;

pub fn group_of(variant: usize) -> TriangleGroup {
    let (p, q, r) = GROUPS[variant.min(2)];
    TriangleGroup::new(p, q, r).expect("the variant groups are hyperbolic")
}

#[derive(Clone, Debug)]
pub struct Hyperbolic {
    variant: usize,
    group: TriangleGroup,
    frame: Frame,
    parity: u32,
    turn_phase: f64,
    height: f64,
    recentres: u64,
}

impl Hyperbolic {
    pub fn new(variant: usize, seed: u32) -> Hyperbolic {
        let mut rng = SeedRng::new(seed, 4);
        let group = group_of(variant);
        let mut frame = Frame::origin(rng.range(0.0, TAU));
        // Start inside the cell, slightly off its centre.
        frame.advance(rng.range(0.05, 0.25));
        frame.turn(rng.range(-0.5, 0.5));
        let parity = frame.recenter(&group);
        Hyperbolic { variant, group, frame, parity, turn_phase: rng.range(0.0, TAU), height: 0.32, recentres: 0 }
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    pub fn group(&self) -> &TriangleGroup {
        &self.group
    }

    pub fn recentres(&self) -> u64 {
        self.recentres
    }

    /// Distance (unit hyperboloid) from the camera to the nearest wall line.
    pub fn wall_distance(&self) -> f64 {
        let (x, _, _) = self.group.fold(self.frame.p);
        crate::hyperbolic::distance_to_mirror(x, self.group.normals[2])
    }
}

impl Engine for Hyperbolic {
    fn scene(&self) -> SceneId {
        SceneId::HyperbolicLabyrinth
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        let r = c.curvature_radius.clamp(0.5, 8.0);
        let dt = vs.dt;
        let substeps = vs.substeps.max(1);
        for _ in 0..substeps {
            let h = dt / substeps as f64;
            // Travel: metric speed (units/s) along the forward geodesic; the
            // unit-hyperboloid arc is the metric distance divided by R.
            let metric = h * (0.55 * c.travel + 0.05 * c.motion * c.travel.signum());
            self.frame.advance(metric / r);
            self.turn_phase = (self.turn_phase + h * 0.07 * c.motion).rem_euclid(TAU);
            self.frame.turn(h * (0.08 * c.motion * self.turn_phase.sin() + 0.3 * c.view_roll));
        }
        if -lorentz(self.frame.p, crate::hyperbolic::ORIGIN) > RECENTER_COSH {
            self.parity ^= self.frame.recenter(&self.group);
            self.recentres += 1;
        }
        // Rise over walls the camera would pass through (no collisions).
        let d = self.wall_distance() * r;
        let near = 1.0 - ((d - 0.12) / 0.35).clamp(0.0, 1.0);
        let target = 0.32 + 0.8 * near * near * (3.0 - 2.0 * near);
        let a = 1.0 - (-dt / 0.4).exp();
        self.height += a * (target - self.height);
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let f = &self.frame;
        // Look direction offsets: yaw turns the frame, pitch tilts the view.
        let (sy, cy) = vs.view[0].sin_cos();
        let fwd = crate::hyperbolic::add(crate::hyperbolic::scale(f.fwd, cy), crate::hyperbolic::scale(f.right, sy));
        let right = crate::hyperbolic::add(crate::hyperbolic::scale(f.right, cy), crate::hyperbolic::scale(f.fwd, -sy));
        let col = |v: [f64; 3]| [v[0] as f32, v[1] as f32, v[2] as f32, 0.0];
        u.cam = [col(f.p), col(fwd), col(right), [0.0, 1.0, 0.0, 0.0]];
        u.cam_pos = [0.0, (self.height * WALL_HEIGHT) as f32, (vs.view[1] + 0.05) as f32, self.parity as f32];
        for (i, n) in self.group.normals.iter().enumerate() {
            u.extra[i] = [n[0] as f32, n[1] as f32, n[2] as f32, 0.0];
        }
        let thickness = 0.02 + 0.06 * c.symmetry;
        let r = c.curvature_radius.clamp(0.5, 8.0);
        // The doorway spans a fraction of the half edge (from the edge
        // midpoint toward the vertex), leaving pillars at the vertices.
        let v = self.group.vertices();
        let half_edge = crate::hyperbolic::distance(v[1], v[2]) * r;
        let arch = half_edge * (0.35 + 0.45 * c.deformation);
        let height = WALL_HEIGHT * c.scale.clamp(0.25, 8.0).powf(0.35);
        u.extra[3] = [r as f32, thickness as f32, arch as f32, height as f32];
        u.extra[4] = [limits.max_steps as f32, (0.5 + 0.5 * c.detail) as f32, c.density as f32, self.variant as f32];
        u.extra[5] = [v[2][0] as f32, v[2][1] as f32, v[2][2] as f32, 0.0];
    }
}
