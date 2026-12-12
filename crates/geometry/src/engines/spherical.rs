//! Engine 5 — Spherical Continuum (`shaders/spherical.wgsl`, CPU reference
//! `crate::spherical`): the 3-sphere of radius R (K = +1/R²). Rays are
//! great circles `cos(s/R)·p + sin(s/R)·d` that return after 2πR, so the
//! far side of the universe reappears behind the near objects. Objects are
//! exact geodesic tubes around Hopf fibres, balls at the 120 vertices of the
//! 600-cell, or a shell around the Clifford torus. The camera travels along
//! a great circle; Dimension Rotation turns the whole scene by an isoclinic
//! rotation of SO(4) (left multiplication by a unit quaternion).

use super::{Engine, QualityLimits, SeedRng};
use crate::math::{dot4, mul_mm, mul_mv, plane_rotation, to_f32_m4, M4, V4};
use crate::spherical::{distance_to_circle, distance_to_clifford, hopf_fibre, Frame4};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use std::f64::consts::PI;
use std::f64::consts::TAU;

/// Isoclinic rotation by `a` (left multiplication by cos a + sin a·i):
/// rotates the (x0,x1) and (x2,x3) planes by the same angle.
pub fn isoclinic(a: f64) -> M4 {
    mul_mm(&plane_rotation(0, 1, a), &plane_rotation(2, 3, a))
}

#[derive(Clone, Debug)]
pub struct Spherical {
    variant: usize,
    frame: Frame4,
    spin: f64,
    turn_phase: f64,
}

/// Fibre layout of the Hopf variant for a symmetry value (shared with the
/// kernel through the uniforms).
pub fn fibre_layout(symmetry: f64) -> (u32, u32) {
    (2 + (symmetry * 3.0).round() as u32, 4 + (symmetry * 4.0).round() as u32)
}

/// Angular distance from `x` (already rotated into scene coordinates) to
/// the nearest object of `variant` — the CPU twin of the kernel's `sdf`.
pub fn nearest(variant: usize, x: V4, symmetry: f64) -> f64 {
    match variant {
        0 => {
            let (rings, per) = fibre_layout(symmetry);
            let mut best = f64::INFINITY;
            for i in 0..rings {
                for j in 0..per {
                    let eta = PI * (i as f64 + 0.5) / rings as f64;
                    let xi = 2.0 * PI * j as f64 / per as f64 + 0.37 * i as f64;
                    let (a, b) = hopf_fibre(eta, xi);
                    best = best.min(distance_to_circle(x, a, b));
                }
            }
            best
        }
        1 => crate::polytopes::vertices600().iter().map(|v| dot4(x, *v).clamp(-1.0, 1.0).acos()).fold(f64::INFINITY, f64::min),
        _ => distance_to_clifford(x),
    }
}

impl Spherical {
    pub fn new(variant: usize, seed: u32) -> Spherical {
        let mut rng = SeedRng::new(seed, 5);
        let mut frame = Frame4::identity();
        // Start between objects, heading in a seeded direction.
        frame.rotate(0, 2, rng.range(0.2, 0.6));
        frame.rotate(0, 3, rng.range(0.1, 0.5));
        frame.rotate(1, 2, rng.range(0.0, TAU));
        frame.repair();
        Spherical { variant, frame, spin: rng.range(0.0, TAU), turn_phase: rng.range(0.0, TAU) }
    }

    pub fn frame(&self) -> &Frame4 {
        &self.frame
    }
}

impl Engine for Spherical {
    fn scene(&self) -> SceneId {
        SceneId::SphericalContinuum
    }

    fn advance(&mut self, vs: &VisualState, _limits: &QualityLimits) {
        let c = &vs.controls;
        let r = c.curvature_radius.clamp(0.5, 8.0);
        let dt = vs.dt;
        // Metric speed along the great circle; the angle is distance / R.
        self.frame.advance(dt * (0.45 * c.travel + 0.04 * c.motion * c.travel.signum()) / r);
        self.turn_phase = (self.turn_phase + dt * 0.05 * c.motion).rem_euclid(TAU);
        self.frame.rotate(1, 2, dt * (0.06 * c.motion * self.turn_phase.sin() + 0.3 * c.view_roll));
        self.frame.repair();
        self.spin = (self.spin + dt * 0.25 * c.dim_rotation).rem_euclid(TAU);
    }

    fn uniforms(&self, vs: &VisualState, limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let mut f = self.frame;
        f.rotate(1, 2, vs.view[0]);
        f.rotate(1, 3, vs.view[1]);
        u.cam = to_f32_m4(&f.0);
        u.aux = to_f32_m4(&isoclinic(self.spin));
        let r = c.curvature_radius.clamp(0.5, 8.0);
        let radius = 0.05 + 0.07 * c.scale.clamp(0.25, 8.0).powf(0.3);
        // Never let an object swallow the camera: cap the radius at 45 % of
        // the exact clearance (CPU twin of the kernel's distance).
        let rot = isoclinic(self.spin);
        let clearance = nearest(self.variant, mul_mv(&rot, f.p()), c.symmetry) * r;
        let radius = radius.min(0.45 * clearance).max(0.005);
        u.extra[0] = [r as f32, radius as f32, c.density as f32, limits.max_steps as f32];
        let (rings, per_ring) = fibre_layout(c.symmetry);
        u.extra[1] = [rings as f32, per_ring as f32, c.deformation as f32, (0.5 + 0.5 * c.detail) as f32];
        let _ = self.variant;
    }
}
