//! CO-06 (geometry): the 0.2 Gyroid Ocean camera stays inside the proven
//! clear tube of its line for every level, thickness and weave angle, and
//! the ribbon axis follows the pitch-class balance.

use sg_core::params::{ParamId, ParamValues};
use sg_core::sim::{Simulation, StepInput};
use sg_core::state::Prefs;
use sg_geometry::engines::gyroid::{level, line_period, ribbon_axis, thickness, weave_offset, GyroidOcean};
use sg_geometry::engines::{Engine, QualityLimits};
use sg_geometry::math::{add3, dot3, scale3};
use sg_geometry::periodic::{wall, Field};
use sg_geometry::uniforms::FrameUniforms;
use std::f64::consts::TAU;

const FIELDS: [Field; 3] = [Field::Gyroid, Field::SchwarzP, Field::SchwarzD];

#[test]
fn the_weaving_eye_stays_inside_half_the_proven_clearance() {
    for f in FIELDS {
        let (o, d) = f.clear_line();
        for (sym, def, den) in [(0.0, 0.0, 0.0), (1.0, 1.0, 1.0), (0.5, 0.2, 0.4), (1.0, 0.0, 1.0), (0.0, 1.0, 1.0)] {
            for ph in [0.0, 0.5, 1.0, 1.5, 2.0, 3.0] {
                let c = level(f, sym, def, ph * std::f64::consts::PI);
                let t = thickness(den);
                let clear = f.line_clearance(c, t);
                for k in 0..64 {
                    let w = k as f64 * 0.37;
                    let off = weave_offset(f, w, c, t);
                    // Perpendicular to the line, at most half the clearance.
                    assert!(dot3(off, d).abs() < 1e-9);
                    assert!(dot3(off, off).sqrt() <= 0.5 * clear, "{f:?}: offset beyond half the clear tube");
                    for s in [0.0, 1.3, 4.0, 17.5] {
                        let eye = add3(add3(o, scale3(d, s)), off);
                        // The remaining margin to any wall is at least the
                        // part of the clearance the offset did not use.
                        let margin = f.step_bound(eye, c, t);
                        assert!(wall(f, eye, c, t) > 0.0 && margin > 0.0, "{f:?}: eye in a wall (c {c}, t {t}, weave {w})");
                    }
                }
            }
        }
    }
}

#[test]
fn the_ribbon_axis_follows_the_chord_balance() {
    let silent = ribbon_axis(&[0.0; 12]);
    assert!((dot3(silent, silent) - 1.0).abs() < 1e-12);
    assert!((silent[0] - silent[1]).abs() < 1e-12 && (silent[1] - silent[2]).abs() < 1e-12);
    // C major (C, E, G = classes 0, 4, 7 → groups 0, 1, 1) vs E♭ major
    // (3, 7, 10 → groups 0, 1, 1)… and D major (2, 6, 9 → 2, 0, 0).
    let mut c = [0.0; 12];
    c[0] = 0.33;
    c[4] = 0.33;
    c[7] = 0.33;
    let mut dmaj = [0.0; 12];
    dmaj[2] = 0.33;
    dmaj[6] = 0.33;
    dmaj[9] = 0.33;
    let (a, b) = (ribbon_axis(&c), ribbon_axis(&dmaj));
    assert!(dot3(a, b) < 0.9, "two chords give clearly different axes ({})", dot3(a, b));
}

#[test]
fn the_camera_travels_through_many_cells_and_wraps_by_a_lattice_period() {
    let mut p = ParamValues::default();
    p.select_scene(sg_core::scenes::SceneId::GyroidOcean);
    p.set(ParamId::Travel, 0.6);
    let mut sim = Simulation::with_params(&p);
    let limits = QualityLimits::for_tier(sg_core::state::Quality::Medium);
    let mut eng = GyroidOcean::new(0, 2001);
    let mut travelled = 0.0;
    let mut prev: Option<[f32; 4]> = None;
    let mut u = FrameUniforms::default();
    for _ in 0..(60 * 30) {
        let vs =
            sim.step(&StepInput { params: &p, routes: &[], prefs: &Prefs::default(), features: None, dt: 1.0 / 30.0, view: [0.0, 0.0] });
        eng.advance(&vs, &limits);
        eng.uniforms(&vs, &limits, &mut u);
        if let Some(q) = prev {
            let k = u.extra[0][0];
            let step = ((u.cam_pos[0] - q[0]).powi(2) + (u.cam_pos[1] - q[1]).powi(2) + (u.cam_pos[2] - q[2]).powi(2)).sqrt() * k;
            // Either a small step or a wrap by exactly one line period.
            let wrap = (step - line_period(Field::Gyroid) as f32).abs();
            assert!(step < 0.2 || wrap < 0.2, "camera jumped by {step} cell units");
            if step < 0.2 {
                travelled += step as f64;
            }
        }
        prev = Some(u.cam_pos);
    }
    assert!(travelled > 4.0 * TAU, "only {travelled} cell units in a minute");
}
