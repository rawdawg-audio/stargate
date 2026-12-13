//! Engine 8 — Paradox (`shaders/paradox.wgsl`, CPU reference
//! `crate::portals`): impossible architecture floating in a void. One
//! Euclidean chart glued to itself by rigid portals (rays cross at most six;
//! each loop composes to a non-identity isometry), and — in the recursive
//! variant — a similarity under which the bounded recursive geometry is
//! self-similar. The camera walks the circuits, pulls back to reveal them
//! from outside, laps the gravity frame with its up-vector transported, or
//! spirals through the recursion and is re-expressed by the similarity.
//!
//! Formerly "Impossible Cathedral" (owner request, 2026-12-12): engine ID 8
//! and variant indices 0 (ascending loop → Eternal Ascent) and 1 (two right
//! turns → Spatial Contradiction) keep their portal mathematics.

use super::{set_camera, Engine, QualityLimits, SeedRng};
use crate::math::{add3, cross, dot3, norm3, scale3, sub3, M4, V3};
use crate::portals::{camera_frame, portals, rec_camera, rise, sides, HALL_A, HALL_EYE, S, TRIBAR_A};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::TAU;

/// Steps per flight for the detail control (8 … 20).
pub fn steps_per_flight(detail: f64) -> u32 {
    (8.0 + 12.0 * detail.clamp(0.0, 1.0)).round() as u32
}

/// Recursion depth (levels drawn beyond the camera) for the detail
/// control: 1.8 … 3.6.
pub fn recursion_depth(detail: f64) -> f64 {
    1.8 + 1.8 * detail.clamp(0.0, 1.0)
}

/// Pull-back weight 0…1 along the path parameter: a smooth bump in the
/// middle of each circuit (never near a doorway, so the walk crosses every
/// doorway at weight 0 and the portal stays exact).
pub fn pull_back(variant: usize, tau: f64) -> f64 {
    if variant > 2 {
        return 0.0;
    }
    // The middle of every side (variants 0, 1) or every lap (variant 2);
    // the doorways are at whole values of tau.
    let x = ((tau.rem_euclid(1.0) - 0.5) / 0.3).abs();
    if x >= 1.0 {
        0.0
    } else {
        let s = 1.0 - x;
        s * s * (3.0 - 2.0 * s)
    }
}

/// The eye, the direction it looks and its up, for a path parameter (no
/// user view offsets; `room` scales the walker on the circuits).
pub fn eye_pose(variant: usize, h: f64, tau: f64, room: f64) -> (V3, V3, V3) {
    let (pos, dir, up) = camera_frame(variant, h, tau);
    let w = pull_back(variant, tau);
    match variant {
        3 => (pos, dir, up),
        2 => {
            // Walk the face, or glide to the frame's axis to see all four
            // gravities at once.
            let walk = add3(pos, scale3(up, HALL_EYE));
            let axis = [pos[0], 0.0, 0.0];
            (add3(scale3(walk, 1.0 - w), scale3(axis, w)), dir, up)
        }
        _ => {
            let walk = add3(pos, scale3(up, 1.7 / room));
            // Out of the circuit (away from its centre) and up, looking back
            // at it (variant 0) or along the tribar's line (variant 1).
            let out = norm3([pos[0], 0.0, pos[2]]);
            let eye = add3(walk, scale3(add3(scale3(out, 5.5), [0.0, 3.5, 0.0]), w));
            let target = if variant == 0 {
                [0.0, h * 0.5, 0.0]
            } else {
                // The tribar's alignment line passes through the pull-back
                // peak: there its far end hides behind its corner.
                TRIBAR_A
            };
            let look = norm3(add3(scale3(dir, 1.0 - w), scale3(norm3(sub3(target, eye)), w)));
            (eye, look, up)
        }
    }
}

#[derive(Clone, Debug)]
pub struct Paradox {
    variant: usize,
    tau: f64,
    bob: f64,
    glance: f64,
    /// Cluster configuration: current phase and target (quarter turns).
    config: f64,
    config_target: f64,
    last_change: f64,
}

impl Paradox {
    pub fn new(variant: usize, seed: u32) -> Paradox {
        let variant = variant.min(3);
        let mut rng = SeedRng::new(seed, 8);
        let tau = match variant {
            0 => rng.range(4.02, 4.06),
            1 => rng.range(2.84, 2.94),
            2 => rng.range(0.55, 0.65),
            _ => rng.range(0.0, 1.0),
        };
        Paradox { variant, tau, bob: 0.0, glance: rng.range(0.0, TAU), config: 0.0, config_target: 0.0, last_change: 0.0 }
    }

    pub fn tau(&self) -> f64 {
        self.tau
    }

    pub fn config(&self) -> f64 {
        self.config
    }
}

impl Engine for Paradox {
    fn scene(&self) -> SceneId {
        SceneId::Paradox
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        // Path parameter: a side is 2S = 14 units (variants 0, 1), a lap of
        // the frame 28, a level of the recursion.
        let per_unit = match self.variant {
            0 | 1 => 0.22,
            2 => 0.11,
            _ => 0.3,
        };
        let surge = 1.5 * vs.audio_speed * super::travel_sign(c.travel);
        self.tau = (self.tau + vs.dt * per_unit * (c.travel + surge)).rem_euclid(sides(self.variant));
        self.bob = (self.bob + vs.dt * 1.7 * c.travel.abs()).rem_euclid(TAU);
        self.glance = (self.glance + vs.dt * (0.04 + 0.12 * c.motion)).rem_euclid(TAU);
        // A musical change (rising edge of its envelope) turns the clusters
        // a quarter turn to the next compatible configuration, smoothly;
        // the drone's slow evolution keeps them drifting.
        let ch = vs.direct.change;
        if ch > self.last_change + 0.3 {
            self.config_target += 1.0;
        }
        self.last_change = ch;
        self.config_target += vs.dt * 0.05 * vs.direct.evolution;
        let tau_c = if vs.comfort { 1.2 } else { 0.6 };
        self.config += (self.config_target - self.config) * (1.0 - (-vs.dt / tau_c).exp());
        if self.config > 400.0 && self.config_target > 400.0 {
            self.config -= 400.0;
            self.config_target -= 400.0;
        }
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let h = rise(c.deformation);
        // Room size: the walker shrinks as the space grows.
        let room = c.scale.clamp(0.25, 8.0).powf(0.25).clamp(0.75, 1.6);
        let (mut eye, dir, up0) = eye_pose(self.variant, h, self.tau, room);
        if self.variant <= 1 {
            eye = add3(eye, scale3(up0, 0.03 * self.bob.sin()));
        }
        // Glances (comfort narrows them), the user's offsets, and banking
        // proportional to how fast the heading turns.
        let comfort = if vs.comfort { 0.5 } else { 1.0 };
        let yaw = vs.view[0] + comfort * 0.3 * (self.glance).sin() * (0.6 * self.glance).cos();
        let pitch = 0.08 + vs.view[1] + comfort * 0.12 * (1.3 * self.glance).sin();
        let side = norm3(cross(dir, up0));
        let up_ortho = norm3(cross(side, dir));
        let (sy, cy) = yaw.sin_cos();
        let f0 = norm3(add3(scale3(dir, cy), scale3(side, sy)));
        let (sp, cp) = pitch.sin_cos();
        let fwd = norm3(add3(scale3(f0, cp), scale3(up_ortho, sp)));
        let right = norm3(cross(fwd, up0));
        let up = cross(right, fwd);
        // The heading a little ahead. The recursion's spiral is self-similar:
        // look ahead with the unwrapped similarity, in the current
        // expression (wrapping λ there would turn `ahead` by the twist just
        // before each re-expression and jerk the bank).
        let (_, ahead, _) = if self.variant == 3 {
            rec_camera(self.tau.rem_euclid(1.0) + 0.02)
        } else {
            camera_frame(self.variant, h, self.tau + 0.02)
        };
        let turn = cross(dir, ahead);
        let bank = comfort * 2.5 * dot3(turn, up0).clamp(-0.2, 0.2);
        let roll = 0.15 * c.view_roll + if self.variant == 1 && dot3(ahead, dir) < 0.0 { 0.0 } else { bank };
        let (sr, cr) = roll.sin_cos();
        let r2 = add3(scale3(right, cr), scale3(up, sr));
        let u2 = sub3(scale3(up, cr), scale3(right, sr));
        let frame: M4 = [[r2[0], r2[1], r2[2], 0.0], [u2[0], u2[1], u2[2], 0.0], [fwd[0], fwd[1], fwd[2], 0.0], [0.0, 0.0, 0.0, 1.0]];
        set_camera(u, eye, &frame);
        for (k, p) in portals(self.variant, h).iter().enumerate() {
            let b = k * 6;
            u.extra[b] = [p.center[0] as f32, p.center[1] as f32, p.center[2] as f32, p.half_u as f32];
            u.extra[b + 1] = [p.normal[0] as f32, p.normal[1] as f32, p.normal[2] as f32, p.half_v as f32];
            u.extra[b + 2] = [p.u[0] as f32, p.u[1] as f32, p.u[2] as f32, 0.0];
            for col in 0..3 {
                u.extra[b + 3 + col] = [p.to.r[col][0] as f32, p.to.r[col][1] as f32, p.to.r[col][2] as f32, p.to.t[col] as f32];
            }
        }
        u.extra[12] = [steps_per_flight(c.detail) as f32, (1.4 + 2.2 * (1.0 - c.symmetry)) as f32, room as f32, c.density as f32];
        u.extra[13] = [h as f32, up0[0] as f32, up0[1] as f32, up0[2] as f32];
        let lambda = if self.variant == 3 { self.tau.rem_euclid(1.0) } else { 0.0 };
        u.extra[14] = [self.config as f32, lambda as f32, pull_back(self.variant, self.tau) as f32, recursion_depth(c.detail) as f32];
        u.phases[2] = 0.035;
        let _ = (HALL_A, S, rec_camera(0.0));
    }
}
