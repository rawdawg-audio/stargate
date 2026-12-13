//! SG-01/02/12 at the CLAP ABI: the built plugin library is loaded through
//! its real `clap_entry` (dlopen) and driven by a small clack host. The
//! allocation test links the same entry in-process so the plugin's heap
//! activity goes through this test's counting allocator.
#![allow(clippy::unnecessary_mut_passed)]

use clack_extensions::audio_ports::{AudioPortFlags, AudioPortInfoBuffer, AudioPortType, PluginAudioPorts};
use clack_extensions::latency::PluginLatency;
use clack_extensions::params::{
    HostParams, HostParamsImplMainThread, HostParamsImplShared, ParamClearFlags, ParamInfoBuffer, ParamInfoFlags, ParamRescanFlags,
    PluginParams,
};
use clack_extensions::state::{HostState, HostStateImpl, PluginState};
use clack_extensions::tail::{HostTail, HostTailImpl, PluginTail, TailLength};
use clack_host::events::event_types::ParamValueEvent;
use clack_host::events::io::EventBuffer;
use clack_host::events::Pckn;
use clack_host::prelude::*;
use clack_host::utils::ClapId;
use sg_core::params::{ParamId, DESCRIPTORS, PARAM_COUNT};
use sg_core::state::PluginState as SgState;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[path = "../../../test-support/alloc_guard.rs"]
mod alloc_guard;
#[path = "../../../test-support/signals.rs"]
mod signals;

#[global_allocator]
static ALLOC: alloc_guard::Counting = alloc_guard::Counting;

#[derive(Default)]
struct Counters {
    callbacks: AtomicU32,
    flushes: AtomicU32,
    dirty: AtomicU32,
    rescans: AtomicU32,
}

struct HostShared(Arc<Counters>);

impl<'a> SharedHandler<'a> for HostShared {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {
        self.0.callbacks.fetch_add(1, Ordering::Relaxed);
    }
}

impl HostParamsImplShared for HostShared {
    fn request_flush(&self) {
        self.0.flushes.fetch_add(1, Ordering::Relaxed);
    }
}

struct HostMain(Arc<Counters>);

impl<'a> MainThreadHandler<'a> for HostMain {}

impl HostParamsImplMainThread for HostMain {
    fn rescan(&self, _flags: ParamRescanFlags) {
        self.0.rescans.fetch_add(1, Ordering::Relaxed);
    }
    fn clear(&self, _param_id: ClapId, _flags: ParamClearFlags) {}
}

impl HostStateImpl for HostMain {
    fn mark_dirty(&self) {
        self.0.dirty.fetch_add(1, Ordering::Relaxed);
    }
}

struct HostAudio;

impl<'a> AudioProcessorHandler<'a> for HostAudio {}

impl HostTailImpl for HostAudio {
    fn changed(&mut self) {}
}

struct TestHost;

impl HostHandlers for TestHost {
    type Shared<'a> = HostShared;
    type MainThread<'a> = HostMain;
    type AudioProcessor<'a> = HostAudio;

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &Self::Shared<'_>) {
        builder.register::<HostParams>().register::<HostState>().register::<HostTail>();
    }
}

fn library_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let path = exe.parent().unwrap().join(if cfg!(windows) { "stargate_clap.dll" } else { "libstargate_clap.so" });
    assert!(path.is_file(), "plugin library not found at {}", path.display());
    path
}

fn load_entry() -> PluginEntry {
    // SAFETY: loads this repository's own freshly built CLAP library.
    unsafe { PluginEntry::load(library_path()) }.expect("clap_entry must load")
}

struct Instance {
    counters: Arc<Counters>,
    plugin: PluginInstance<TestHost>,
}

fn instantiate(entry: &PluginEntry) -> Instance {
    let counters = Arc::new(Counters::default());
    let info = HostInfo::new("sg-test-host", "stargate", "https://example.invalid", "0.0.0").unwrap();
    let id = CString::new(sg_core::CLAP_ID).unwrap();
    let (c1, c2) = (counters.clone(), counters.clone());
    let plugin = PluginInstance::<TestHost>::new(move |_| HostShared(c1), move |_| HostMain(c2), entry, &id, &info).expect("create plugin");
    Instance { counters, plugin }
}

fn config(rate: f64, max: u32) -> PluginAudioConfiguration {
    PluginAudioConfiguration { sample_rate: rate, min_frames_count: 1, max_frames_count: max }
}

/// Plays `input` through the processor in blocks of the given sizes (cycled)
/// with separate input and output buffers, delivering `events` (sample,
/// id, plain) at their offsets. Returns the output and every status.
fn run(
    proc_: &mut StartedPluginAudioProcessor<TestHost>,
    input: &[Vec<f32>; 2],
    events: &[(usize, ParamId, f64)],
    blocks: &[usize],
) -> ([Vec<f32>; 2], Vec<ProcessStatus>) {
    let n = input[0].len();
    let mut out = [vec![0.0f32; n], vec![0.0f32; n]];
    let mut in_ports = AudioPorts::with_capacity(2, 1);
    let mut out_ports = AudioPorts::with_capacity(2, 1);
    let mut statuses = Vec::new();
    let (mut pos, mut b, mut next) = (0usize, 0usize, 0usize);
    while pos < n {
        let len = blocks[b % blocks.len()].min(n - pos);
        b += 1;
        let mut ev = EventBuffer::new();
        while next < events.len() && events[next].0 < pos + len {
            let (at, id, plain) = events[next];
            ev.push(&ParamValueEvent::new((at - pos) as u32, ClapId::new(id.id()), Pckn::match_all(), plain));
            next += 1;
        }
        let mut out_ev = EventBuffer::new();
        let (mut il, mut ir) = (input[0][pos..pos + len].to_vec(), input[1][pos..pos + len].to_vec());
        let (ol, or) = out.split_at_mut(1);
        let in_audio = in_ports.with_input_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_input_only([InputChannel::variable(&mut il), InputChannel::variable(&mut ir)]),
        }]);
        let mut out_audio = out_ports.with_output_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_output_only([&mut ol[0][pos..pos + len], &mut or[0][pos..pos + len]]),
        }]);
        let status = proc_
            .process(&in_audio, &mut out_audio, &InputEvents::from_buffer(&ev), &mut OutputEvents::from_buffer(&mut out_ev), None, None)
            .expect("process must succeed");
        statuses.push(status);
        pos += len;
    }
    (out, statuses)
}

fn assert_bit_exact(input: &[Vec<f32>; 2], output: &[Vec<f32>; 2], what: &str) {
    for ch in 0..2 {
        for (i, (a, b)) in input[ch].iter().zip(&output[ch]).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{what}: channel {ch} sample {i}: {:#010x} became {:#010x}", a.to_bits(), b.to_bits());
        }
    }
}

/// Automation of every parameter, including out-of-range, non-finite and
/// bypass toggles, at hostile offsets (several at the same sample).
fn hostile_events(n: usize, seed: u64) -> Vec<(usize, ParamId, f64)> {
    let mut rng = signals::Rng::new(seed);
    let mut ev = Vec::new();
    for k in 0..400 {
        let at = (rng.next() as usize) % n;
        let id = ParamId::ALL[k % PARAM_COUNT];
        let d = id.desc();
        let v = match k % 7 {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => d.max * 10.0,
            3 => -1.0e9,
            _ => d.min + (d.max - d.min) * rng.unit(),
        };
        ev.push((at, id, v));
        if k % 13 == 0 {
            ev.push((at, ParamId::Bypass, (k % 2) as f64));
        }
    }
    ev.sort_by_key(|e| e.0);
    ev
}

#[test]
fn entry_factory_and_descriptor_have_the_stable_identity() {
    let entry = load_entry();
    let factory = entry.get_plugin_factory().expect("plugin factory");
    let descriptors: Vec<_> = factory.plugin_descriptors().collect();
    assert_eq!(descriptors.len(), 1, "exactly one plugin in the bundle");
    let d = &descriptors[0];
    assert_eq!(d.id().unwrap().to_str().unwrap(), "com.leo-aa88.stargate");
    assert_eq!(d.name().unwrap().to_str().unwrap(), "Stargate");
    assert_eq!(d.vendor().unwrap().to_str().unwrap(), sg_core::VENDOR);
    assert_eq!(d.version().unwrap().to_str().unwrap(), sg_core::VERSION);
    let features: Vec<String> = d.features().map(|f| f.to_str().unwrap().to_owned()).collect();
    for f in ["audio-effect", "analyzer", "stereo"] {
        assert!(features.iter().any(|x| x == f), "missing feature {f}: {features:?}");
    }
    assert!(!features.iter().any(|f| f == "instrument"));
    // Never a sibling's identity.
    for sibling in ["com.leo-aa88.event-horizon", "com.leo-aa88.mandelbrot"] {
        assert_ne!(d.id().unwrap().to_str().unwrap(), sibling);
    }
    let info = HostInfo::new("h", "v", "https://example.invalid", "0").unwrap();
    let wrong = CString::new("com.example.not-this").unwrap();
    assert!(PluginInstance::<TestHost>::new(|_| HostShared(Default::default()), |_| HostMain(Default::default()), &entry, &wrong, &info)
        .is_err());
}

#[test]
fn ports_parameters_latency_and_tail_match_the_schema() {
    let entry = load_entry();
    let mut inst = instantiate(&entry);
    let mut handle = inst.plugin.plugin_handle();
    let ports = handle.get_extension::<PluginAudioPorts>().expect("audio-ports extension");
    for is_input in [true, false] {
        assert_eq!(ports.count(&mut handle, is_input), 1);
        let mut buf = AudioPortInfoBuffer::new();
        let info = ports.get(&mut handle, 0, is_input, &mut buf).expect("port info");
        assert_eq!(info.channel_count, 2);
        assert!(info.flags.contains(AudioPortFlags::IS_MAIN));
        assert!(!info.flags.contains(AudioPortFlags::SUPPORTS_64BITS), "64-bit processing is declined explicitly");
        assert_eq!(info.port_type, Some(AudioPortType::STEREO));
        assert_eq!(info.in_place_pair, Some(ClapId::new(0)));
        assert!(ports.get(&mut handle, 1, is_input, &mut buf).is_none());
    }
    assert_eq!(handle.get_extension::<PluginLatency>().expect("latency").get(&mut handle), 0);
    let params = handle.get_extension::<PluginParams>().expect("params extension");
    assert_eq!(params.count(&mut handle) as usize, PARAM_COUNT);
    let mut bypass = 0;
    for (i, d) in DESCRIPTORS.iter().enumerate() {
        let mut buf = ParamInfoBuffer::new();
        let info = params.get_info(&mut handle, i as u32, &mut buf).expect("param info");
        assert_eq!(info.id.get(), d.id.id(), "{}", d.key);
        assert_eq!(info.id.get(), i as u32 + 1, "TDD IDs are 1..24");
        assert_eq!((info.min_value, info.max_value, info.default_value), (d.min, d.max, d.default), "{}", d.key);
        assert!(info.flags.contains(ParamInfoFlags::IS_AUTOMATABLE), "{}", d.key);
        assert_eq!(info.flags.contains(ParamInfoFlags::IS_STEPPED), d.is_stepped(), "{}", d.key);
        if info.flags.contains(ParamInfoFlags::IS_BYPASS) {
            bypass += 1;
            assert_eq!(d.id, ParamId::Bypass);
        }
        assert_eq!(params.get_value(&mut handle, info.id), Some(d.default), "{}", d.key);
        let mut text = [0u8; 128];
        let shown = params.value_to_text(&mut handle, info.id, d.default, &mut text).expect("value_to_text");
        let shown = std::str::from_utf8(shown).unwrap().to_owned();
        assert_eq!(shown, d.format_plain(d.default), "{}", d.key);
        let back = params.text_to_value(&mut handle, info.id, &CString::new(shown.clone()).unwrap()).expect("text_to_value");
        assert!((back - d.default).abs() <= (d.max - d.min) * 0.01, "{} {shown} -> {back}", d.key);
    }
    assert_eq!(bypass, 1, "exactly one bypass parameter");
    assert_eq!(params.get_value(&mut handle, ClapId::new(0)), None);
    assert_eq!(params.get_value(&mut handle, ClapId::new(33)), None);
    let stopped = inst.plugin.activate(|_, _| HostAudio, config(48_000.0, 512)).unwrap();
    let mut started = stopped.start_processing().unwrap();
    let input = signals::impulse_pair(512);
    let (out, statuses) = run(&mut started, &input, &[], &[512]);
    assert_bit_exact(&input, &out, "impulse");
    assert!(statuses.iter().all(|s| *s == ProcessStatus::ContinueIfNotQuiet), "a passthrough never asks to be kept awake: {statuses:?}");
    let mut h = started.plugin_handle();
    assert_eq!(h.get_extension::<PluginTail>().expect("tail extension").get(&mut h), TailLength::Finite(0), "no audio tail");
    inst.plugin.deactivate(started.stop_processing());
}

#[test]
fn audio_is_bit_exact_for_every_pattern_block_size_rate_and_automation() {
    let entry = load_entry();
    let n = 48_000;
    let inputs = [
        ("impulse", signals::impulse_pair(n)),
        ("sine", signals::sine_pair(n, 48_000.0, 1000.0, 1.0)),
        ("antiphase", signals::antiphase_pair(n, 48_000.0, 220.0)),
        ("random bit patterns incl. NaN payloads, ±0, ±inf, subnormals", signals::random_bits_pair(n, 7)),
    ];
    let blocks: [&[usize]; 7] = [&[1], &[17], &[64], &[128], &[256], &[1024], &[3, 1, 511, 64, 1000, 7, 2048, 13]];
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        for (name, input) in &inputs {
            for (k, b) in blocks.iter().enumerate() {
                let mut inst = instantiate(&entry);
                let stopped = inst.plugin.activate(|_, _| HostAudio, config(rate, 4096)).unwrap();
                let mut started = stopped.start_processing().unwrap();
                let events = hostile_events(n, k as u64 + rate as u64);
                let (out, _) = run(&mut started, input, &events, b);
                assert_bit_exact(input, &out, &format!("{name} at {rate} Hz, blocks {b:?}"));
                started.reset();
                let (out, _) = run(&mut started, input, &[], b);
                assert_bit_exact(input, &out, &format!("{name} at {rate} Hz after reset"));
                inst.plugin.deactivate(started.stop_processing());
            }
        }
    }
}

#[test]
fn host_automation_reaches_the_parameters_last_event_wins_and_hostile_values_are_ignored() {
    let entry = load_entry();
    let mut inst = instantiate(&entry);
    let stopped = inst.plugin.activate(|_, _| HostAudio, config(48_000.0, 1024)).unwrap();
    let mut started = stopped.start_processing().unwrap();
    let input = signals::sine_pair(1024, 48_000.0, 440.0, 0.5);
    let events = [
        (10, ParamId::Hue, 100.0),
        (10, ParamId::Hue, 120.0),
        (20, ParamId::Scene, 6.0),
        (30, ParamId::Zoom, f64::NAN),
        (40, ParamId::Exposure, 99.0),
        (50, ParamId::Seed, 1234.4),
    ];
    let (out, _) = run(&mut started, &input, &events, &[1024]);
    assert_bit_exact(&input, &out, "automated block");
    let mut h = inst.plugin.plugin_handle();
    let params = h.get_extension::<PluginParams>().unwrap();
    let get = |h: &mut PluginMainThreadHandle, id: ParamId| params.get_value(h, ClapId::new(id.id())).unwrap();
    assert_eq!(get(&mut h, ParamId::Hue), 120.0, "the last event at the same position wins");
    assert_eq!(get(&mut h, ParamId::Scene), 6.0);
    assert_eq!(get(&mut h, ParamId::Zoom), 1.0, "a non-finite value is ignored");
    assert_eq!(get(&mut h, ParamId::Exposure), 3.0, "out of range is clamped");
    assert_eq!(get(&mut h, ParamId::Seed), 1234.0, "integers are rounded");
    inst.plugin.deactivate(started.stop_processing());
}

#[test]
fn processing_through_the_abi_does_not_allocate() {
    // The plugin is linked into this test binary (same entry point, same
    // code) so that its allocations go through the counting allocator.
    // SAFETY: `clap_entry` is this crate's own valid CLAP entry descriptor.
    let entry = unsafe { PluginEntry::load_from_raw(&stargate_clap::clap_entry, &CString::new("/in-process/stargate.clap").unwrap()) }
        .expect("in-process entry");
    let mut inst = instantiate(&entry);
    let stopped = inst.plugin.activate(|_, _| HostAudio, config(48_000.0, 1024)).unwrap();
    let mut started = stopped.start_processing().unwrap();
    let n = 1024;
    let src = signals::random_bits_pair(n, 3);
    let (mut il, mut ir) = (src[0].clone(), src[1].clone());
    let (mut ol, mut or) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut in_ports = AudioPorts::with_capacity(2, 1);
    let mut out_ports = AudioPorts::with_capacity(2, 1);
    let mut ev = EventBuffer::with_capacity(256);
    let mut out_ev = EventBuffer::with_capacity(256);
    let mut total = alloc_guard::HeapUse::NONE;
    for block in 0..200 {
        ev.clear();
        out_ev.clear();
        for k in 0..32 {
            let id = ParamId::ALL[(block + k) % PARAM_COUNT];
            let v = if k % 5 == 0 { f64::NAN } else { id.desc().max };
            ev.push(&ParamValueEvent::new((k * 31) as u32, ClapId::new(id.id()), Pckn::match_all(), v));
        }
        let in_audio = in_ports.with_input_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_input_only([InputChannel::variable(&mut il), InputChannel::variable(&mut ir)]),
        }]);
        let mut out_audio = out_ports.with_output_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_output_only([&mut ol[..], &mut or[..]]),
        }]);
        let in_events = InputEvents::from_buffer(&ev);
        let mut out_events = OutputEvents::from_buffer(&mut out_ev);
        let (status, heap) = alloc_guard::guarded(|| started.process(&in_audio, &mut out_audio, &in_events, &mut out_events, None, None));
        status.expect("process");
        total = alloc_guard::HeapUse { allocs: total.allocs + heap.allocs, frees: total.frees + heap.frees };
    }
    let (_, heap) = alloc_guard::guarded(|| started.reset());
    assert_eq!(heap, alloc_guard::HeapUse::NONE, "reset allocated");
    assert_eq!(total, alloc_guard::HeapUse::NONE, "process allocated or freed on the audio thread");
    assert_bit_exact(&[il, ir], &[ol, or], "last in-process block");
    inst.plugin.deactivate(started.stop_processing());
}

fn save(inst: &mut Instance) -> Vec<u8> {
    let mut handle = inst.plugin.plugin_handle();
    let state = handle.get_extension::<PluginState>().expect("state extension");
    let mut bytes = Vec::new();
    state.save(&mut handle, &mut bytes).expect("state.save");
    bytes
}

fn load(inst: &mut Instance, bytes: &[u8]) -> bool {
    let mut handle = inst.plugin.plugin_handle();
    let state = handle.get_extension::<PluginState>().unwrap();
    state.load(&mut handle, &mut std::io::Cursor::new(bytes)).is_ok()
}

fn value(inst: &mut Instance, id: ParamId) -> f64 {
    let mut handle = inst.plugin.plugin_handle();
    let params = handle.get_extension::<PluginParams>().unwrap();
    params.get_value(&mut handle, ClapId::new(id.id())).unwrap()
}

#[test]
fn state_roundtrips_between_instances_and_bad_documents_are_rejected_atomically() {
    let entry = load_entry();
    let mut a = instantiate(&entry);
    let preset = sg_core::presets::find("The Fourth Coordinate").unwrap().preset();
    let mut doc = SgState { params: preset.params, routes: preset.routes, ..Default::default() };
    doc.prefs.quality = sg_core::state::Quality::High;
    assert!(load(&mut a, &doc.to_bytes()));
    assert!(a.counters.rescans.load(Ordering::Relaxed) > 0, "the host is told to re-read the values");
    let saved = save(&mut a);
    assert_eq!(SgState::from_bytes(&saved).unwrap(), doc, "saved state equals the loaded document");
    let mut b = instantiate(&entry);
    assert!(load(&mut b, &saved));
    assert_eq!(save(&mut b), saved, "same bytes in a second instance");
    assert_eq!(value(&mut b, ParamId::Scene), 6.0);

    let good = String::from_utf8(saved.clone()).unwrap();
    let bad: Vec<Vec<u8>> = vec![
        good.replace("com.leo-aa88.stargate", "com.leo-aa88.mandelbrot").into_bytes(),
        good.replace("\"version\":2", "\"version\":9").into_bytes(),
        good.replace("\"hue\":", "\"hue\":\"x\",\"z\":").into_bytes(),
        good.as_bytes()[..good.len() / 2].to_vec(),
        vec![b'{'; sg_core::state::MAX_STATE_BYTES + 10],
        b"not json".to_vec(),
    ];
    for doc in bad {
        assert!(!load(&mut b, &doc), "a bad document was accepted");
        assert_eq!(save(&mut b), saved, "a rejected document changed the state");
    }
}

#[test]
fn unsupported_configurations_are_refused_and_supported_rates_activate() {
    let entry = load_entry();
    for rate in [500.0, 1_000_000.0, 0.0, f64::NAN] {
        let mut inst = instantiate(&entry);
        assert!(inst.plugin.activate(|_, _| HostAudio, config(rate, 256)).is_err(), "sample rate {rate} was accepted");
    }
    for rate in [8_000.0, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 384_000.0] {
        let mut inst = instantiate(&entry);
        for _ in 0..2 {
            let stopped = inst.plugin.activate(|_, _| HostAudio, config(rate, 8192)).unwrap_or_else(|e| panic!("{rate}: {e}"));
            inst.plugin.deactivate(stopped);
        }
    }
}

#[test]
fn instances_are_isolated() {
    let entry = load_entry();
    let mut a = instantiate(&entry);
    let mut b = instantiate(&entry);
    let sa = a.plugin.activate(|_, _| HostAudio, config(48_000.0, 256)).unwrap();
    let sb = b.plugin.activate(|_, _| HostAudio, config(48_000.0, 256)).unwrap();
    let (mut pa, mut pb) = (sa.start_processing().unwrap(), sb.start_processing().unwrap());
    let ia = signals::sine_pair(4096, 48_000.0, 100.0, 0.9);
    let ib = signals::random_bits_pair(4096, 11);
    let (oa, _) = run(&mut pa, &ia, &[(0, ParamId::Hue, 10.0)], &[256]);
    let (ob, _) = run(&mut pb, &ib, &[(0, ParamId::Hue, 300.0)], &[256]);
    assert_bit_exact(&ia, &oa, "instance a");
    assert_bit_exact(&ib, &ob, "instance b");
    assert_eq!(value(&mut a, ParamId::Hue), 10.0);
    assert_eq!(value(&mut b, ParamId::Hue), 300.0);
    a.plugin.deactivate(pa.stop_processing());
    b.plugin.deactivate(pb.stop_processing());
}

/// CO-11 / ADR 0005: a version-1 session of release v0.2.0 loads through the
/// CLAP state extension with its own values, the Legacy response and no
/// extension, and is saved back as version 2 without loss.
#[test]
fn a_release_v1_session_loads_unchanged_and_resaves_as_version_2() {
    let entry = load_entry();
    let mut a = instantiate(&entry);
    let v1 =
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/v1/state-high-index.json")).unwrap();
    assert!(load(&mut a, &v1));
    assert_eq!(value(&mut a, ParamId::Scene), 12.0);
    assert_eq!(value(&mut a, ParamId::Palette), 7.0);
    assert_eq!(value(&mut a, ParamId::Responsiveness), 0.4);
    assert_eq!(value(&mut a, ParamId::SceneExtension), 0.0);
    assert_eq!(value(&mut a, ParamId::PaletteExtension), 0.0);
    assert_eq!(value(&mut a, ParamId::ResponseProfile), 0.0, "a release session keeps the Legacy response");
    assert_eq!(value(&mut a, ParamId::Saturation), 100.0);
    let saved = save(&mut a);
    let doc = SgState::from_bytes(&saved).unwrap();
    assert!(String::from_utf8_lossy(&saved).contains("\"version\":2"));
    let original = SgState::from_bytes(&v1).unwrap();
    assert_eq!(doc, original, "nothing lost or changed in the round trip");
}
