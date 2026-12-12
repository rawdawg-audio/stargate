//! Engine 4 — Hyperbolic Labyrinth (`shaders/hyperbolic.wgsl`, CPU
//! reference `crate::hyperbolic`): H²×R with H² on the hyperboloid, tiled by
//! a hyperbolic triangle reflection group. Walls are the images of the
//! group's third mirror extruded along R as arches of fixed *absolute*
//! height and thickness, so the curvature radius R (K = −1/R² on the H²
//! factor only) changes the geometry, not just the zoom. The camera moves
//! along H² geodesics with parallel transport and is recentred by group
//! reflections (the tiling is invariant, so the view does not jump).

use super::{Engine, QualityLimits, SeedRng};
use crate::hyperbolic::{lorentz, Frame, TriangleGroup, GROUPS, L3};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// Height of the walls' tops above the floor (absolute units).
pub const WALL_HEIGHT: f64 = 1.4;
/// Cells with a smaller inradius (absolute units) are seen from just above
/// the walls (at R = 1 every group's rooms are 0.55–0.76 across; a walker
/// would face a wall), larger ones from inside.
pub const FLY_BELOW_INRADIUS: f64 = 1.5;
/// Recentre when the camera is this far (cosh of the distance) from the origin.
pub const RECENTER_COSH: f64 = 2.5;

/// The walls' shape for a set of controls (the kernel's uniforms carry
/// exactly these values).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walls {
    pub normals: [L3; 3],
    /// Curvature radius R.
    pub r: f64,
    /// Half thickness, arch half width and height (absolute units).
    pub thick: f64,
    pub arch: f64,
    pub height: f64,
    /// The cell vertex the arches are measured from (edge midpoint side).
    pub vertex: L3,
}

impl Walls {
    pub fn new(group: &TriangleGroup, c: &sg_core::sim::Controls) -> Walls {
        let r = c.curvature_radius.clamp(0.5, 8.0);
        let v = group.vertices();
        // The doorway spans a fraction of the half edge (from the edge
        // midpoint toward the vertex), leaving pillars at the vertices.
        let half_edge = crate::hyperbolic::distance(v[1], v[2]) * r;
        Walls {
            normals: group.normals,
            r,
            thick: 0.02 + 0.06 * c.symmetry,
            arch: half_edge * (0.35 + 0.45 * c.deformation),
            height: WALL_HEIGHT * c.scale.clamp(0.25, 8.0).powf(0.35),
            vertex: v[2],
        }
    }

    /// CPU twin of the kernel's `scene_de`: the distance from the point
    /// `x` (unit hyperboloid) at height `h` to the walls and floor, zero
    /// inside a wall.
    pub fn distance(&self, x: L3, h: f64) -> f64 {
        use crate::hyperbolic::{add, reproject, scale};
        let n = self.normals;
        let mut x = x;
        for _ in 0..64 {
            let mut done = true;
            for k in &n {
                let d = lorentz(x, *k);
                if d < 0.0 {
                    x = add(x, scale(*k, -2.0 * d));
                    done = false;
                }
            }
            if done {
                break;
            }
            x = reproject(x);
        }
        let dw = self.r * lorentz(x, n[2]).abs().asinh();
        let foot = reproject(add(x, scale(n[2], -lorentz(x, n[2]))));
        let along = self.r * (-lorentz(foot, self.vertex)).max(1.0).acosh();
        let k = (along / self.arch.max(1e-3)).clamp(0.0, 1.0);
        let open_top = if along <= self.arch { 0.72 * self.height * (1.0 - k * k).max(0.0).sqrt() } else { 0.0 };
        let dh = (dw - self.thick).max(0.0);
        let dv = if h > self.height {
            h - self.height
        } else if h < open_top {
            open_top - h
        } else {
            0.0
        };
        (dh * dh + dv * dv).sqrt().min(h.max(0.0))
    }
}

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
        Hyperbolic { variant, group, frame, parity, turn_phase: rng.range(0.0, TAU), height: 0.32 * WALL_HEIGHT, recentres: 0 }
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    pub fn group(&self) -> &TriangleGroup {
        &self.group
    }

    /// The cell's inradius in absolute units: the distance from a cell's
    /// centre (the vertex off the wall mirror) to its walls, times R.
    pub fn cell_inradius(&self, r: f64) -> f64 {
        crate::hyperbolic::distance_to_mirror(self.group.vertices()[0], self.group.normals[2]) * r
    }

    /// Whether the camera flies over the walls: rooms smaller than this
    /// cannot hold a walking eye without a wall filling the view.
    pub fn flying(&self, r: f64) -> bool {
        self.cell_inradius(r) < FLY_BELOW_INRADIUS
    }

    /// The eye: a point on the unit hyperboloid and a height (absolute).
    pub fn eye(&self) -> (L3, f64) {
        (self.frame.p, self.height)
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
        // Rise over the walls the camera would pass through, to clear their
        // actual top (the Scale control and its audio route change the wall
        // height); start earlier at higher speed so the rise completes.
        let walls = Walls::new(&self.group, c);
        let d = self.wall_distance() * r - walls.thick;
        let speed = (0.55 * c.travel).abs() + 0.05 * c.motion.abs();
        let near = 1.0 - ((d - 0.06) / (0.3 + 1.2 * speed)).clamp(0.0, 1.0);
        let over = walls.height + 0.2;
        let target = if self.flying(r) {
            // Low flight over the labyrinth: the rooms recede to the horizon.
            walls.height + 0.45
        } else {
            let cruise = (0.32 * WALL_HEIGHT).min(0.45 * walls.height);
            cruise + (over - cruise) * near * near * (3.0 - 2.0 * near)
        };
        let a = 1.0 - (-dt / 0.15).exp();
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
        // Flying: look down into the rooms; walking: level.
        let r = c.curvature_radius.clamp(0.5, 8.0);
        let pitch = if self.flying(r) { -0.42 } else { 0.05 };
        u.cam_pos = [0.0, self.height as f32, (vs.view[1] + pitch) as f32, self.parity as f32];
        for (i, n) in self.group.normals.iter().enumerate() {
            u.extra[i] = [n[0] as f32, n[1] as f32, n[2] as f32, 0.0];
        }
        let w = Walls::new(&self.group, c);
        u.extra[3] = [w.r as f32, w.thick as f32, w.arch as f32, w.height as f32];
        u.extra[4] = [limits.max_steps as f32, (0.5 + 0.5 * c.detail) as f32, c.density as f32, self.variant as f32];
        u.extra[5] = [w.vertex[0] as f32, w.vertex[1] as f32, w.vertex[2] as f32, 0.0];
    }
}
