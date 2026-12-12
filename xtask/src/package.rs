//! `cargo xtask package` and `cargo xtask install`: release build, the
//! standard bundle layout, licence and notices, checksums, and a per-user
//! install. Nothing here needs elevated rights or writes outside the
//! folders given.

use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Platform {
    os: &'static str,
    vst3_arch: &'static str,
    lib: fn(&str) -> String,
    vst3_binary: &'static str,
}

fn platform(target: Option<&str>) -> Result<Platform, String> {
    let windows = target.map_or(cfg!(windows), |t| t.contains("windows"));
    let linux = target.map_or(cfg!(target_os = "linux"), |t| t.contains("linux"));
    if windows {
        Ok(Platform { os: "windows", vst3_arch: "x86_64-win", lib: |n| format!("{n}.dll"), vst3_binary: "Stargate.vst3" })
    } else if linux {
        Ok(Platform { os: "linux", vst3_arch: "x86_64-linux", lib: |n| format!("lib{n}.so"), vst3_binary: "Stargate.so" })
    } else {
        Err("only Windows x64 and Linux x86_64 packages are defined".into())
    }
}

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root").to_path_buf()
}

fn sha256(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect())
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

const INSTALL: &str = r#"Stargate - installation (no administrator rights needed)

Stargate is a transparent stereo audio effect: its output is its input,
bit for bit. Its editor draws audio-reactive geometry on the GPU.

Linux (Ubuntu), per user:
  CLAP:  copy "Stargate.clap"           to  ~/.clap/
  VST3:  copy the folder "Stargate.vst3"  to  ~/.vst3/

Windows x64, per user:
  CLAP:  copy "Stargate.clap"           to  %LOCALAPPDATA%\Programs\Common\CLAP\
  VST3:  copy the folder "Stargate.vst3"  to  %LOCALAPPDATA%\Programs\Common\VST3\

Then rescan plugins in your host.

System-wide folders (/usr/lib/clap, /usr/lib/vst3, %COMMONPROGRAMFILES%\CLAP,
%COMMONPROGRAMFILES%\VST3) also work but need administrator rights; this
package never writes there by itself.

The editor needs a GPU with Vulkan or OpenGL (Linux) or Direct3D 12, Vulkan
or OpenGL (Windows). Without one the editor says so; the audio still passes
through unchanged.

User presets (.stargatepreset files) live in ~/.config/stargate/presets
(Linux, or $XDG_CONFIG_HOME/stargate/presets) or %APPDATA%\stargate\presets
(Windows). To remove the plugin, delete the files you copied.

The visuals move continuously and can be intense; Comfort mode (on by
default) slows transitions. Photosensitivity safety is not guaranteed.

Verify the download with SHA256SUMS (sha256sum -c SHA256SUMS on Linux,
Get-FileHash on Windows). Licence: see LICENSE and THIRD-PARTY-NOTICES.md.
"#;

pub fn package(args: &crate::Args) -> Result<(), String> {
    let target = args.get("target");
    let plat = platform(target.as_deref())?;
    let root = root();
    if !args.flag("no-build") {
        let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
        cmd.current_dir(&root).args(["build", "--release", "--locked", "-p", "stargate-clap", "-p", "stargate-vst3"]);
        if let Some(t) = &target {
            cmd.args(["--target", t]);
        }
        if !cmd.status().map_err(|e| e.to_string())?.success() {
            return Err("release build failed".into());
        }
    }
    let mut built = root.join("target");
    if let Some(t) = &target {
        built = built.join(t);
    }
    let built = built.join("release");
    let name = format!("stargate-{}-{}-x86_64", sg_core::VERSION, plat.os);
    let out = PathBuf::from(args.get("out").unwrap_or("dist".into())).join(&name);
    if out.exists() {
        std::fs::remove_dir_all(&out).map_err(|e| e.to_string())?;
    }
    let vst3_dir = out.join("Stargate.vst3").join("Contents").join(plat.vst3_arch);
    std::fs::create_dir_all(&vst3_dir).map_err(|e| e.to_string())?;
    let clap_src = built.join((plat.lib)("stargate_clap"));
    let vst3_src = built.join((plat.lib)("stargate_vst3"));
    for p in [&clap_src, &vst3_src] {
        if !p.is_file() {
            return Err(format!("missing build output {}", p.display()));
        }
    }
    let copy = |a: &Path, b: &Path| std::fs::copy(a, b).map(|_| ()).map_err(|e| format!("{} → {}: {e}", a.display(), b.display()));
    copy(&clap_src, &out.join("Stargate.clap"))?;
    copy(&vst3_src, &vst3_dir.join(plat.vst3_binary))?;
    copy(&root.join("LICENSE"), &out.join("LICENSE"))?;
    let notices = root.join("THIRD-PARTY-NOTICES.md");
    if !notices.is_file() {
        return Err(
            "THIRD-PARTY-NOTICES.md is missing (generate it with `cargo about generate about.hbs -o THIRD-PARTY-NOTICES.md`)".into()
        );
    }
    copy(&notices, &out.join("THIRD-PARTY-NOTICES.md"))?;
    std::fs::write(out.join("INSTALL.txt"), INSTALL).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    files_under(&out, &mut files)?;
    let mut sums = String::new();
    for f in &files {
        let rel = f.strip_prefix(&out).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
        let _ = writeln!(sums, "{}  {rel}", sha256(f)?);
    }
    std::fs::write(out.join("SHA256SUMS"), &sums).map_err(|e| e.to_string())?;
    println!("packaged {}", out.display());
    print!("{sums}");
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
        for e in std::fs::read_dir(from).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
    } else {
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::copy(from, to).map_err(|e| format!("{}: {e}", from.display()))?;
    }
    Ok(())
}

/// Copies a package into the per-user plugin folders (or the folders given).
pub fn install(args: &crate::Args) -> Result<(), String> {
    let from = PathBuf::from(args.req("from")?);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let default_dir = |unix: &str, win: &str| -> Option<PathBuf> {
        if cfg!(windows) {
            local.as_ref().map(|l| l.join("Programs").join("Common").join(win))
        } else {
            home.as_ref().map(|h| h.join(unix))
        }
    };
    let clap_dir = args.get("clap-dir").map(PathBuf::from).or_else(|| default_dir(".clap", "CLAP")).ok_or("no CLAP folder")?;
    let vst3_dir = args.get("vst3-dir").map(PathBuf::from).or_else(|| default_dir(".vst3", "VST3")).ok_or("no VST3 folder")?;
    copy_tree(&from.join("Stargate.clap"), &clap_dir.join("Stargate.clap"))?;
    let bundle = vst3_dir.join("Stargate.vst3");
    if bundle.exists() {
        std::fs::remove_dir_all(&bundle).map_err(|e| e.to_string())?;
    }
    copy_tree(&from.join("Stargate.vst3"), &bundle)?;
    println!("installed CLAP to {}", clap_dir.join("Stargate.clap").display());
    println!("installed VST3 to {}", bundle.display());
    Ok(())
}
