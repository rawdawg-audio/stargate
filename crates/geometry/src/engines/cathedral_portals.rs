//! Engine 8 — Impossible Cathedral (`shaders/portals.wgsl`, CPU reference
//! `crate::portals`): a bounded portal graph. Rays march through one
//! Euclidean chart and cross at most six portals, each a rigid transform;
//! the closed loop composes to a non-identity isometry (a vertical shift
//! for the ascending loop, a half turn for "two right turns"). The camera
//! walks the loop; wrapping its path parameter is exactly the portal.
//!
//! 0.2: a third variant, "Monumental cross halls", whose doorway rolls the
//! nave a quarter turn: the camera's whole pose (up included) is carried
//! through it. The camera glances across the courtyard and up the halls,
//! banks gently through turns (comfort halves it), and audio energy surges
//! its walk (integrated). Materials — stained glass, tracery, light
//! shafts, pulses along the colonnades — are artistic and never change the
//! portal graph or the distance function's guarantees.

use super::{set_camera, Engine, QualityLimits, SeedRng};
use crate::math::{cross, norm3, M4};
use crate::portals::{camera_frame, portals, rise, sides, HALL_EYE};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;

/// Steps per stair flight for the detail control (8 … 20).
pub fn steps_per_flight(detail: f64) -> u32 {
    (8.0 + 12.0 * detail.clamp(0.0, 1.0)).round() as u32
}

#[derive(Clone, Debug)]
pub struct ImpossibleCathedral {
    variant: usize,
    tau: f64,
    bob: f64,
    glance: f64,
}

impl ImpossibleCathedral {
    pub fn new(variant: usize, seed: u32) -> ImpossibleCathedral {
        // Start just before the doorway, facing it: through the door the next
        // flight continues upwards from the top landing (variant 0), or the
        // corridor just left continues straight ahead while it runs the other
        // way across the courtyard (variant 1).
        let mut rng = SeedRng::new(seed, 8);
        let tau = match variant {
            0 => rng.range(4.02, 4.06),
            1 => rng.range(2.84, 2.94),
            // Two thirds down the nave, the rolled hall already visible
            // through the doorway ahead.
            _ => rng.range(0.55, 0.65),
        };
        ImpossibleCathedral { variant, tau, bob: 0.0, glance: rng.range(0.0, std::f64::consts::TAU) }
    }

    pub fn tau(&self) -> f64 {
        self.tau
    }
}

impl Engine for ImpossibleCathedral {
    fn scene(&self) -> SceneId {
        SceneId::ImpossibleCathedral
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        // Path parameter in sides per second (a side is 2S = 14 units; a
        // lap of the cross halls is 28). Audio energy surges the walk in
        // its own direction.
        let per_unit = if self.variant == 2 { 0.05 } else { 0.1 };
        let surge = 1.5 * vs.audio_speed * if c.travel < 0.0 { -1.0 } else { 1.0 };
        self.tau = (self.tau + vs.dt * per_unit * (c.travel + surge)).rem_euclid(sides(self.variant));
        self.bob = (self.bob + vs.dt * 1.7 * c.travel.abs()).rem_euclid(std::f64::consts::TAU);
        self.glance = (self.glance + vs.dt * (0.04 + 0.12 * c.motion)).rem_euclid(std::f64::consts::TAU);
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let h = rise(c.deformation);
        let (pos, dir, up0) = camera_frame(self.variant, h, self.tau);
        // Room size: the walker shrinks as the hall grows (eye ≤ 2.3, under
        // the 3.2 doorways the camera itself walks through).
        let room = c.scale.clamp(0.25, 8.0).powf(0.25).clamp(0.75, 1.6);
        let eye_h = if self.variant == 2 { HALL_EYE } else { 1.7 / room };
        let lift = eye_h + 0.03 * self.bob.sin();
        let eye = [pos[0] + up0[0] * lift, pos[1] + up0[1] * lift, pos[2] + up0[2] * lift];
        // Look along the path, glancing across the courtyard / up the hall
        // (comfort narrows it), plus the user offsets; bank into the turns.
        let comfort = if vs.comfort { 0.5 } else { 1.0 };
        let yaw = vs.view[0] + comfort * 0.35 * self.glance.sin() * self.glance.sin() * if self.variant == 2 { 0.6 } else { -1.0 };
        let pitch = 0.12 + vs.view[1] + comfort * 0.12 * (1.3 * self.glance).sin();
        let side = norm3(cross(dir, up0));
        let (sy, cy) = yaw.sin_cos();
        let f0 = norm3([dir[0] * cy + side[0] * sy, dir[1] * cy + side[1] * sy, dir[2] * cy + side[2] * sy]);
        let (sp, cp) = pitch.sin_cos();
        let fwd = norm3([f0[0] * cp + up0[0] * sp, f0[1] * cp + up0[1] * sp, f0[2] * cp + up0[2] * sp]);
        let right = norm3(cross(fwd, up0));
        let up = cross(right, fwd);
        // Banking: proportional to how fast the heading turns at this point.
        let (_, ahead, _) = camera_frame(self.variant, h, self.tau + 0.02);
        let turn = cross(dir, ahead);
        let bank = comfort * 2.5 * (turn[0] * up0[0] + turn[1] * up0[1] + turn[2] * up0[2]).clamp(-0.2, 0.2);
        let roll = 0.15 * c.view_roll + bank;
        let (sr, cr) = roll.sin_cos();
        let r2 = [right[0] * cr + up[0] * sr, right[1] * cr + up[1] * sr, right[2] * cr + up[2] * sr];
        let u2 = [up[0] * cr - right[0] * sr, up[1] * cr - right[1] * sr, up[2] * cr - right[2] * sr];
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
        u.phases[2] = 0.035;
    }
}
