//! Canonical state and preset documents (TDD §6).
//!
//! A state document is UTF-8 JSON of at most [`MAX_STATE_BYTES`]:
//!
//! ```json
//! {"format":"stargate-state","version":2,"plugin":"com.leo-aa88.stargate",
//!  "params":{"scene":0,…},"routes":[…],"prefs":{…}}
//! ```
//!
//! Versions (ADR 0005): the writer produces version 2 (32 parameters, the
//! appended route sources and destinations). Version 1 documents (release
//! v0.2.0) are read exactly as that release read them — the 24 parameters
//! it knew, its route keys only (a newer key in a v1 document is rejected,
//! as v0.2.0 rejected it) — and then given the compatibility values of the
//! parameters they predate ([`ParamValues::apply_v1_compatibility`]): no
//! extension engine or palette and the Legacy response, never the defaults
//! of a new instance. Later versions are refused. Release v0.2.0 refuses
//! version 2 (one-way compatibility).
//!
//! Reading is transactional: the whole document is parsed and validated
//! (identity, version, types, finite in-range numbers, known route sources
//! and destinations, at most 12 routes, no duplicate keys at any level)
//! before anything is returned; a caller applies the result only on
//! success. Missing known fields take their defaults; unknown keys are
//! ignored (forward compatibility). The document never contains audio,
//! textures, particle history, window handles, timers or fullscreen state.
//! CLAP and both VST3 streams store the same bytes.

use crate::modulation::{validate_routes, Curve, Dest, Polarity, Route, Source, MAX_ROUTES};
use crate::params::{ParamId, ParamValues, DESCRIPTORS, LEGACY_PARAM_COUNT};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

/// Upper bound of a state or preset document.
pub const MAX_STATE_BYTES: usize = 256 * 1024;
pub const STATE_FORMAT: &str = "stargate-state";
pub const PRESET_FORMAT: &str = "stargate-preset";
/// Version written.
pub const STATE_VERSION: u64 = 2;
/// Oldest version read (release v0.2.0).
pub const MIN_STATE_VERSION: u64 = 1;
/// Preset file extension.
pub const PRESET_EXTENSION: &str = "stargatepreset";
/// Longest preset name.
pub const MAX_NAME_CHARS: usize = 64;

/// Why a document was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    TooLarge(usize),
    /// Not valid JSON (malformed, truncated, duplicate key, non-finite).
    Syntax(String),
    WrongFormat(String),
    WrongPlugin(String),
    UnsupportedVersion(u64),
    Invalid(String),
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateError::TooLarge(n) => write!(f, "document is {n} bytes, more than {MAX_STATE_BYTES}"),
            StateError::Syntax(e) => write!(f, "not a valid document: {e}"),
            StateError::WrongFormat(s) => write!(f, "not a Stargate document (format `{s}`)"),
            StateError::WrongPlugin(s) => write!(f, "document belongs to another plugin (`{s}`)"),
            StateError::UnsupportedVersion(v) => write!(f, "unsupported document version {v}"),
            StateError::Invalid(s) => write!(f, "invalid document: {s}"),
        }
    }
}

impl std::error::Error for StateError {}

/// Render quality tier (TDD §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];
    pub fn key(self) -> &'static str {
        match self {
            Quality::Low => "low",
            Quality::Medium => "medium",
            Quality::High => "high",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High => "High",
        }
    }
    pub fn from_key(k: &str) -> Option<Quality> {
        Quality::ALL.into_iter().find(|q| q.key() == k)
    }
}

/// Local, non-automatable preferences stored with the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub quality: Quality,
    /// Frame-rate cap: 30 or 60.
    pub fps: u32,
    /// Comfort mode: slower transitions, reduced flashes, bloom and ripple.
    pub comfort: bool,
    pub controls_visible: bool,
    pub debug_strip: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { quality: Quality::Medium, fps: 30, comfort: true, controls_visible: true, debug_strip: false }
    }
}

/// A strict JSON value: refuses duplicate object keys and non-finite numbers.
#[derive(Debug, Clone, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            J::Null => "null",
            J::Bool(_) => "boolean",
            J::Num(_) => "number",
            J::Str(_) => "string",
            J::Arr(_) => "array",
            J::Obj(_) => "object",
        }
    }
}

struct JVisitor;

impl<'de> Visitor<'de> for JVisitor {
    type Value = J;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_bool<E>(self, v: bool) -> Result<J, E> {
        Ok(J::Bool(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<J, E> {
        Ok(J::Num(v as f64))
    }
    fn visit_u64<E>(self, v: u64) -> Result<J, E> {
        Ok(J::Num(v as f64))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<J, E> {
        if v.is_finite() {
            Ok(J::Num(v))
        } else {
            Err(de::Error::custom("non-finite number"))
        }
    }
    fn visit_str<E>(self, v: &str) -> Result<J, E> {
        Ok(J::Str(v.to_owned()))
    }
    fn visit_string<E>(self, v: String) -> Result<J, E> {
        Ok(J::Str(v))
    }
    fn visit_unit<E>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_none<E>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<J, A::Error> {
        let mut v = Vec::new();
        while let Some(x) = seq.next_element::<J>()? {
            v.push(x);
        }
        Ok(J::Arr(v))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<J, A::Error> {
        let mut v: Vec<(String, J)> = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if v.iter().any(|(k, _)| *k == key) {
                return Err(de::Error::custom(format!("duplicate key `{key}`")));
            }
            let value = map.next_value::<J>()?;
            v.push((key, value));
        }
        Ok(J::Obj(v))
    }
}

impl<'de> Deserialize<'de> for J {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<J, D::Error> {
        d.deserialize_any(JVisitor)
    }
}

fn parse(bytes: &[u8]) -> Result<J, StateError> {
    if bytes.len() > MAX_STATE_BYTES {
        return Err(StateError::TooLarge(bytes.len()));
    }
    let text = std::str::from_utf8(bytes).map_err(|e| StateError::Syntax(e.to_string()))?;
    let doc: J = serde_json::from_str(text).map_err(|e| StateError::Syntax(e.to_string()))?;
    if !matches!(doc, J::Obj(_)) {
        return Err(StateError::Syntax("the document is not a JSON object".into()));
    }
    Ok(doc)
}

fn check_envelope(doc: &J, format: &str) -> Result<u64, StateError> {
    match doc.get("format") {
        Some(J::Str(s)) if s == format => {}
        Some(J::Str(s)) => return Err(StateError::WrongFormat(s.clone())),
        _ => return Err(StateError::WrongFormat("<missing>".into())),
    }
    match doc.get("plugin") {
        Some(J::Str(s)) if s == crate::CLAP_ID => {}
        Some(J::Str(s)) => return Err(StateError::WrongPlugin(s.clone())),
        _ => return Err(StateError::WrongPlugin("<missing>".into())),
    }
    match doc.get("version") {
        Some(J::Num(v)) if v.fract() == 0.0 && *v >= MIN_STATE_VERSION as f64 && *v <= STATE_VERSION as f64 => Ok(*v as u64),
        Some(J::Num(v)) if *v >= 0.0 && v.fract() == 0.0 => Err(StateError::UnsupportedVersion(*v as u64)),
        _ => Err(StateError::Invalid("`version` must be a non-negative integer".into())),
    }
}

fn params_from(doc: &J, version: u64) -> Result<ParamValues, StateError> {
    let mut values = ParamValues::default();
    if version == 1 {
        values.apply_v1_compatibility();
    }
    let Some(p) = doc.get("params") else { return Ok(values) };
    let J::Obj(entries) = p else { return Err(StateError::Invalid(format!("`params` is a {}, not an object", p.kind()))) };
    for (key, v) in entries {
        // Unknown keys are ignored: a newer version may add parameters. A
        // version-1 document knows only the first 24 (as release v0.2.0
        // read it, later keys are unknown to it).
        let Some(id) = ParamId::from_key(key) else { continue };
        if version == 1 && id.index() >= LEGACY_PARAM_COUNT {
            continue;
        }
        let d = id.desc();
        let x = match v {
            J::Num(x) => *x,
            J::Bool(b) if d.kind == crate::params::Kind::Bool => *b as u8 as f64,
            other => return Err(StateError::Invalid(format!("`{key}` is a {}, not a number", other.kind()))),
        };
        if x < d.min || x > d.max {
            return Err(StateError::Invalid(format!("`{key}` = {x} is outside [{}, {}]", d.min, d.max)));
        }
        if d.is_stepped() && x.fract() != 0.0 {
            return Err(StateError::Invalid(format!("`{key}` = {x} must be an integer")));
        }
        values.0[id.index()] = x;
    }
    Ok(values)
}

fn enum_from<T: for<'de> Deserialize<'de>>(v: &J, what: &str) -> Result<T, StateError> {
    match v {
        J::Str(s) => {
            serde_json::from_value(serde_json::Value::String(s.clone())).map_err(|_| StateError::Invalid(format!("unknown {what} `{s}`")))
        }
        other => Err(StateError::Invalid(format!("{what} is a {}, not a string", other.kind()))),
    }
}

fn num(v: Option<&J>, what: &str) -> Result<f64, StateError> {
    match v {
        Some(J::Num(x)) => Ok(*x),
        Some(other) => Err(StateError::Invalid(format!("{what} is a {}, not a number", other.kind()))),
        None => Err(StateError::Invalid(format!("{what} is missing"))),
    }
}

fn routes_from(doc: &J, version: u64) -> Result<Option<Vec<Route>>, StateError> {
    let Some(r) = doc.get("routes") else { return Ok(None) };
    let J::Arr(items) = r else { return Err(StateError::Invalid(format!("`routes` is a {}, not an array", r.kind()))) };
    if items.len() > MAX_ROUTES {
        return Err(StateError::Invalid(format!("{} routes, at most {MAX_ROUTES}", items.len())));
    }
    let mut routes = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        if !matches!(item, J::Obj(_)) {
            return Err(StateError::Invalid(format!("route {i} is a {}, not an object", item.kind())));
        }
        let source: Source = enum_from(item.get("source").unwrap_or(&J::Null), "route source")?;
        let dest: Dest = enum_from(item.get("dest").unwrap_or(&J::Null), "route destination")?;
        if version == 1 && !(source.is_legacy() && dest.is_legacy()) {
            return Err(StateError::Invalid(format!("route {i}: `{source:?}`/`{dest:?}` does not exist in a version 1 document")));
        }
        let amount = num(item.get("amount"), "route amount")?;
        let response_s = num(item.get("response_s"), "route response")?;
        let polarity: Polarity = match item.get("polarity") {
            Some(v) => enum_from(v, "route polarity")?,
            None => Polarity::Unipolar,
        };
        let curve: Curve = match item.get("curve") {
            Some(v) => enum_from(v, "route curve")?,
            None => Curve::Linear,
        };
        routes.push(Route { source, dest, amount, response_s, polarity, curve });
    }
    validate_routes(&routes).map_err(StateError::Invalid)?;
    Ok(Some(routes))
}

fn prefs_from(doc: &J) -> Result<Prefs, StateError> {
    let mut prefs = Prefs::default();
    let Some(p) = doc.get("prefs") else { return Ok(prefs) };
    if !matches!(p, J::Obj(_)) {
        return Err(StateError::Invalid(format!("`prefs` is a {}, not an object", p.kind())));
    }
    if let Some(v) = p.get("quality") {
        match v {
            J::Str(s) => prefs.quality = Quality::from_key(s).ok_or_else(|| StateError::Invalid(format!("unknown quality `{s}`")))?,
            other => return Err(StateError::Invalid(format!("quality is a {}", other.kind()))),
        }
    }
    if let Some(v) = p.get("fps") {
        let f = num(Some(v), "fps")?;
        if f != 30.0 && f != 60.0 {
            return Err(StateError::Invalid(format!("fps {f} must be 30 or 60")));
        }
        prefs.fps = f as u32;
    }
    for (key, slot) in
        [("comfort", &mut prefs.comfort), ("controls_visible", &mut prefs.controls_visible), ("debug_strip", &mut prefs.debug_strip)]
    {
        if let Some(v) = p.get(key) {
            match v {
                J::Bool(b) => *slot = *b,
                other => return Err(StateError::Invalid(format!("`{key}` is a {}, not a boolean", other.kind()))),
            }
        }
    }
    Ok(prefs)
}

/// Shortest decimal that round-trips the `f64`.
fn number(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn write_body(out: &mut String, params: &ParamValues, routes: &[Route], prefs: &Prefs) {
    out.push_str("\"params\":{");
    for (i, d) in DESCRIPTORS.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_str(d.key));
        out.push(':');
        let v = params.0[i];
        if d.is_stepped() {
            out.push_str(&format!("{}", v as i64));
        } else {
            out.push_str(&number(v));
        }
    }
    out.push_str("},\"routes\":[");
    for (i, r) in routes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let key = |v: serde_json::Result<serde_json::Value>| match v {
            Ok(serde_json::Value::String(s)) => json_str(&s),
            _ => "\"\"".into(),
        };
        out.push_str(&format!(
            "{{\"source\":{},\"dest\":{},\"amount\":{},\"response_s\":{},\"polarity\":{},\"curve\":{}}}",
            key(serde_json::to_value(r.source)),
            key(serde_json::to_value(r.dest)),
            number(r.amount),
            number(r.response_s),
            key(serde_json::to_value(r.polarity)),
            key(serde_json::to_value(r.curve)),
        ));
    }
    out.push_str(&format!(
        "],\"prefs\":{{\"quality\":{},\"fps\":{},\"comfort\":{},\"controls_visible\":{},\"debug_strip\":{}}}",
        json_str(prefs.quality.key()),
        prefs.fps,
        prefs.comfort,
        prefs.controls_visible,
        prefs.debug_strip
    ));
}

/// The plugin state: parameters, routes and local preferences.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginState {
    pub params: ParamValues,
    pub routes: Vec<Route>,
    pub prefs: Prefs,
}

impl Default for PluginState {
    fn default() -> Self {
        PluginState { params: ParamValues::default(), routes: crate::presets::default_routes(), prefs: Prefs::default() }
    }
}

impl PluginState {
    /// Canonical bytes (fixed key order, shortest round-trip numbers).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = String::with_capacity(2048);
        out.push_str(&format!("{{\"format\":\"{STATE_FORMAT}\",\"version\":{STATE_VERSION},\"plugin\":{},", json_str(crate::CLAP_ID)));
        write_body(&mut out, &self.params, &self.routes, &self.prefs);
        out.push('}');
        out.into_bytes()
    }

    /// Parses and validates a whole document; nothing partial is returned.
    pub fn from_bytes(bytes: &[u8]) -> Result<PluginState, StateError> {
        let doc = parse(bytes)?;
        let version = check_envelope(&doc, STATE_FORMAT)?;
        let params = params_from(&doc, version)?;
        let routes = routes_from(&doc, version)?.unwrap_or_else(|| default_routes_for(version));
        let prefs = prefs_from(&doc)?;
        Ok(PluginState { params, routes, prefs })
    }
}

/// Routes of a document that omits them: release v0.2.0's defaults for a
/// version-1 document, the current defaults otherwise.
fn default_routes_for(version: u64) -> Vec<Route> {
    if version == 1 {
        crate::presets::legacy_default_routes()
    } else {
        crate::presets::default_routes()
    }
}

/// Validates a preset name.
pub fn validate_name(name: &str) -> Result<(), StateError> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME_CHARS || n.chars().any(|c| c.is_control()) {
        return Err(StateError::Invalid(format!("preset name must be 1–{MAX_NAME_CHARS} printable characters")));
    }
    Ok(())
}

/// A preset file: a name plus the same payload as a state (preferences
/// excluded: they are local to the user, not part of a sound/scene).
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub params: ParamValues,
    pub routes: Vec<Route>,
}

impl Preset {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = String::with_capacity(2048);
        out.push_str(&format!(
            "{{\"format\":\"{PRESET_FORMAT}\",\"version\":{STATE_VERSION},\"plugin\":{},\"name\":{},",
            json_str(crate::CLAP_ID),
            json_str(&self.name)
        ));
        write_body(&mut out, &self.params, &self.routes, &Prefs::default());
        out.push('}');
        out.into_bytes()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Preset, StateError> {
        let doc = parse(bytes)?;
        let version = check_envelope(&doc, PRESET_FORMAT)?;
        let name = match doc.get("name") {
            Some(J::Str(s)) => s.trim().to_owned(),
            _ => return Err(StateError::Invalid("preset `name` is missing".into())),
        };
        validate_name(&name)?;
        let params = params_from(&doc, version)?;
        let routes = routes_from(&doc, version)?.unwrap_or_else(|| default_routes_for(version));
        // Preferences in a preset file are validated but not applied.
        prefs_from(&doc)?;
        Ok(Preset { name, params, routes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_is_exact_and_canonical() {
        let mut s = PluginState::default();
        s.params.set(ParamId::Hue, 123.456789012345);
        s.params.set(ParamId::Scene, 6.0);
        s.prefs.quality = Quality::High;
        s.prefs.fps = 60;
        let bytes = s.to_bytes();
        let back = PluginState::from_bytes(&bytes).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.to_bytes(), bytes);
    }

    #[test]
    fn rejections_are_whole() {
        let good = String::from_utf8(PluginState::default().to_bytes()).unwrap();
        let bad = [
            good.replace("stargate-state", "stargate-preset"),
            good.replace("com.leo-aa88.stargate", "com.leo-aa88.event-horizon"),
            good.replace("\"version\":2", "\"version\":3"),
            good.replace("\"hue\":215.0", "\"hue\":400.0"),
            good.replace("\"hue\":215.0", "\"hue\":\"blue\""),
            good.replace("\"scene\":0", "\"scene\":0.5"),
            good.replace("\"hue\":215.0", "\"hue\":215.0,\"hue\":1.0"),
            good.replace("\"source\":\"sub\"", "\"source\":\"subwoofer\""),
            good.replace("\"fps\":30", "\"fps\":45"),
            good[..good.len() - 3].to_string(),
        ];
        for b in bad.iter() {
            assert_ne!(b, &good);
            assert!(PluginState::from_bytes(b.as_bytes()).is_err(), "accepted: {b}");
        }
        let huge = vec![b' '; MAX_STATE_BYTES + 1];
        assert_eq!(PluginState::from_bytes(&huge), Err(StateError::TooLarge(MAX_STATE_BYTES + 1)));
    }

    #[test]
    fn missing_fields_default_and_unknown_keys_are_ignored() {
        let doc = br#"{"format":"stargate-state","version":2,"plugin":"com.leo-aa88.stargate","params":{"hue":10,"future_knob":3},"later":{"x":1}}"#;
        let s = PluginState::from_bytes(doc).unwrap();
        assert_eq!(s.params.get(ParamId::Hue), 10.0);
        assert_eq!(s.params.get(ParamId::Zoom), ParamId::Zoom.desc().default);
        assert_eq!(s.params.get(ParamId::ResponseProfile), ParamId::ResponseProfile.desc().default);
        assert_eq!(s.prefs, Prefs::default());
        // A version-1 document gets the compatibility values, never the
        // new-instance defaults, and cannot set a later parameter.
        let v1 = br#"{"format":"stargate-state","version":1,"plugin":"com.leo-aa88.stargate","params":{"hue":10,"response_profile":3,"scene_extension":2}}"#;
        let s = PluginState::from_bytes(v1).unwrap();
        assert_eq!(s.params.get(ParamId::ResponseProfile), 0.0);
        assert_eq!(s.params.get(ParamId::SceneExtension), 0.0);
        assert_eq!(s.params.get(ParamId::Saturation), 100.0);
    }
}
