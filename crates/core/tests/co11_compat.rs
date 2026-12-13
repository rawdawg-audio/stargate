//! CO-11 / ADR 0005 decision 4: the 24 host parameters of release v0.2.0
//! and its v1 documents, frozen from that build (`tests/fixtures/v1`,
//! generated at 82bec45 before any 0.2 change). Nothing here may be edited
//! to follow the code: a failure means saved sessions or automation would
//! be reinterpreted.

use serde_json::Value;
use sg_core::params::{ParamId, DESCRIPTORS};

const SCHEMA: &str = include_str!("fixtures/v1/schema-24.json");
const EXPECTED: &str = include_str!("fixtures/v1/expected-params.json");

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1").join(name)).unwrap()
}

#[test]
fn the_24_released_descriptors_and_their_normalized_mappings_are_unchanged() {
    let doc: Value = serde_json::from_str(SCHEMA).unwrap();
    let rows = doc["params"].as_array().unwrap();
    assert_eq!(rows.len(), 24);
    for row in rows {
        let id = row["id"].as_u64().unwrap() as u32;
        let p = ParamId::from_id(id).unwrap_or_else(|| panic!("host ID {id} disappeared"));
        let d = p.desc();
        assert_eq!(d.key, row["key"].as_str().unwrap(), "key of ID {id}");
        assert_eq!(d.label, row["label"].as_str().unwrap(), "label of ID {id}");
        assert_eq!(format!("{:?}", d.kind), row["kind"].as_str().unwrap(), "kind of {}", d.key);
        assert_eq!(format!("{:?}", d.unit), row["unit"].as_str().unwrap(), "unit of {}", d.key);
        assert_eq!(format!("{:?}", d.mapping), row["mapping"].as_str().unwrap(), "mapping of {}", d.key);
        assert_eq!(d.min, row["min"].as_f64().unwrap(), "min of {}", d.key);
        assert_eq!(d.max, row["max"].as_f64().unwrap(), "max of {}", d.key);
        assert_eq!(d.default, row["default"].as_f64().unwrap(), "default of {}", d.key);
        assert_eq!(d.step_count() as u64, row["step_count"].as_u64().unwrap(), "steps of {}", d.key);
        assert_eq!(d.automatable, row["automatable"].as_bool().unwrap());
        assert_eq!(d.is_bypass, row["is_bypass"].as_bool().unwrap());
        assert_eq!(d.to_normalized(d.default), row["default_normalized"].as_f64().unwrap(), "{}", d.key);
        // Host automation is stored normalized (VST3): every sampled
        // normalized value must still decode to the same plain value.
        for (k, v) in row["plain_at_twentieths"].as_array().unwrap().iter().enumerate() {
            assert_eq!(d.to_plain(k as f64 / 20.0), v.as_f64().unwrap(), "{} at n = {k}/20", d.key);
        }
        for s in row["steps"].as_array().unwrap() {
            let (n, plain) = (s[0].as_f64().unwrap(), s[1].as_f64().unwrap());
            assert_eq!(d.to_plain(n), plain, "{} step n = {n}", d.key);
            assert_eq!(d.to_normalized(plain), n, "{} plain {plain}", d.key);
        }
        // Value text of every step (scene and palette names included). One
        // documented exception: engine 8's display name changed from
        // "Impossible Cathedral" to "Paradox" at the owner's request
        // (2026-12-12); its value, range and normalized mapping are frozen
        // above, and the release text still parses to it.
        if d.is_stepped() {
            for (s, t) in row["texts"].as_array().unwrap().iter().enumerate() {
                let text = t.as_str().unwrap();
                let shown = if d.id == ParamId::Scene && s == 8 { "Paradox" } else { text };
                assert_eq!(d.format_plain(d.min + s as f64), shown, "{} text of step {s}", d.key);
                assert_eq!(d.parse_plain(text), Some(d.min + s as f64), "{} parses '{text}'", d.key);
                assert_eq!(d.parse_plain(shown), Some(d.min + s as f64), "{} parses '{shown}'", d.key);
            }
        }
    }
    // Schema order of the first 24 is the host ID order.
    for (i, d) in DESCRIPTORS.iter().take(24).enumerate() {
        assert_eq!(d.id.id() as usize, i + 1);
    }
}

#[test]
fn v1_documents_from_the_release_load_to_the_same_values() {
    let doc: Value = serde_json::from_str(EXPECTED).unwrap();
    for entry in doc["docs"].as_array().unwrap() {
        let file = entry["file"].as_str().unwrap();
        let bytes = fixture(file);
        let params = if file.ends_with(".stargatepreset") {
            sg_core::state::Preset::from_bytes(&bytes).unwrap_or_else(|e| panic!("{file}: {e}")).params
        } else {
            sg_core::state::PluginState::from_bytes(&bytes).unwrap_or_else(|e| panic!("{file}: {e}")).params
        };
        let expected: Vec<f64> = entry["params"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert_eq!(expected.len(), 24);
        for (i, want) in expected.iter().enumerate() {
            assert_eq!(params.0[i], *want, "{file}: {}", DESCRIPTORS[i].key);
        }
    }
}
