//! CO-03: response profiles, event envelopes, master 0 and integrated
//! phases, on the production simulation (and, where audio is needed, the
//! production analyzer over the musical fixtures).

#[path = "../../../test-support/music.rs"]
mod music;

use sg_core::analysis::{Analyzer, FeatureFrame};
use sg_core::modulation::{Curve, Dest, Route, Source};
use sg_core::params::{ParamId, ParamValues, ResponseProfile};
use sg_core::sim::{profile_times, reactivity_scale, Simulation, StepInput, VisualState};
use sg_core::state::{PluginState, Prefs};

fn live(rms_db: f32) -> FeatureFrame {
    FeatureFrame {
        valid: true,
        idle: false,
        rms_db,
        fast_rms_db: rms_db,
        band_db: [rms_db; 7],
        centroid: 0.5,
        sample_rate: 48_000,
        generation: 1,
        ..FeatureFrame::default()
    }
}

fn step(sim: &mut Simulation, p: &ParamValues, routes: &[Route], f: Option<&FeatureFrame>, dt: f64) -> VisualState {
    sim.step(&StepInput { params: p, routes, prefs: &Prefs::default(), features: f, dt, view: [0.0, 0.0] })
}

fn profile(pr: ResponseProfile) -> ParamValues {
    let mut p = ParamValues::default();
    p.set(ParamId::ResponseProfile, pr as usize as f64);
    p.set(ParamId::AudioAmount, 100.0);
    p
}

#[test]
fn each_layer_follows_its_own_time_constant_at_30_and_60_fps() {
    for pr in [ResponseProfile::Drone, ResponseProfile::Balanced, ResponseProfile::Performance] {
        let t = profile_times(pr).unwrap();
        for r in [0.5, 2.5, 10.0] {
            let mut p = profile(pr);
            p.set(ParamId::Responsiveness, r);
            let m = reactivity_scale(r);
            let run = |fps: f64, secs: f64| {
                let mut sim = Simulation::with_params(&p);
                step(&mut sim, &p, &[], Some(&live(-60.0)), 0.0);
                let loud = live(-6.0);
                for _ in 0..(fps * secs).round() as usize {
                    step(&mut sim, &p, &[], Some(&loud), 1.0 / fps);
                }
                (
                    sim.smoothed_sources().get(Source::FastRms),
                    sim.smoothed_sources().get(Source::Rms),
                    sim.smoothed_sources().get(Source::Width),
                )
            };
            let secs = 0.1;
            let (a30, b30, _) = run(30.0, secs);
            let (a60, b60, _) = run(60.0, secs);
            assert!((a30 - a60).abs() < 1e-9 && (b30 - b60).abs() < 1e-9, "{pr:?}: frame-rate dependent");
            let lo = sg_core::modulation::SourceValues::from_frame(&live(-60.0), 0.0).get(Source::Rms);
            let hi = sg_core::modulation::SourceValues::from_frame(&live(-6.0), 0.0).get(Source::Rms);
            let frac = |x: f64| (x - lo) / (hi - lo);
            let want_fast = 1.0 - (-secs / (t.fast.0 * m)).exp();
            let want_mus = 1.0 - (-secs / (t.musical.0 * m)).exp();
            assert!((frac(a30) - want_fast).abs() < 1e-6, "{pr:?} R={r}: fast layer {} vs {want_fast}", frac(a30));
            assert!((frac(b30) - want_mus).abs() < 1e-6, "{pr:?} R={r}: musical layer {} vs {want_mus}", frac(b30));
        }
    }
    // Ordering: Performance < Balanced < Drone at every layer.
    let (pf, b, d) = (
        profile_times(ResponseProfile::Performance).unwrap(),
        profile_times(ResponseProfile::Balanced).unwrap(),
        profile_times(ResponseProfile::Drone).unwrap(),
    );
    assert!(pf.fast.0 < b.fast.0 && b.fast.0 < d.fast.0 && pf.musical.1 < b.musical.1 && b.musical.1 < d.musical.1);
    assert!(profile_times(ResponseProfile::Legacy).is_none());
}

#[test]
fn a_fast_route_reaches_half_its_response_within_100_ms_not_seconds() {
    // Balanced: Dynamics → Ripple with the shortest route response. A
    // Legacy-style double filter (2.5 s release, then 1 s route) would not.
    let routes = [Route::new(Source::Dynamics, Dest::Ripple, 1.0, 0.05).curve(Curve::Linear)];
    let mut fired = live(-30.0);
    let p = profile(ResponseProfile::Balanced);
    let mut sim = Simulation::with_params(&p);
    for _ in 0..60 {
        step(&mut sim, &p, &routes, Some(&live(-30.0)), 1.0 / 60.0);
    }
    fired.dynamics = 1.0;
    let mut vs = step(&mut sim, &p, &routes, Some(&fired), 1.0 / 60.0);
    for _ in 0..5 {
        vs = step(&mut sim, &p, &routes, Some(&fired), 1.0 / 60.0);
    }
    // 100 ms in: reactive gain is ~1 after the second of input.
    assert!(vs.controls.ripple > 0.5 * vs.reactive.min(1.0) * 0.5, "ripple only {} after 100 ms", vs.controls.ripple);
    let mut lp = profile(ResponseProfile::Legacy);
    lp.set(ParamId::AudioAmount, 100.0);
    let slow = [Route::new(Source::Dynamics, Dest::Ripple, 1.0, 1.0).curve(Curve::Linear)];
    let mut sim = Simulation::with_params(&lp);
    for _ in 0..60 {
        step(&mut sim, &lp, &slow, Some(&live(-30.0)), 1.0 / 60.0);
    }
    let mut v2 = step(&mut sim, &lp, &slow, Some(&fired), 1.0 / 60.0);
    for _ in 0..5 {
        v2 = step(&mut sim, &lp, &slow, Some(&fired), 1.0 / 60.0);
    }
    assert!(
        v2.controls.ripple < 0.5 * vs.controls.ripple,
        "the legacy double filter is the slow one ({} vs {})",
        v2.controls.ripple,
        vs.controls.ripple
    );
}

#[test]
fn events_fire_once_survive_skipped_frames_and_never_replay_after_a_gap_or_resume() {
    let p = profile(ResponseProfile::Balanced);
    let mut sim = Simulation::with_params(&p);
    let mut f = live(-20.0);
    for _ in 0..30 {
        step(&mut sim, &p, &[], Some(&f), 1.0 / 30.0);
    }
    assert_eq!(sim.smoothed_sources().get(Source::MusicalChange), 0.0);
    // Two changes happened between two snapshots the editor saw: one
    // envelope, at once.
    f.changes += 2;
    f.sample_index += 4096;
    step(&mut sim, &p, &[], Some(&f), 1.0 / 30.0);
    let env = sim.smoothed_sources().get(Source::MusicalChange);
    assert!(env > 0.85, "envelope {env}");
    // Held counter: decays, never refires.
    let mut prev = env;
    for _ in 0..30 {
        step(&mut sim, &p, &[], Some(&f), 1.0 / 30.0);
        let e = sim.smoothed_sources().get(Source::MusicalChange);
        assert!(e < prev);
        prev = e;
    }
    // A gap (new gap count) with a higher counter: re-baselined, no event.
    f.gaps += 1;
    f.changes += 1;
    step(&mut sim, &p, &[], Some(&f), 1.0 / 30.0);
    assert!(sim.smoothed_sources().get(Source::MusicalChange) < prev);
    // Pause: events counted meanwhile are not replayed on resume.
    let mut paused = p;
    paused.set(ParamId::PauseVisual, 1.0);
    f.changes += 3;
    f.onsets += 3;
    step(&mut sim, &paused, &[], Some(&f), 1.0 / 30.0);
    let before = sim.smoothed_sources().get(Source::MusicalChange);
    step(&mut sim, &p, &[], Some(&f), 1.0 / 30.0);
    assert!(sim.smoothed_sources().get(Source::MusicalChange) <= before);
    assert!(sim.smoothed_sources().get(Source::Onset) < 0.5);
}

#[test]
fn audio_amount_zero_removes_every_audio_influence() {
    // Real audio through the real analyzer: a chord change with bursts.
    let rate = music::RATE;
    let mut fx = music::by_name("chords", rate).unwrap();
    music::add_bursts(&mut fx, &[1.0, 2.2, 3.4], -8.0);
    let mut frames = Vec::new();
    let mut a = Analyzer::new(rate);
    a.push(&fx.left, &fx.right, 0, 1, |f| frames.push(*f));
    let mut routes = sg_core::presets::default_routes();
    routes.push(Route::new(Source::MusicalChange, Dest::ColorPhase, 1.0, 0.05));
    routes.push(Route::new(Source::Dynamics, Dest::Pulse, 1.0, 0.05));
    for pr in ResponseProfile::ALL {
        let mut p = profile(pr);
        p.set(ParamId::AudioAmount, 0.0);
        p.set(ParamId::SceneExtension, 0.0);
        p.set(ParamId::Scene, 10.0);
        let mut sim_audio = Simulation::with_params(&p);
        let mut sim_silent = Simulation::with_params(&p);
        let silent = FeatureFrame::silent(rate);
        let per_frame = rate as usize / 30;
        for n in 0..135 {
            let idx = (n * per_frame) as u64;
            let f = frames.iter().rev().find(|f| f.sample_index <= idx).copied();
            let va = step(&mut sim_audio, &p, &routes, f.as_ref(), 1.0 / 30.0);
            let vs = step(&mut sim_silent, &p, &routes, Some(&silent), 1.0 / 30.0);
            assert_eq!(va.controls, vs.controls, "{pr:?} frame {n}: controls differ at master 0");
            assert_eq!(va.direct, vs.direct, "{pr:?} frame {n}: direct bindings differ at master 0");
            assert_eq!(va.flow_phase, vs.flow_phase, "{pr:?}: audio moved the flow at master 0");
            assert_eq!(va.color_phase, vs.color_phase);
            assert_eq!(va.audio_speed, 0.0);
        }
    }
}

#[test]
fn speed_edits_never_make_a_phase_jump() {
    let mut p = profile(ResponseProfile::Balanced);
    p.set(ParamId::ColorCycle, 0.2);
    let mut sim = Simulation::with_params(&p);
    let mut prev = step(&mut sim, &p, &[], None, 0.0);
    for n in 0..240 {
        // Jump the speeds around every 30 frames.
        if n % 30 == 0 {
            p.set(ParamId::Motion, [0.0, 2.0, 0.3, 1.1][(n / 30) % 4]);
            p.set(ParamId::ColorCycle, [-1.0, 0.8, 0.0, 0.3][(n / 30) % 4]);
        }
        let vs = step(&mut sim, &p, &[], None, 1.0 / 60.0);
        let dflow = vs.flow_phase - prev.flow_phase;
        let dcol = (vs.color_phase - prev.color_phase + 0.5).rem_euclid(1.0) - 0.5;
        assert!(dflow >= 0.0 && dflow <= 0.05 * 2.0 / 60.0 + 1e-12, "flow step {dflow}");
        assert!(dcol.abs() <= 1.0 / 60.0 + 1e-12, "colour step {dcol}");
        prev = vs;
    }
    // Comfort caps the colour cycle.
    p.set(ParamId::ColorCycle, 1.0);
    let mut sim = Simulation::with_params(&p);
    let a = step(&mut sim, &p, &[], None, 0.0);
    let b = step(&mut sim, &p, &[], None, 0.1);
    assert!(((b.color_phase - a.color_phase) - sg_core::sim::COMFORT_MAX_CYCLE * 0.1).abs() < 1e-12);
    // Motion 0 stops the autonomous flow.
    p.set(ParamId::Motion, 0.0);
    let mut sim = Simulation::with_params(&p);
    let a = step(&mut sim, &p, &[], None, 0.0);
    let b = step(&mut sim, &p, &[], None, 0.2);
    assert_eq!(a.flow_phase, b.flow_phase);
}

#[test]
fn a_version_1_state_plays_with_the_legacy_profile_and_a_new_instance_does_not() {
    let v1 = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1/state-high-index.json")).unwrap();
    let s = PluginState::from_bytes(&v1).unwrap();
    assert_eq!(s.params.response_profile(), ResponseProfile::Legacy);
    assert_eq!(PluginState::default().params.response_profile(), ResponseProfile::Balanced);
    // And it writes back as version 2 with the compatibility values kept.
    let back = PluginState::from_bytes(&s.to_bytes()).unwrap();
    assert_eq!(back, s);
    assert!(String::from_utf8(s.to_bytes()).unwrap().contains("\"version\":2"));
}
