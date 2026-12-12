//! SG-04: modulation matrix and simulation clock on the production code.

use sg_core::analysis::{Analyzer, FeatureFrame};
use sg_core::modulation::{Curve, Dest, Matrix, Polarity, Route, Source, SourceValues};
use sg_core::offline::{EventTrack, TimedEvent};
use sg_core::params::{ParamId, ParamValues, DESCRIPTORS};
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput, VisualState};
use sg_core::state::Prefs;

fn src(source: Source, v: f64) -> SourceValues {
    let mut s = SourceValues::neutral();
    s.0[source as usize] = v;
    s
}

fn live_frame(rms_db: f32, bands: [f32; 7]) -> FeatureFrame {
    FeatureFrame {
        valid: true,
        idle: false,
        rms_db,
        peak_db: rms_db + 3.0,
        band_db: bands,
        centroid: 0.5,
        sample_rate: 48_000,
        ..FeatureFrame::default()
    }
}

fn step(sim: &mut Simulation, p: &ParamValues, routes: &[Route], f: Option<&FeatureFrame>, dt: f64) -> VisualState {
    sim.step(&StepInput { params: p, routes, prefs: &Prefs::default(), features: f, dt, view: [0.0, 0.0] })
}

#[test]
fn routes_move_destinations_with_the_right_sign() {
    let mut m = Matrix::default();
    let up = [Route::new(Source::Rms, Dest::Density, 0.5, 0.05).curve(Curve::Linear)];
    let lo = m.evaluate(&up, &src(Source::Rms, 0.2), 1.0, 1.0, 1.0, SceneId::SlitGate, 0).get(Dest::Density);
    let hi = m.evaluate(&up, &src(Source::Rms, 0.8), 10.0, 1.0, 1.0, SceneId::SlitGate, 0).get(Dest::Density);
    assert!(hi > lo && hi > 0.0, "positive amount raises the destination ({lo} → {hi})");
    let mut m = Matrix::default();
    let down = [Route::new(Source::Rms, Dest::Density, -0.5, 0.05).curve(Curve::Linear)];
    let v = m.evaluate(&down, &src(Source::Rms, 0.8), 10.0, 1.0, 1.0, SceneId::SlitGate, 0).get(Dest::Density);
    assert!((v + 0.4).abs() < 1e-9, "negative amount lowers it: {v}");
    // Bipolar: midpoint gives zero, extremes give ±amount.
    let mut m = Matrix::default();
    let bi = [Route { polarity: Polarity::Bipolar, ..Route::new(Source::Centroid, Dest::Warmth, 1.0, 0.05).curve(Curve::Linear) }];
    assert!(m.evaluate(&bi, &src(Source::Centroid, 0.5), 10.0, 1.0, 1.0, SceneId::SlitGate, 0).get(Dest::Warmth).abs() < 1e-12);
    assert!((m.evaluate(&bi, &src(Source::Centroid, 1.0), 10.0, 1.0, 1.0, SceneId::SlitGate, 0).get(Dest::Warmth) - 1.0).abs() < 1e-9);
}

#[test]
fn amount_zero_and_master_zero_leave_every_base_value_exact() {
    let mut p = ParamValues::default();
    for d in DESCRIPTORS.iter() {
        // Awkward base values (not representable after a normalized round trip).
        p.set(d.id, d.min + (d.max - d.min) * 0.3141592653589793);
    }
    p.set(ParamId::PauseVisual, 0.0);
    p.set(ParamId::AudioAmount, 100.0);
    let all: Vec<Route> =
        [Dest::Scale, Dest::Curvature, Dest::Travel, Dest::Density, Dest::Detail, Dest::Exposure, Dest::Symmetry, Dest::Deformation]
            .iter()
            .map(|d| Route::new(Source::Rms, *d, 0.0, 0.05))
            .collect();
    let f = live_frame(-6.0, [-6.0; 7]);
    let mut sim = Simulation::with_params(&p);
    let mut vs = step(&mut sim, &p, &all, Some(&f), 0.1);
    for _ in 0..50 {
        vs = step(&mut sim, &p, &all, Some(&f), 0.1);
    }
    let c = vs.controls;
    assert_eq!(c.scale, p.get(ParamId::Scale));
    assert_eq!(c.travel, p.get(ParamId::Travel));
    assert_eq!(c.density, p.get(ParamId::Density) / 100.0);
    assert_eq!(c.exposure_ev, p.get(ParamId::Exposure));
    assert_eq!(c.curvature_radius, p.get(ParamId::CurvatureRadius));
    // Real routes but the master at zero: also exact.
    p.set(ParamId::AudioAmount, 0.0);
    let real: Vec<Route> = all.iter().map(|r| Route { amount: 1.0, ..*r }).collect();
    let mut sim = Simulation::with_params(&p);
    for _ in 0..50 {
        vs = step(&mut sim, &p, &real, Some(&f), 0.1);
    }
    assert_eq!(vs.controls.scale, p.get(ParamId::Scale));
    assert_eq!(vs.controls.detail, p.get(ParamId::Detail) / 100.0);
    assert_eq!(vs.direct.bands, [0.0; 7], "the master also cancels the direct bindings");
}

#[test]
fn contributions_add_then_clamp_in_the_normalized_domain() {
    let mut p = ParamValues::default();
    p.set(ParamId::AudioAmount, 100.0);
    p.set(ParamId::Density, 80.0);
    let routes = [
        Route::new(Source::Rms, Dest::Density, 1.0, 0.05).curve(Curve::Linear),
        Route::new(Source::Peak, Dest::Density, 1.0, 0.05).curve(Curve::Linear),
    ];
    let f = live_frame(-6.0, [-6.0; 7]);
    let mut sim = Simulation::with_params(&p);
    let mut vs = step(&mut sim, &p, &routes, Some(&f), 0.1);
    for _ in 0..100 {
        vs = step(&mut sim, &p, &routes, Some(&f), 0.1);
    }
    assert_eq!(vs.controls.density, 1.0, "clamped at the top of the range");
    let off = sim.offsets().get(Dest::Density);
    assert!(off > 1.0, "the sum is formed before clamping ({off})");
}

#[test]
fn route_step_responses_follow_the_exponential_at_30_and_60_fps() {
    for tau in [1.0, 3.0, 8.0] {
        for fps in [30.0, 60.0] {
            let mut m = Matrix::default();
            let r = [Route::new(Source::Rms, Dest::Density, 1.0, tau).curve(Curve::Linear)];
            // Start at 0, step the source to 1.
            m.evaluate(&r, &src(Source::Rms, 0.0), 1.0 / fps, 1.0, 1.0, SceneId::SlitGate, 0);
            let dt = 1.0 / fps;
            let mut t = 0.0;
            let mut worst: f64 = 0.0;
            for _ in 0..(fps * tau * 4.0) as usize {
                let v = m.evaluate(&r, &src(Source::Rms, 1.0), dt, 1.0, 1.0, SceneId::SlitGate, 0).get(Dest::Density);
                t += dt;
                let expected = 1.0 - (-t / tau).exp();
                worst = worst.max((v - expected).abs());
            }
            assert!(worst < 0.02, "τ {tau} s at {fps} fps deviates {worst} from the exponential");
        }
    }
}

/// The release v0.2.0 smoothing contract (SG-04) is the Legacy profile.
fn legacy() -> ParamValues {
    let mut p = ParamValues::default();
    p.set(ParamId::ResponseProfile, 0.0);
    p
}

#[test]
fn feature_smoothing_uses_attack_and_release_in_seconds_not_frames() {
    // The same simulated second at 30 and 60 fps gives the same value.
    let mut p = legacy();
    p.set(ParamId::Responsiveness, 2.5);
    let loud = live_frame(-6.0, [-6.0; 7]);
    let at = |fps: f64| {
        let mut sim = Simulation::with_params(&p);
        let quiet = live_frame(-60.0, [-60.0; 7]);
        step(&mut sim, &p, &[], Some(&quiet), 0.0);
        for _ in 0..fps as usize {
            step(&mut sim, &p, &[], Some(&loud), 1.0 / fps);
        }
        sim.smoothed_sources().get(Source::Rms)
    };
    let (a, b) = (at(30.0), at(60.0));
    assert!((a - b).abs() < 1e-9, "30 fps {a} vs 60 fps {b}");
    // Attack (0.12·R = 0.3 s) is faster than release (R = 2.5 s).
    let mut sim = Simulation::with_params(&p);
    step(&mut sim, &p, &[], Some(&live_frame(-60.0, [-60.0; 7])), 0.0);
    // One 0.25 s step (the longest step the clock takes) with τ = 0.3 s.
    step(&mut sim, &p, &[], Some(&loud), 0.25);
    let up = sim.smoothed_sources().get(Source::Rms);
    let target = SourceValues::from_frame(&loud, 0.0).get(Source::Rms);
    let start = SourceValues::from_frame(&live_frame(-60.0, [-60.0; 7]), 0.0).get(Source::Rms);
    assert!(((up - start) / (target - start) - (1.0 - (-0.25f64 / 0.3).exp())).abs() < 1e-6, "attack follows τ = 0.12·R");
    // Release from there is slower: 0.25 s with τ = 2.5 s.
    let q = live_frame(-60.0, [-60.0; 7]);
    step(&mut sim, &p, &[], Some(&q), 0.25);
    let down = sim.smoothed_sources().get(Source::Rms);
    assert!(((up - down) / (up - start) - (1.0 - (-0.25f64 / 2.5).exp())).abs() < 1e-6, "release follows τ = R");
}

#[test]
fn silence_fades_the_audio_influence_and_never_amplifies_noise() {
    let mut p = ParamValues::default();
    p.set(ParamId::AudioAmount, 100.0);
    p.set(ParamId::Sensitivity, 24.0);
    let routes = sg_core::presets::default_routes();
    let mut sim = Simulation::with_params(&p);
    let loud = live_frame(-12.0, [-12.0; 7]);
    // Comfort mode (the default) brings the audio in with τ = 1.25 s.
    for _ in 0..150 {
        step(&mut sim, &p, &routes, Some(&loud), 1.0 / 30.0);
    }
    assert!(sim.reactive() > 0.95, "live input drives the scene ({})", sim.reactive());
    // The analyzer's own idle frame for digital silence.
    let mut a = Analyzer::new(48_000);
    let mut idle = FeatureFrame::default();
    a.push(&vec![0.0f32; 48_000], &vec![0.0f32; 48_000], 0, 1, |f| idle = *f);
    assert!(idle.idle);
    let mut prev = sim.reactive();
    for _ in 0..300 {
        let vs = step(&mut sim, &p, &routes, Some(&idle), 1.0 / 30.0);
        assert!(sim.reactive() <= prev + 1e-12, "the reactive gain never jumps up in silence");
        prev = sim.reactive();
        assert!(vs.fade > 0.99, "silence does not fade the picture out");
    }
    // Comfort mode: τ = 2.5 s, so after 10 s e^(−4) ≈ 1.8 % remains.
    assert!(sim.reactive() < 0.02, "after 10 s of silence the audio influence is gone ({})", sim.reactive());
    // A very quiet noise floor (−95 dBFS, still idle) does not wake it, even at +24 dB sensitivity.
    let floor = FeatureFrame { idle: true, ..live_frame(-95.0, [-95.0; 7]) };
    for _ in 0..60 {
        let vs = step(&mut sim, &p, &routes, Some(&floor), 1.0 / 30.0);
        assert!(vs.direct.rms < 0.01);
    }
}

#[test]
fn sensitivity_shifts_only_the_level_features() {
    let f = FeatureFrame { centroid: 0.7, entropy: 0.4, ..live_frame(-30.0, [-30.0; 7]) };
    let a = SourceValues::from_frame(&f, 0.0);
    let b = SourceValues::from_frame(&f, 6.6);
    assert!((b.get(Source::Rms) - a.get(Source::Rms) - 0.1).abs() < 1e-9, "6.6 dB = 0.1 of the 66 dB level range");
    assert!((b.get(Source::Sub) - a.get(Source::Sub) - 0.1).abs() < 1e-9);
    assert_eq!(a.get(Source::Centroid), b.get(Source::Centroid));
    assert_eq!(a.get(Source::Entropy), b.get(Source::Entropy));
}

#[test]
fn unsupported_destinations_contribute_nothing() {
    let mut m = Matrix::default();
    let r = [Route::new(Source::Rms, Dest::Curvature, 1.0, 0.05)];
    let flat = m.evaluate(&r, &src(Source::Rms, 1.0), 10.0, 1.0, 1.0, SceneId::SlitGate, 0).get(Dest::Curvature);
    assert_eq!(flat, 0.0, "Slit Gate has no curvature");
    let curved = m.evaluate(&r, &src(Source::Rms, 1.0), 10.0, 1.0, 1.0, SceneId::HyperbolicLabyrinth, 0).get(Dest::Curvature);
    assert!(curved > 0.9, "the stored route acts again in a curved scene");
}

#[test]
fn host_events_at_the_same_frame_apply_in_order_and_the_simulation_sees_the_last() {
    let mut track = EventTrack::new(vec![
        TimedEvent { sample: 1600, id: ParamId::Exposure, value: 1.0 },
        TimedEvent { sample: 1600, id: ParamId::Exposure, value: -2.0 },
        TimedEvent { sample: 1601, id: ParamId::Exposure, value: 2.5 },
    ]);
    let mut p = ParamValues::default();
    let clock = sg_core::offline::FrameClock::new(48_000, 30);
    track.apply_until(clock.sample_of(1), &mut p);
    assert_eq!(p.get(ParamId::Exposure), -2.0, "frame 1 (sample 1600) sees the last event at 1600, not the one at 1601");
    let mut sim = Simulation::with_params(&p);
    let vs = step(&mut sim, &p, &[], None, 1.0 / 30.0);
    assert_eq!(vs.controls.exposure_ev, -2.0);
}

#[test]
fn losing_input_decays_smoothly_without_a_jump() {
    let mut p = legacy();
    p.set(ParamId::AudioAmount, 100.0);
    let routes = sg_core::presets::default_routes();
    let mut sim = Simulation::with_params(&p);
    let loud = live_frame(-10.0, [-10.0; 7]);
    let mut last = step(&mut sim, &p, &routes, Some(&loud), 1.0 / 30.0);
    for _ in 0..60 {
        last = step(&mut sim, &p, &routes, Some(&loud), 1.0 / 30.0);
    }
    // The worker was reset (queue reset, host stopped): no frames.
    for _ in 0..90 {
        let vs = step(&mut sim, &p, &routes, None, 1.0 / 30.0);
        for b in 0..7 {
            assert!((vs.direct.bands[b] - last.direct.bands[b]).abs() < 0.05, "band {b} jumped");
        }
        assert!((vs.controls.density - last.controls.density).abs() < 0.05);
        last = vs;
    }
}

#[test]
fn pause_freezes_and_resume_does_not_catch_up() {
    let mut p = ParamValues::default();
    let mut sim = Simulation::with_params(&p);
    let a = step(&mut sim, &p, &[], None, 0.5);
    p.set(ParamId::PauseVisual, 1.0);
    let b = step(&mut sim, &p, &[], None, 5.0);
    assert_eq!(b.time, a.time, "paused time does not advance");
    assert_eq!(b.dt, 0.0);
    p.set(ParamId::PauseVisual, 0.0);
    let c = step(&mut sim, &p, &[], None, 30.0);
    assert!(c.time - b.time <= sg_core::sim::MAX_STEP_S + 1e-12, "a long hitch is skipped, not caught up");
    assert!(c.substeps <= sg_core::sim::MAX_SUBSTEPS);
}

#[test]
fn scene_changes_fade_through_dark_and_restart_the_engine() {
    let mut p = ParamValues::default();
    let mut sim = Simulation::with_params(&p);
    let a = step(&mut sim, &p, &[], None, 0.1);
    p.set(ParamId::Scene, 6.0);
    let mut fades = Vec::new();
    let mut epoch_changed_at_dark = false;
    let mut prev_epoch = a.scene_epoch;
    for _ in 0..120 {
        let vs = step(&mut sim, &p, &[], None, 1.0 / 60.0);
        if vs.scene_epoch != prev_epoch {
            epoch_changed_at_dark = vs.fade < 0.05 && vs.scene == SceneId::Hyperspace;
            prev_epoch = vs.scene_epoch;
        }
        fades.push(vs.fade);
    }
    assert!(epoch_changed_at_dark, "the engine restarts at the darkest point");
    assert!(fades.iter().any(|f| *f < 0.05) && *fades.last().unwrap() > 0.99);
    for w in fades.windows(2) {
        assert!((w[1] - w[0]).abs() < 0.1, "no abrupt brightness change in the fade");
    }
}
