//! The user's preset library: `.stargatepreset` files in a per-user folder.
//! Saving, listing and loading happen on the editor's thread, never on the
//! audio thread. No native file dialogs: the editor shows the folder, and
//! files can be exchanged by copying them there.
//!
//! Folder: `$STARGATE_PRESET_DIR` if set (tests, portable setups), else
//! `$XDG_CONFIG_HOME/stargate/presets` or `~/.config/stargate/presets` on
//! Linux, `%APPDATA%\stargate\presets` on Windows.

use crate::state::{validate_name, Preset, StateError, MAX_STATE_BYTES, PRESET_EXTENSION};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Most files listed from the folder (larger folders are truncated).
pub const MAX_LISTED: usize = 512;

/// The per-user preset folder (not created here).
pub fn user_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("STARGATE_PRESET_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    if cfg!(windows) {
        return std::env::var_os("APPDATA").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("stargate").join("presets"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").filter(|d| !d.is_empty()).map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("stargate").join("presets"))
}

/// A file name for a preset name: letters, digits, spaces, `-` and `_`
/// kept, everything else replaced, trimmed, never empty or hidden.
pub fn file_stem(name: &str) -> String {
    let mut s: String =
        name.trim().chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
    s = s.trim_matches(|c: char| c == ' ' || c == '.').to_owned();
    if s.is_empty() {
        s = "preset".into();
    }
    s
}

/// One entry of the library listing.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
}

/// Lists the valid presets in `dir`, sorted by name; files that fail to
/// read or validate are returned separately (never applied).
pub fn list(dir: &Path) -> (Vec<Entry>, Vec<(PathBuf, String)>) {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return (ok, bad) };
    let mut paths: Vec<PathBuf> =
        rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == PRESET_EXTENSION)).collect();
    paths.sort();
    for path in paths.into_iter().take(MAX_LISTED) {
        match load(&path) {
            Ok(p) => ok.push(Entry { name: p.name, path }),
            Err(e) => bad.push((path, e.to_string())),
        }
    }
    ok.sort_by_key(|e| e.name.to_lowercase());
    (ok, bad)
}

/// Reads and validates one preset file (at most [`MAX_STATE_BYTES`]).
pub fn load(path: &Path) -> Result<Preset, StateError> {
    let meta = fs::metadata(path).map_err(|e| StateError::Invalid(format!("{}: {e}", path.display())))?;
    if meta.len() > MAX_STATE_BYTES as u64 {
        return Err(StateError::TooLarge(meta.len() as usize));
    }
    let bytes = fs::read(path).map_err(|e| StateError::Invalid(format!("{}: {e}", path.display())))?;
    Preset::from_bytes(&bytes)
}

/// Saves `preset` into `dir` (created if missing) as `<stem>.stargatepreset`,
/// atomically (temporary file, then rename). Refuses to replace an existing
/// file unless `replace` is set.
pub fn save(dir: &Path, preset: &Preset, replace: bool) -> Result<PathBuf, StateError> {
    validate_name(&preset.name)?;
    let io = |e: std::io::Error| StateError::Invalid(format!("{}: {e}", dir.display()));
    fs::create_dir_all(dir).map_err(io)?;
    let path = dir.join(format!("{}.{PRESET_EXTENSION}", file_stem(&preset.name)));
    if path.exists() && !replace {
        return Err(StateError::Invalid(format!("{} already exists", path.display())));
    }
    let bytes = preset.to_bytes();
    if bytes.len() > MAX_STATE_BYTES {
        return Err(StateError::TooLarge(bytes.len()));
    }
    let tmp = dir.join(format!(".{}.tmp", file_stem(&preset.name)));
    {
        let mut f = fs::File::create(&tmp).map_err(io)?;
        f.write_all(&bytes).map_err(io)?;
        f.sync_all().map_err(io)?;
    }
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io(e)
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{ParamId, ParamValues};

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("stargate-library-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn preset(name: &str, hue: f64) -> Preset {
        let mut params = ParamValues::default();
        params.set(ParamId::Hue, hue);
        params.set(ParamId::Scene, 9.0);
        Preset { name: name.into(), params, routes: crate::presets::default_routes() }
    }

    #[test]
    fn save_list_load_roundtrip_exactly() {
        let d = scratch("roundtrip");
        let a = preset("Night Drive", 123.25);
        let b = preset("aurora", 300.0);
        let pa = save(&d, &a, false).unwrap();
        save(&d, &b, false).unwrap();
        assert_eq!(pa.file_name().unwrap(), "Night Drive.stargatepreset");
        let (ok, bad) = list(&d);
        assert!(bad.is_empty());
        assert_eq!(ok.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["aurora", "Night Drive"]);
        assert_eq!(load(&pa).unwrap(), a);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn existing_files_are_not_replaced_silently_and_no_temp_file_remains() {
        let d = scratch("replace");
        save(&d, &preset("Same", 10.0), false).unwrap();
        assert!(save(&d, &preset("Same", 20.0), false).is_err());
        let p = save(&d, &preset("Same", 20.0), true).unwrap();
        assert_eq!(load(&p).unwrap().params.get(ParamId::Hue), 20.0);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "a temporary file was left behind");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn invalid_or_oversized_files_are_listed_as_bad_and_never_loaded() {
        let d = scratch("bad");
        fs::create_dir_all(&d).unwrap();
        save(&d, &preset("Good", 1.0), false).unwrap();
        fs::write(d.join("broken.stargatepreset"), b"{not json").unwrap();
        fs::write(d.join("state.stargatepreset"), crate::state::PluginState::default().to_bytes()).unwrap();
        fs::write(d.join("huge.stargatepreset"), vec![b' '; MAX_STATE_BYTES + 1]).unwrap();
        fs::write(d.join("other.txt"), b"ignored").unwrap();
        let (ok, bad) = list(&d);
        assert_eq!(ok.len(), 1);
        assert_eq!(bad.len(), 3, "{bad:?}");
        assert!(load(&d.join("huge.stargatepreset")).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_stem("../../etc/passwd"), "______etc_passwd");
        assert_eq!(file_stem("  "), "preset");
        assert_eq!(file_stem("Ünïcode ok"), "Ünïcode ok");
        assert_eq!(file_stem("a/b\\c:d*e?"), "a_b_c_d_e_");
        assert!(!file_stem(".hidden").starts_with('.'));
        // Invalid names are refused before touching the disk.
        let d = scratch("names");
        assert!(save(&d, &preset("", 1.0), false).is_err());
        assert!(!d.exists());
    }
}
