//! CO-09 (geometry): Kaleidoscopic Infinity's fields are exactly D_N
//! invariant (rotations by 2π/N, reflections — in the log-spiral twisted
//! coordinates when the twist is not 0), finite at the centre and
//! everywhere; N stays in 3 … 24, follows the control with hysteresis,
//! steps on musical changes and changes only through a bounded fade.

use sg_core::params::{ParamId, ParamValues};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput};
use sg_geometry::engines::kaleidoscope::Kaleidoscope;
use sg_geometry::engines::{Engine, QualityLimits};
use sg_geometry::kaleido::{field, Params, MAX_N, MIN_N};
use std::f64::consts::{PI, TAU};

fn polar(r: f64, th: f64) -> [f64; 2] {
    [r * th.cos(), r * th.sin()]
}

#[test]
fn every_variant_is_invariant_under_the_dihedral_group() {
    let mut checked = 0;
    for variant in 0..3 {
        for n in [3u32, 5, 8, 12, 24] {
            for twist in [0.0, 0.35, -0.6] {
                let k = Params { n, layers: 6, twist, density: 0.45, travel: 1.37, c: [0.36, 0.42] };
                for i in 0..400 {
                    let r = 0.03 + 1.8 * ((i * 37) % 400) as f64 / 400.0;
                    let th = -PI + TAU * ((i * 91) % 400) as f64 / 400.0;
                    let f0 = field(variant, polar(r, th), &k);
                    assert!(f0.is_finite());
                    // Rotation by 2π/N.
                    let f1 = field(variant, polar(r, th + TAU / n as f64), &k);
                    assert!((f0 - f1).abs() < 1e-6, "v{variant} N{n} twist {twist}: rotation changed {f0} → {f1}");
                    // Reflection in the twisted coordinates: θ' = θ − t·ρ ↦ −θ'.
                    let rho = r.ln();
                    let th_ref = 2.0 * twist * rho - th;
                    let f2 = field(variant, polar(r, th_ref), &k);
                    assert!((f0 - f2).abs() < 1e-6, "v{variant} N{n} twist {twist}: reflection changed {f0} → {f2}");
                    checked += 1;
                }
            }
        }
    }
    println!("{checked} points checked under rotation and reflection");
}

#[test]
fn the_centre_is_finite_and_patterns_differ_between_orders() {
    let k = Params { n: 6, layers: 4, twist: 0.0, density: 0.5, travel: 0.0, c: [0.3, 0.5] };
    for v in 0..3 {
        for r in [0.0, 1e-9, 1e-4, 0.01] {
            assert!(field(v, [r, 0.0], &k).is_finite());
        }
        // A different N is a different pattern (the control does something).
        let k2 = Params { n: 9, ..k };
        let diff: f64 =
            (0..200).map(|i| (field(v, polar(0.5, i as f64 * 0.031), &k) - field(v, polar(0.5, i as f64 * 0.031), &k2)).abs()).sum();
        assert!(diff > 1.0, "variant {v}: N barely matters");
    }
}

fn run(symmetry: &[f64], change_every: Option<usize>) -> Vec<(u32, u32, f64)> {
    let mut p = ParamValues::default();
    p.select_scene(SceneId::KaleidoscopicInfinity);
    p.set(ParamId::AudioAmount, 100.0);
    let mut sim = Simulation::with_params(&p);
    let mut e = Kaleidoscope::new(0, 1);
    let lim = QualityLimits::for_tier(sg_core::state::Quality::Medium);
    let mut out = Vec::new();
    for (i, s) in symmetry.iter().enumerate() {
        p.set(ParamId::Symmetry, s * 100.0);
        let mut vs =
            sim.step(&StepInput { params: &p, routes: &[], prefs: &Default::default(), features: None, dt: 1.0 / 30.0, view: [0.0; 2] });
        if let Some(k) = change_every {
            // A musical-change envelope rising every k frames.
            vs.direct.change = if i % k < 3 { 1.0 - (i % k) as f64 * 0.1 } else { 0.0 };
        }
        e.advance(&vs, &lim);
        out.push(e.symmetry());
    }
    out
}

#[test]
fn n_is_bounded_has_hysteresis_and_changes_only_by_bounded_fades() {
    // The control hovering around a boundary does not flicker N.
    let n_hover = (10.5 - MIN_N as f64) / (MAX_N - MIN_N) as f64;
    let wobble: Vec<f64> = (0..600).map(|i| n_hover + 0.01 * (i as f64 * 0.7).sin()).collect();
    let hist = run(&wobble, None);
    let changes = hist.windows(2).filter(|w| w[0].1 != w[1].1).count();
    assert!(changes <= 1, "N flickered {changes} times while the control hovered");
    // A sweep visits the whole range, never leaves it, and every fade ends
    // within 1.6 s (the comfort duration; 0.8 s without comfort).
    let sweep: Vec<f64> = (0..1800).map(|i| (i as f64 / 1800.0 * TAU).sin() * 0.5 + 0.5).collect();
    let hist = run(&sweep, None);
    let mut fading = 0;
    for (a, b, f) in &hist {
        assert!((MIN_N..=MAX_N).contains(a) && (MIN_N..=MAX_N).contains(b));
        if *f < 1.0 {
            fading += 1;
            assert!(fading <= 49, "a fade lasted more than 1.6 s");
        } else {
            fading = 0;
        }
    }
    let seen: std::collections::HashSet<u32> = hist.iter().map(|h| h.1).collect();
    assert!(seen.contains(&MIN_N) && seen.contains(&MAX_N), "the sweep did not reach both ends: {seen:?}");
    // Musical changes step N at a fixed control.
    let fixed = vec![0.4; 900];
    let hist = run(&fixed, Some(120));
    let distinct: std::collections::HashSet<u32> = hist.iter().map(|h| h.1).collect();
    assert!(distinct.len() >= 3, "musical changes did not step N: {distinct:?}");
}
