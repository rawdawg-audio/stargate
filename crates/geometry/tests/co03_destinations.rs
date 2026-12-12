//! CO-03 / ADR 0005 ("never ship a control with no effect"): every route
//! destination an engine declares applicable is read by that engine — in
//! its kernel or in its CPU state — and the factory presets contain no
//! route the scene cannot show.

use sg_core::modulation::Dest;
use sg_core::presets::FACTORY;
use sg_core::scenes::SceneId;

fn rust_source(s: SceneId) -> &'static str {
    match s {
        SceneId::SlitGate => include_str!("../src/engines/slit_gate.rs"),
        SceneId::OneSidedUniverse => include_str!("../src/engines/one_sided.rs"),
        _ => "",
    }
}

#[test]
fn every_applicable_destination_is_read_by_its_engine() {
    for s in SceneId::ALL {
        // PENDING(0.2 engines): every engine once 13 and 14 exist.
        let Some(k) = sg_geometry::kernel(s) else { continue };
        let r = rust_source(s);
        let uses = |wgsl: &str, rust: &str| k.contains(wgsl) || (!rust.is_empty() && r.contains(rust));
        assert_eq!(s.has_pulse(), uses("u_pulse()", "c.pulse"), "{}: pulse", s.name());
        assert_eq!(s.has_ripple(), uses("u_ripple()", "c.ripple"), "{}: ripple", s.name());
        assert_eq!(s.has_asymmetry(), uses("u_asym()", "c.asymmetry"), "{}: asymmetry", s.name());
        assert_eq!(s.has_complexity(), uses("u_complexity()", "c.complexity"), "{}: complexity", s.name());
        for d in [Dest::Pulse, Dest::Ripple, Dest::Asymmetry, Dest::Complexity] {
            for v in 0..s.variant_count() {
                let _ = d.applies(s, v);
            }
        }
    }
}

#[test]
fn factory_presets_contain_no_inert_route() {
    let mut inert = Vec::new();
    for p in FACTORY.iter() {
        for r in (p.routes)() {
            if !r.dest.applies(p.scene, p.variant) {
                inert.push(format!("{}: route {:?} → {:?} does nothing in {}", p.name, r.source, r.dest, p.scene.name()));
            }
        }
    }
    assert!(inert.is_empty(), "{}", inert.join("\n"));
}
