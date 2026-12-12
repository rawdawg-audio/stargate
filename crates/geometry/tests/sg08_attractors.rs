//! SG-08 (CPU): the Chaotic Attractor systems and the engine's particle
//! pool — reference trajectories, convergence order, chaos and boundedness
//! over the whole parameter domain, deterministic seeding and reset.

use sg_core::params::{ParamId, ParamValues};
use sg_core::presets::default_routes;
use sg_core::scenes::SceneId;
use sg_core::sim::{Simulation, StepInput, VisualState};
use sg_core::state::{Prefs, Quality};
use sg_geometry::attractors::{integrate, rk4, System, SYSTEMS};
use sg_geometry::engines::attractor::{active_count, tier_cap, Attractor, HISTORY, POOL};
use sg_geometry::engines::{Engine, QualityLimits};
use sg_geometry::math::{add3, len3, scale3, sub3, V3};

fn dist(a: V3, b: V3) -> f64 {
    len3(sub3(a, b))
}

/// Largest Lyapunov exponent by two-trajectory renormalisation; `None` if
/// the orbit escapes.
fn lyapunov(s: System, p: f64, turns: f64) -> Option<f64> {
    let h = s.step();
    let mut a = integrate(s, p, s.start(), h, (200.0 / h) as usize);
    let d0 = 1e-8;
    let mut b = add3(a, [d0, 0.0, 0.0]);
    let renorm = ((s.turn_time() / 4.0) / h).max(1.0) as usize;
    let rounds = (turns * s.turn_time() / (renorm as f64 * h)) as usize;
    let mut sum = 0.0;
    for _ in 0..rounds {
        a = integrate(s, p, a, h, renorm);
        b = integrate(s, p, b, h, renorm);
        if s.escaped(p, a) {
            return None;
        }
        let d = dist(a, b);
        sum += (d / d0).ln();
        b = add3(a, scale3(sub3(b, a), d0 / d));
    }
    Some(sum / (rounds as f64 * renorm as f64 * h))
}

#[test]
fn rk4_matches_a_fine_reference_with_fourth_order_convergence() {
    for s in SYSTEMS {
        let p = s.param_for_scale(1.0);
        let h = s.step();
        let x0 = integrate(s, p, s.start(), h, (50.0 / h) as usize);
        // Over a quarter turn (well inside the predictability horizon).
        let n = ((0.25 * s.turn_time()) / h).round() as usize;
        let reference = integrate(s, p, x0, h / 64.0, n * 64);
        let e1 = dist(integrate(s, p, x0, h, n), reference);
        let e2 = dist(integrate(s, p, x0, h / 2.0, n * 2), reference);
        let scale = len3(reference).max(1.0);
        println!("{s:?} p {p:.4}: error at h {:.2e} (relative), at h/2 {:.2e}, ratio {:.1}", e1 / scale, e2 / scale, e1 / e2);
        assert!(e1 / scale < 1e-5, "{s:?}: RK4 at the engine's step drifts from the reference");
        assert!((10.0..24.0).contains(&(e1 / e2)), "{s:?}: not fourth order (ratio {})", e1 / e2);
    }
}

#[test]
fn lorenz_reference_values() {
    let s = System::Lorenz;
    // C± are equilibria: the vector field vanishes there.
    for rho in [24.8f64, 28.0, 34.0] {
        let q: f64 = (8.0 / 3.0 * (rho - 1.0_f64)).sqrt();
        for c in [[q, q, rho - 1.0], [-q, -q, rho - 1.0]] {
            assert!(len3(s.deriv(rho, c)) < 1e-12);
        }
    }
    // The classic largest Lyapunov exponent (published ≈ 0.9056).
    let l = lyapunov(s, 28.0, 3000.0).unwrap();
    println!("Lorenz ρ 28: λ₁ = {l:.4}");
    assert!((l - 0.906).abs() < 0.04, "λ₁ = {l}");
    // Long-run mean of z at ρ = 28 (≈ 23.5).
    let h = s.step();
    let mut v = integrate(s, 28.0, s.start(), h, 25_000);
    let n = 500_000;
    let mut mean = 0.0;
    for _ in 0..n {
        v = rk4(s, 28.0, v, h);
        mean += v[2] / n as f64;
    }
    assert!((mean - 23.55).abs() < 0.4, "mean z {mean}");
}

#[test]
fn every_reachable_parameter_is_chaotic_and_bounded() {
    for s in SYSTEMS {
        for &(a, b) in s.chaotic_intervals() {
            for k in 0..=4 {
                let p = a + (b - a) * k as f64 / 4.0;
                let l = lyapunov(s, p, 3000.0).unwrap_or_else(|| panic!("{s:?} p {p}: the orbit escaped"));
                println!("{s:?} p {p:.4}: λ₁ = {l:.3}");
                assert!(l > 0.02, "{s:?} p {p}: λ₁ = {l} (periodic window?)");
            }
        }
        // The control never leaves the intervals.
        for i in 0..=200 {
            let scale = 0.25 * 32f64.powf(i as f64 / 200.0);
            let p = s.param_for_scale(scale);
            assert!(s.chaotic_intervals().iter().any(|&(a, b)| p >= a - 1e-12 && p <= b + 1e-12), "{s:?}: {p}");
        }
        let (lo, hi) = s.param_range();
        assert_eq!((s.param_for_scale(0.25), s.param_for_scale(8.0)), (lo, hi));
    }
}

fn state(variant: usize, set: &[(ParamId, f64)]) -> VisualState {
    let mut p = ParamValues::default();
    p.set(ParamId::Scene, SceneId::ChaoticAttractor.index() as f64);
    p.set(ParamId::Variant, variant as f64);
    for (id, v) in set {
        p.set(*id, *v);
    }
    let mut sim = Simulation::with_params(&p);
    let routes = default_routes();
    sim.step(&StepInput { params: &p, routes: &routes, prefs: &Prefs::default(), features: None, dt: 1.0 / 60.0, view: [0.0, 0.0] })
}

#[test]
fn the_pool_is_bounded_by_tier_and_seeding_is_deterministic() {
    assert_eq!(POOL, 32768);
    for tier in [Quality::Low, Quality::Medium, Quality::High] {
        assert!(tier_cap(tier) <= POOL);
        for d in [0.0, 0.5, 1.0] {
            let n = active_count(tier, d);
            assert!(n >= 256 && n <= tier_cap(tier));
        }
    }
    let limits = QualityLimits::for_tier(Quality::Medium);
    for v in 0..4 {
        let vs = state(v, &[]);
        let (mut a, mut b, mut c) = (Attractor::new(v, 7), Attractor::new(v, 7), Attractor::new(v, 8));
        for _ in 0..30 {
            a.advance(&vs, &limits);
            b.advance(&vs, &limits);
            c.advance(&vs, &limits);
        }
        assert_eq!(a.states(), b.states(), "variant {v}: same seed, different states");
        assert_ne!(a.states(), c.states(), "variant {v}: the seed is ignored");
        // The seeded pool is on the attractor: no particle escaped.
        assert_eq!(a.resets(), 0);
        // Seeded spread: the first particles already cover the attractor
        // (their bounding box is most of the whole pool's).
        let ext = |xs: &[V3]| -> f64 {
            (0..3).map(|k| xs.iter().map(|x| x[k]).fold(f64::MIN, f64::max) - xs.iter().map(|x| x[k]).fold(f64::MAX, f64::min)).product()
        };
        assert!(ext(&a.states()[..512]) > 0.5 * ext(a.states()), "variant {v}: prefix not spread");
    }
}

#[test]
fn an_escaped_particle_is_reset_deterministically_without_a_streak() {
    for v in 0..4 {
        let limits = QualityLimits::for_tier(Quality::Low);
        let vs = state(v, &[]);
        let run = || {
            let mut e = Attractor::new(v, 3);
            e.advance(&vs, &limits);
            let n = e.active();
            e.states_mut()[5] = [f64::NAN, 0.0, 0.0];
            e.states_mut()[n - 1] = [1e9, 1e9, 1e9];
            let p = e.system().param_for_scale(1.0);
            e.integrate(p, 3, 1);
            // Rebuild the draw data without integrating (clock stopped).
            let mut still = vs;
            still.dt = 0.0;
            e.advance(&still, &limits);
            e
        };
        let (a, b) = (run(), run());
        assert_eq!(a.resets(), 2, "variant {v}");
        assert_eq!(a.states(), b.states(), "variant {v}: the reset is not deterministic");
        let s = a.system();
        let p = s.param_for_scale(1.0);
        assert!(!s.escaped(p, a.states()[5]) && !s.escaped(p, a.states()[a.active() - 1]));
        // The reset particle's trail collapsed onto its new state: every
        // drawn segment of it has (near) zero length.
        let Some(data) = a.slot(0) else { panic!() };
        let per = HISTORY * 8;
        for i in [5, a.active() - 1] {
            let seg = &data.instances[i * per..(i + 1) * per];
            for k in 0..HISTORY {
                let q = &seg[k * 8..k * 8 + 8];
                let l = ((q[0] - q[4]).powi(2) + (q[1] - q[5]).powi(2) + (q[2] - q[6]).powi(2)).sqrt();
                // Positions are framed to about the unit ball: a segment of a
                // collapsed trail is (numerically) a point.
                assert!(l < 1e-4, "variant {v} particle {i}: a streak across the reset ({l})");
            }
        }
    }
}

#[test]
fn a_paused_clock_stops_evolution() {
    let limits = QualityLimits::for_tier(Quality::Low);
    for v in 0..4 {
        let mut vs = state(v, &[(ParamId::Deformation, 100.0)]);
        let mut e = Attractor::new(v, 1);
        e.advance(&vs, &limits);
        let before = e.states().to_vec();
        vs.dt = 0.0;
        for _ in 0..20 {
            e.advance(&vs, &limits);
        }
        assert!(e.states() == &before[..], "variant {v}: moved with the clock stopped");
        vs.dt = 1.0 / 60.0;
        for _ in 0..10 {
            e.advance(&vs, &limits);
        }
        assert!(e.states() != &before[..], "variant {v}: did not move with the clock running");
    }
}
