//! `cargo xtask abi-smoke`: loads *packaged* plugin binaries the way a host
//! does, checks the entry points, identity, version and class IDs, and
//! processes audio whose output must equal its input bit for bit.
#![allow(clippy::unnecessary_cast)] // binding integer types differ per platform

use clack_host::events::io::EventBuffer;
use clack_host::prelude::*;
use std::ffi::{c_void, CString};
use std::path::{Path, PathBuf};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{ComPtr, Interface};

const FS: f64 = 48_000.0;
const FRAMES: usize = 24_000;
const BLOCK: usize = 480;

/// Arbitrary bit patterns (NaN payloads, ±0, ±∞, subnormals included).
fn test_input() -> [Vec<f32>; 2] {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        f32::from_bits((s >> 16) as u32)
    };
    let mut l: Vec<f32> = (0..FRAMES).map(|_| next()).collect();
    let r: Vec<f32> = (0..FRAMES).map(|_| next()).collect();
    for (i, v) in [0.0f32, -0.0, f32::INFINITY, f32::NEG_INFINITY, f32::from_bits(1), f32::from_bits(0x7FC0_1234)].iter().enumerate() {
        l[i] = *v;
    }
    [l, r]
}

fn same_bits(a: &[Vec<f32>; 2], b: &[Vec<f32>; 2]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.to_bits() == q.to_bits()))
}

struct Shared;
impl<'a> SharedHandler<'a> for Shared {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {}
}
struct SmokeHost;
impl HostHandlers for SmokeHost {
    type Shared<'a> = Shared;
    type MainThread<'a> = ();
    type AudioProcessor<'a> = ();
}

fn smoke_clap(path: &Path, version: &str) -> Result<(), String> {
    println!("CLAP  {}", path.display());
    // SAFETY: loads the plugin binary the user asked to verify; a broken
    // file fails to load or fails the checks below.
    let entry = unsafe { PluginEntry::load(path) }.map_err(|e| format!("{e:?}"))?;
    println!("  ok  clap_entry exported and initialised");
    let factory = entry.get_plugin_factory().ok_or("no plugin factory")?;
    let ids: Vec<String> = factory.plugin_descriptors().filter_map(|d| d.id().map(|i| i.to_string_lossy().into_owned())).collect();
    if ids != [sg_core::CLAP_ID] {
        return Err(format!("unexpected plugin IDs {ids:?}"));
    }
    let reported: Vec<String> =
        factory.plugin_descriptors().filter_map(|d| d.version().map(|v| v.to_string_lossy().into_owned())).collect();
    if reported != [version] {
        return Err(format!("the plugin reports version {reported:?}, expected {version}"));
    }
    println!("  ok  one plugin, id {}, version {version}", ids[0]);
    let info = HostInfo::new("stargate-abi-smoke", "stargate", "https://example.invalid", "0").map_err(|e| format!("{e:?}"))?;
    let id = CString::new(sg_core::CLAP_ID).map_err(|e| e.to_string())?;
    let mut plugin = PluginInstance::<SmokeHost>::new(|_| Shared, |_| (), &entry, &id, &info).map_err(|e| format!("{e:?}"))?;
    let cfg = PluginAudioConfiguration { sample_rate: FS, min_frames_count: 1, max_frames_count: BLOCK as u32 };
    let mut proc_ = plugin.activate(|_, _| (), cfg).map_err(|e| format!("{e:?}"))?.start_processing().map_err(|e| format!("{e:?}"))?;
    let input = test_input();
    let mut out = [vec![0.0f32; FRAMES], vec![0.0f32; FRAMES]];
    let mut in_ports = AudioPorts::with_capacity(2, 1);
    let mut out_ports = AudioPorts::with_capacity(2, 1);
    for pos in (0..FRAMES).step_by(BLOCK) {
        let (mut il, mut ir) = (input[0][pos..pos + BLOCK].to_vec(), input[1][pos..pos + BLOCK].to_vec());
        let (ol, or) = out.split_at_mut(1);
        let in_audio = in_ports.with_input_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_input_only([InputChannel::variable(&mut il), InputChannel::variable(&mut ir)]),
        }]);
        let mut out_audio = out_ports.with_output_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_output_only([&mut ol[0][pos..pos + BLOCK], &mut or[0][pos..pos + BLOCK]]),
        }]);
        let (ev_in, mut ev_out) = (EventBuffer::new(), EventBuffer::new());
        proc_
            .process(&in_audio, &mut out_audio, &InputEvents::from_buffer(&ev_in), &mut OutputEvents::from_buffer(&mut ev_out), None, None)
            .map_err(|e| format!("{e:?}"))?;
    }
    plugin.deactivate(proc_.stop_processing());
    if !same_bits(&out, &input) {
        return Err("the output is not the input bit for bit".into());
    }
    println!("  ok  activated at 48 kHz, processed {FRAMES} frames of arbitrary bit patterns: output = input, bit for bit");
    Ok(())
}

/// Resolves a `.vst3` bundle directory to the binary inside it.
fn vst3_binary(path: &Path) -> Result<PathBuf, String> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).ok_or("bad bundle name")?;
    let (arch, ext) = if cfg!(windows) { ("x86_64-win", "vst3") } else { ("x86_64-linux", "so") };
    let inner = path.join("Contents").join(arch).join(format!("{stem}.{ext}"));
    if inner.is_file() {
        Ok(inner)
    } else {
        Err(format!("bundle layout is wrong: {} not found", inner.display()))
    }
}

fn smoke_vst3(path: &Path, version: &str) -> Result<(), String> {
    let binary = vst3_binary(path)?;
    println!("VST3  {}", binary.display());
    let e = |m: &str| m.to_owned();
    // SAFETY: loads the plugin binary the user asked to verify and calls its
    // documented entry points with their documented signatures; every COM
    // call below passes valid pointers to live locals.
    unsafe {
        let lib = libloading::Library::new(&binary).map_err(|x| x.to_string())?;
        #[cfg(not(windows))]
        {
            let entry: libloading::Symbol<unsafe extern "system" fn(*mut c_void) -> bool> =
                lib.get(b"ModuleEntry\0").map_err(|x| x.to_string())?;
            let _exit: libloading::Symbol<unsafe extern "system" fn() -> bool> = lib.get(b"ModuleExit\0").map_err(|x| x.to_string())?;
            if !entry(std::ptr::null_mut()) {
                return Err(e("ModuleEntry returned false"));
            }
            println!("  ok  ModuleEntry / ModuleExit exported");
        }
        #[cfg(windows)]
        {
            let entry: libloading::Symbol<unsafe extern "system" fn() -> bool> = lib.get(b"InitDll\0").map_err(|x| x.to_string())?;
            let _exit: libloading::Symbol<unsafe extern "system" fn() -> bool> = lib.get(b"ExitDll\0").map_err(|x| x.to_string())?;
            if !entry() {
                return Err(e("InitDll returned false"));
            }
            println!("  ok  InitDll / ExitDll exported");
        }
        let get: libloading::Symbol<unsafe extern "system" fn() -> *mut IPluginFactory> =
            lib.get(b"GetPluginFactory\0").map_err(|x| x.to_string())?;
        let factory = ComPtr::from_raw(get()).ok_or("GetPluginFactory returned null")?;
        if factory.countClasses() != 2 {
            return Err(e("expected two classes"));
        }
        let mut info: PClassInfo = std::mem::zeroed();
        factory.getClassInfo(0, &mut info);
        if info.cid != stargate_vst3::PROCESSOR_CID {
            return Err(e("processor class ID differs from the recorded constant"));
        }
        factory.getClassInfo(1, &mut info);
        if info.cid != stargate_vst3::CONTROLLER_CID {
            return Err(e("controller class ID differs from the recorded constant"));
        }
        println!("  ok  GetPluginFactory: 2 classes with the recorded class IDs");
        let factory2 = factory.cast::<IPluginFactory2>().ok_or("no IPluginFactory2")?;
        for index in 0..2 {
            let mut info2: PClassInfo2 = std::mem::zeroed();
            if factory2.getClassInfo2(index, &mut info2) != kResultOk {
                return Err(e("getClassInfo2 failed"));
            }
            let reported: String = info2.version.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
            if reported != version {
                return Err(format!("class {index} reports version {reported:?}, expected {version}"));
            }
        }
        println!("  ok  both classes report version {version}");
        drop(factory2);
        let mut obj: *mut c_void = std::ptr::null_mut();
        let iid = std::ptr::from_ref(&IComponent::IID).cast();
        if factory.createInstance(stargate_vst3::PROCESSOR_CID.as_ptr(), iid, &mut obj) != kResultOk {
            return Err(e("createInstance(processor) failed"));
        }
        let component = ComPtr::from_raw(obj as *mut IComponent).ok_or("null component")?;
        let processor = component.cast::<IAudioProcessor>().ok_or("no IAudioProcessor")?;
        component.initialize(std::ptr::null_mut());
        let (mut i, mut o) = (SpeakerArr::kStereo, SpeakerArr::kStereo);
        if processor.setBusArrangements(&mut i, 1, &mut o, 1) != kResultTrue {
            return Err(e("stereo arrangement refused"));
        }
        if processor.getLatencySamples() != 0 || processor.getTailSamples() != 0 {
            return Err(e("latency or tail is not zero"));
        }
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: BLOCK as i32,
            sampleRate: FS,
        };
        if processor.setupProcessing(&mut setup) != kResultOk
            || component.setActive(1) != kResultOk
            || processor.setProcessing(1) != kResultOk
        {
            return Err(e("activation failed"));
        }
        let input = test_input();
        let mut out = [vec![0.0f32; FRAMES], vec![0.0f32; FRAMES]];
        for pos in (0..FRAMES).step_by(BLOCK) {
            let (mut il, mut ir) = (input[0][pos..pos + BLOCK].to_vec(), input[1][pos..pos + BLOCK].to_vec());
            let mut in_ptrs = [il.as_mut_ptr(), ir.as_mut_ptr()];
            let mut out_ptrs = [out[0][pos..].as_mut_ptr(), out[1][pos..].as_mut_ptr()];
            let mut ib = AudioBusBuffers {
                numChannels: 2,
                silenceFlags: 0,
                __field0: AudioBusBuffers__type0 { channelBuffers32: in_ptrs.as_mut_ptr() },
            };
            let mut ob = AudioBusBuffers {
                numChannels: 2,
                silenceFlags: 0,
                __field0: AudioBusBuffers__type0 { channelBuffers32: out_ptrs.as_mut_ptr() },
            };
            let mut data = ProcessData {
                processMode: 0,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
                numSamples: BLOCK as i32,
                numInputs: 1,
                numOutputs: 1,
                inputs: &mut ib,
                outputs: &mut ob,
                inputParameterChanges: std::ptr::null_mut(),
                outputParameterChanges: std::ptr::null_mut(),
                inputEvents: std::ptr::null_mut(),
                outputEvents: std::ptr::null_mut(),
                processContext: std::ptr::null_mut(),
            };
            if processor.process(&mut data) != kResultOk {
                return Err(e("process failed"));
            }
        }
        processor.setProcessing(0);
        component.setActive(0);
        component.terminate();
        if !same_bits(&out, &input) {
            return Err(e("the output is not the input bit for bit"));
        }
        println!("  ok  latency 0, tail 0; processed {FRAMES} frames of arbitrary bit patterns: output = input, bit for bit");
        drop(processor);
        drop(component);
        drop(factory);
        drop(lib);
    }
    Ok(())
}

fn files_under(dir: &Path, base: &Path, out: &mut Vec<String>) -> Result<(), String> {
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.is_dir() {
            files_under(&p, base, out)?;
        } else {
            out.push(p.strip_prefix(base).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

/// A whole package as a user receives it: the folder is named for the
/// version and platform, holds exactly the expected files, and every file
/// matches its checksum. Returns the CLAP file and the VST3 bundle.
fn check_package(dir: &Path, version: &str) -> Result<(PathBuf, PathBuf), String> {
    use sha2::{Digest, Sha256};
    let (platform, inner) = if cfg!(windows) {
        ("windows", "Stargate.vst3/Contents/x86_64-win/Stargate.vst3")
    } else {
        ("linux", "Stargate.vst3/Contents/x86_64-linux/Stargate.so")
    };
    let want_name = format!("stargate-{version}-{platform}-x86_64");
    let name = dir.file_name().and_then(|n| n.to_str()).ok_or("bad package path")?;
    if name != want_name {
        return Err(format!("the package folder is `{name}`, expected `{want_name}`"));
    }
    let mut files = Vec::new();
    files_under(dir, dir, &mut files)?;
    files.sort();
    let mut expected = vec!["INSTALL.txt", "LICENSE", "SHA256SUMS", "Stargate.clap", inner, "THIRD-PARTY-NOTICES.md"];
    expected.sort();
    if files != expected {
        return Err(format!("the package holds {files:?}, expected exactly {expected:?}"));
    }
    let sums = std::fs::read_to_string(dir.join("SHA256SUMS")).map_err(|e| e.to_string())?;
    let mut listed = Vec::new();
    for line in sums.lines() {
        let (hash, path) = line.split_once("  ").ok_or(format!("malformed SHA256SUMS line `{line}`"))?;
        let bytes = std::fs::read(dir.join(path)).map_err(|e| format!("{path}: {e}"))?;
        let actual: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        if actual != hash {
            return Err(format!("{path} does not match its checksum"));
        }
        listed.push(path.to_owned());
    }
    listed.sort();
    let mut payload: Vec<String> = files.iter().filter(|f| *f != "SHA256SUMS").cloned().collect();
    payload.sort();
    if listed != payload {
        return Err(format!("SHA256SUMS lists {listed:?}, the payload is {payload:?}"));
    }
    println!("PKG   {}: exactly the expected files, every checksum matches", dir.display());
    Ok((dir.join("Stargate.clap"), dir.join("Stargate.vst3")))
}

pub fn smoke(args: &crate::Args) -> Result<(), String> {
    // The version the binaries must report: the release version when given,
    // otherwise this workspace's.
    let version = args.get("expect-version").unwrap_or_else(|| sg_core::VERSION.to_owned());
    let (mut clap, mut vst3) = (args.get("clap"), args.get("vst3"));
    if let Some(dir) = args.get("package") {
        let (c, v) = check_package(Path::new(&dir), &version)?;
        clap = Some(c.to_string_lossy().into_owned());
        vst3 = Some(v.to_string_lossy().into_owned());
    }
    if clap.is_none() && vst3.is_none() {
        return Err("give --package <dir>, or --clap <file> and/or --vst3 <bundle or file>".into());
    }
    if let Some(p) = clap {
        smoke_clap(Path::new(&p), &version)?;
    }
    if let Some(p) = vst3 {
        smoke_vst3(Path::new(&p), &version)?;
    }
    println!("ABI smoke test passed");
    Ok(())
}
