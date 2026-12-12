//! SG-01/02/12 at the VST3 ABI: the built module is loaded with `dlopen`,
//! its factory is obtained from the exported `GetPluginFactory`, and the
//! processor and controller are driven through their COM interfaces by a
//! small host written in this file (adapted from Event Horizon's
//! `eh13_vst3_abi.rs`, same owner and licence).
#![allow(clippy::unnecessary_cast)] // binding integer types differ per platform
#![allow(non_snake_case)]

use sg_core::params::{ParamId, DESCRIPTORS, PARAM_COUNT};
use sg_core::state::PluginState;
use stargate_vst3::{CONTROLLER_CID, PROCESSOR_CID, SUBCATEGORIES};
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CStr};
use std::path::PathBuf;
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper, Interface};

#[path = "../../../test-support/alloc_guard.rs"]
mod alloc_guard;

#[path = "../../../test-support/signals.rs"]
mod signals;

#[global_allocator]
static ALLOC: alloc_guard::Counting = alloc_guard::Counting;

// ---- Host-side objects ------------------------------------------------------

/// In-memory `IBStream`.
struct MemStream {
    data: RefCell<Vec<u8>>,
    pos: Cell<usize>,
}

impl Class for MemStream {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for MemStream {
    unsafe fn read(&self, buffer: *mut c_void, numBytes: int32, numBytesRead: *mut int32) -> tresult {
        let data = self.data.borrow();
        let n = (numBytes.max(0) as usize).min(data.len() - self.pos.get());
        // SAFETY: the plugin passes a buffer of at least `numBytes` bytes.
        unsafe { std::ptr::copy_nonoverlapping(data[self.pos.get()..].as_ptr(), buffer as *mut u8, n) };
        self.pos.set(self.pos.get() + n);
        if !numBytesRead.is_null() {
            // SAFETY: checked for null.
            unsafe { *numBytesRead = n as int32 };
        }
        kResultOk
    }
    unsafe fn write(&self, buffer: *mut c_void, numBytes: int32, numBytesWritten: *mut int32) -> tresult {
        let n = numBytes.max(0) as usize;
        // SAFETY: the plugin passes a buffer of `numBytes` readable bytes.
        let src = unsafe { std::slice::from_raw_parts(buffer as *const u8, n) };
        self.data.borrow_mut().extend_from_slice(src);
        if !numBytesWritten.is_null() {
            // SAFETY: checked for null.
            unsafe { *numBytesWritten = n as int32 };
        }
        kResultOk
    }
    unsafe fn seek(&self, _pos: int64, _mode: int32, _result: *mut int64) -> tresult {
        kNotImplemented
    }
    unsafe fn tell(&self, _pos: *mut int64) -> tresult {
        kNotImplemented
    }
}

fn stream(bytes: &[u8]) -> (ComWrapper<MemStream>, ComPtr<IBStream>) {
    let w = ComWrapper::new(MemStream { data: RefCell::new(bytes.to_vec()), pos: Cell::new(0) });
    let p = w.to_com_ptr::<IBStream>().unwrap();
    (w, p)
}

struct Queue {
    id: u32,
    points: Vec<(i32, f64)>,
}

impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id
    }
    unsafe fn getPointCount(&self) -> int32 {
        self.points.len() as int32
    }
    unsafe fn getPoint(&self, index: int32, sampleOffset: *mut int32, value: *mut ParamValue) -> tresult {
        match self.points.get(index as usize) {
            Some((o, v)) => {
                // SAFETY: the plugin passes valid out-pointers.
                unsafe {
                    *sampleOffset = *o;
                    *value = *v;
                }
                kResultOk
            }
            None => kResultFalse,
        }
    }
    unsafe fn addPoint(&self, _sampleOffset: int32, _value: ParamValue, _index: *mut int32) -> tresult {
        kNotImplemented
    }
}

struct Changes {
    queues: Vec<ComPtr<IParamValueQueue>>,
}

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        self.queues.len() as int32
    }
    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        self.queues.get(index as usize).map(|q| q.as_ptr()).unwrap_or(std::ptr::null_mut())
    }
    unsafe fn addParameterData(&self, _id: *const ParamID, _index: *mut int32) -> *mut IParamValueQueue {
        // Like rawDAWg: output parameter changes are not accepted.
        std::ptr::null_mut()
    }
}

// ---- Loading ------------------------------------------------------------------

fn library_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let name = if cfg!(windows) { "stargate_vst3.dll" } else { "libstargate_vst3.so" };
    let path = exe.parent().unwrap().join(name);
    assert!(path.is_file(), "plugin module not found at {}", path.display());
    path
}

struct Module {
    factory: ComPtr<IPluginFactory>,
    _lib: libloading::Library,
}

fn load_module() -> Module {
    // SAFETY: loads this repository's own freshly built VST3 module and
    // calls its documented entry points with the documented signatures.
    unsafe {
        let lib = libloading::Library::new(library_path()).expect("module must load");
        #[cfg(target_os = "linux")]
        {
            let entry: libloading::Symbol<unsafe extern "system" fn(*mut c_void) -> bool> =
                lib.get(b"ModuleEntry\0").expect("ModuleEntry export");
            // rawDAWg passes NULL here; the module must not depend on the handle.
            assert!(entry(std::ptr::null_mut()));
            let _exit: libloading::Symbol<unsafe extern "system" fn() -> bool> = lib.get(b"ModuleExit\0").expect("ModuleExit export");
        }
        #[cfg(target_os = "windows")]
        {
            let entry: libloading::Symbol<unsafe extern "system" fn() -> bool> = lib.get(b"InitDll\0").expect("InitDll export");
            assert!(entry());
            let _exit: libloading::Symbol<unsafe extern "system" fn() -> bool> = lib.get(b"ExitDll\0").expect("ExitDll export");
        }
        let get: libloading::Symbol<unsafe extern "system" fn() -> *mut IPluginFactory> =
            lib.get(b"GetPluginFactory\0").expect("GetPluginFactory export");
        let factory = ComPtr::from_raw(get()).expect("factory");
        Module { factory, _lib: lib }
    }
}

fn iid<I: Interface>() -> FIDString {
    std::ptr::from_ref(&I::IID).cast()
}

fn create<I: Interface>(factory: &ComPtr<IPluginFactory>, cid: &TUID) -> Option<ComPtr<I>> {
    let mut obj: *mut c_void = std::ptr::null_mut();
    // SAFETY: valid class and interface IDs and a valid out-pointer.
    let r = unsafe { factory.createInstance(cid.as_ptr(), iid::<I>(), &mut obj) };
    if r != kResultOk {
        return None;
    }
    // SAFETY: on success `obj` is an owned reference to the requested interface.
    unsafe { ComPtr::from_raw(obj as *mut I) }
}

fn cstr(buf: &[c_char]) -> String {
    // SAFETY: the plugin NUL-terminates every fixed string it fills.
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap().to_owned()
}

fn wstr(buf: &[TChar]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16(&buf[..end]).unwrap()
}

struct Plugin {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: ComPtr<IEditController>,
}

fn instantiate(module: &Module) -> Plugin {
    let component = create::<IComponent>(&module.factory, &PROCESSOR_CID).expect("processor instance");
    let processor = component.cast::<IAudioProcessor>().expect("IAudioProcessor");
    // The host asks the component which controller class to create.
    let mut cid: TUID = [0; 16];
    // SAFETY: valid out-pointer.
    assert_eq!(unsafe { component.getControllerClassId(&mut cid) }, kResultOk);
    assert_eq!(cid, CONTROLLER_CID);
    let controller = create::<IEditController>(&module.factory, &cid).expect("controller instance");
    // SAFETY: plain lifecycle calls with a null host context.
    unsafe {
        assert_eq!(component.initialize(std::ptr::null_mut()), kResultOk);
        assert_eq!(controller.initialize(std::ptr::null_mut()), kResultOk);
    }
    Plugin { component, processor, controller }
}

/// The activation sequence rawDAWg uses.
fn activate(p: &Plugin, rate: f64, max_block: i32) -> tresult {
    // SAFETY: valid pointers to locals; documented call order.
    unsafe {
        let (mut i, mut o) = (SpeakerArr::kStereo, SpeakerArr::kStereo);
        if p.processor.setBusArrangements(&mut i, 1, &mut o, 1) != kResultTrue {
            return kResultFalse;
        }
        if p.processor.canProcessSampleSize(SymbolicSampleSizes_::kSample32 as i32) != kResultOk {
            return kResultFalse;
        }
        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: max_block,
            sampleRate: rate,
        };
        let r = p.processor.setupProcessing(&mut setup);
        if r != kResultOk {
            return r;
        }
        assert_eq!(p.component.activateBus(MediaTypes_::kAudio as i32, BusDirections_::kInput as i32, 0, 1), kResultOk);
        assert_eq!(p.component.activateBus(MediaTypes_::kAudio as i32, BusDirections_::kOutput as i32, 0, 1), kResultOk);
        let r = p.component.setActive(1);
        if r != kResultOk {
            return r;
        }
        // rawDAWg requires exactly kResultOk here.
        assert_eq!(p.processor.setProcessing(1), kResultOk);
        kResultOk
    }
}

fn deactivate(p: &Plugin) {
    // SAFETY: plain lifecycle calls.
    unsafe {
        p.processor.setProcessing(0);
        assert_eq!(p.component.setActive(0), kResultOk);
    }
}

#[derive(Clone, Copy)]
struct Ev {
    at: usize,
    id: ParamId,
    plain: f64,
}

/// Calls `IAudioProcessor::process` once.
fn process_block(
    proc_: &ComPtr<IAudioProcessor>,
    il: &mut [f32],
    ir: &mut [f32],
    ol: *mut f32,
    or: *mut f32,
    changes: Option<&ComPtr<IParameterChanges>>,
) -> tresult {
    let n = il.len();
    let mut in_ptrs = [il.as_mut_ptr(), ir.as_mut_ptr()];
    let mut out_ptrs = [ol, or];
    let mut input = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: SILENCE_IN.with(|s| s.get()),
        __field0: AudioBusBuffers__type0 { channelBuffers32: in_ptrs.as_mut_ptr() },
    };
    let mut output =
        AudioBusBuffers { numChannels: 2, silenceFlags: 0, __field0: AudioBusBuffers__type0 { channelBuffers32: out_ptrs.as_mut_ptr() } };
    let mut data = ProcessData {
        processMode: ProcessModes_::kRealtime as i32,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: n as i32,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut input,
        outputs: &mut output,
        inputParameterChanges: changes.map(|c| c.as_ptr()).unwrap_or(std::ptr::null_mut()),
        outputParameterChanges: std::ptr::null_mut(),
        inputEvents: std::ptr::null_mut(),
        outputEvents: std::ptr::null_mut(),
        processContext: std::ptr::null_mut(),
    };
    // SAFETY: every pointer in `data` refers to a live local for the call.
    let r = unsafe { proc_.process(&mut data) };
    SILENCE_OUT.with(|s| s.set(output.silenceFlags));
    r
}

thread_local! {
    /// Input silence flags for the next block; output flags of the last.
    static SILENCE_IN: Cell<u64> = const { Cell::new(0) };
    static SILENCE_OUT: Cell<u64> = const { Cell::new(0) };
}

/// Renders a stream in blocks, delivering each event in the block that
/// contains it as a parameter queue point at its sample offset.
fn run(p: &Plugin, input: &[Vec<f32>; 2], events: &[Ev], blocks: &[usize], in_place: bool) -> [Vec<f32>; 2] {
    let n = input[0].len();
    let mut out = [vec![0.0f32; n], vec![0.0f32; n]];
    let mut pos = 0;
    let mut b = 0;
    let mut next = 0;
    while pos < n {
        let len = blocks[b % blocks.len()].min(n - pos);
        b += 1;
        // One queue per parameter, points in ascending order.
        let mut per_param: Vec<(u32, Vec<(i32, f64)>)> = Vec::new();
        while next < events.len() && events[next].at < pos + len {
            let e = events[next];
            let norm = e.id.desc().to_normalized(e.plain);
            match per_param.iter_mut().find(|(id, _)| *id == e.id.id()) {
                Some((_, pts)) => pts.push(((e.at - pos) as i32, norm)),
                None => per_param.push((e.id.id(), vec![((e.at - pos) as i32, norm)])),
            }
            next += 1;
        }
        let queues: Vec<ComPtr<IParamValueQueue>> = per_param
            .into_iter()
            .map(|(id, points)| ComWrapper::new(Queue { id, points }).to_com_ptr::<IParamValueQueue>().unwrap())
            .collect();
        let changes = ComWrapper::new(Changes { queues }).to_com_ptr::<IParameterChanges>().unwrap();
        let (ol, or) = out.split_at_mut(1);
        let r = if in_place {
            ol[0][pos..pos + len].copy_from_slice(&input[0][pos..pos + len]);
            or[0][pos..pos + len].copy_from_slice(&input[1][pos..pos + len]);
            let (lp, rp) = (ol[0][pos..].as_mut_ptr(), or[0][pos..].as_mut_ptr());
            // SAFETY: in-place processing: input and output are the same buffers.
            let (il, ir) = unsafe { (std::slice::from_raw_parts_mut(lp, len), std::slice::from_raw_parts_mut(rp, len)) };
            process_block(&p.processor, il, ir, lp, rp, Some(&changes))
        } else {
            let (mut il, mut ir) = (input[0][pos..pos + len].to_vec(), input[1][pos..pos + len].to_vec());
            process_block(&p.processor, &mut il, &mut ir, ol[0][pos..].as_mut_ptr(), or[0][pos..].as_mut_ptr(), Some(&changes))
        };
        assert_eq!(r, kResultOk, "process must return kResultOk");
        pos += len;
    }
    out
}

fn get_state(f: impl FnOnce(*mut IBStream) -> tresult) -> Vec<u8> {
    let (w, p) = stream(&[]);
    assert_eq!(f(p.as_ptr()), kResultOk);
    let bytes = w.data.borrow().clone();
    bytes
}

fn assert_bit_exact(input: &[Vec<f32>; 2], output: &[Vec<f32>; 2], what: &str) {
    for ch in 0..2 {
        for (i, (a, b)) in input[ch].iter().zip(&output[ch]).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{what}: channel {ch} sample {i}: {:#010x} became {:#010x}", a.to_bits(), b.to_bits());
        }
    }
}

fn hostile_events(n: usize, seed: u64) -> Vec<Ev> {
    let mut rng = signals::Rng::new(seed);
    let mut ev: Vec<Ev> = (0..300)
        .map(|k| {
            let id = ParamId::ALL[k % PARAM_COUNT];
            let d = id.desc();
            let plain = if k % 3 == 0 { d.max } else { d.min + (d.max - d.min) * rng.unit() };
            Ev { at: (rng.next() as usize) % n, id, plain }
        })
        .collect();
    ev.sort_by_key(|e| e.at);
    ev
}

// ---- Tests ----------------------------------------------------------------------

#[test]
fn factory_and_class_info_have_the_stable_identity() {
    let m = load_module();
    let hex = |t: &TUID| t.iter().map(|b| format!("{:02X}", *b as u8)).collect::<String>();
    // Canonical form: Linux keeps the digits in order; Windows uses the COM
    // GUID layout (first three groups byte-swapped).
    if cfg!(windows) {
        // Data1 (4 bytes), Data2 and Data3 (2 bytes each) little-endian.
        assert_eq!(hex(&PROCESSOR_CID), "2E59B2C481512C49BDAA721CAA336DBF");
        assert_eq!(hex(&CONTROLLER_CID), "EDCBDED20D64144FA19E3EB06F887975");
    } else {
        assert_eq!(hex(&PROCESSOR_CID), "C4B2592E5181492CBDAA721CAA336DBF");
        assert_eq!(hex(&CONTROLLER_CID), "D2DECBED640D4F14A19E3EB06F887975");
    }
    for sibling in [
        "7F68D91F9BEB4C7292F650C3A016EF83",
        "27C5C6402B5141BDB621C5CE6E5AABC0",
        "004143616AAF28E0B1A796E7250F1D1B",
        "637F70B6675F14204F65D500EEF03D78",
    ] {
        assert_ne!(hex(&PROCESSOR_CID), sibling);
        assert_ne!(hex(&CONTROLLER_CID), sibling);
    }
    // SAFETY: plain queries with valid out-pointers.
    unsafe {
        assert_eq!(m.factory.countClasses(), 2);
        let mut info: PFactoryInfo = std::mem::zeroed();
        assert_eq!(m.factory.getFactoryInfo(&mut info), kResultOk);
        assert_eq!(cstr(&info.vendor), sg_core::VENDOR);
        let f2 = m.factory.cast::<IPluginFactory2>().expect("IPluginFactory2");
        let mut c: PClassInfo2 = std::mem::zeroed();
        assert_eq!(f2.getClassInfo2(0, &mut c), kResultOk);
        assert_eq!(c.cid, PROCESSOR_CID);
        assert_eq!(cstr(&c.name), "Stargate");
        assert_eq!(cstr(&c.category), "Audio Module Class");
        assert_eq!(cstr(&c.subCategories), SUBCATEGORIES);
        assert!(SUBCATEGORIES.starts_with("Fx"));
        assert_eq!(cstr(&c.version), sg_core::VERSION);
        assert_eq!(f2.getClassInfo2(1, &mut c), kResultOk);
        assert_eq!(c.cid, CONTROLLER_CID);
        assert_eq!(cstr(&c.category), "Component Controller Class");
        assert_ne!(f2.getClassInfo2(2, &mut c), kResultOk);
    }
}

#[test]
fn buses_layouts_sample_size_latency_and_tail() {
    let m = load_module();
    let p = instantiate(&m);
    // SAFETY: valid pointers to locals throughout.
    unsafe {
        for dir in [BusDirections_::kInput, BusDirections_::kOutput] {
            assert_eq!(p.component.getBusCount(MediaTypes_::kAudio as i32, dir as i32), 1);
            let mut bus: BusInfo = std::mem::zeroed();
            assert_eq!(p.component.getBusInfo(MediaTypes_::kAudio as i32, dir as i32, 0, &mut bus), kResultOk);
            assert_eq!(bus.channelCount, 2);
            assert_eq!(bus.busType, BusTypes_::kMain as i32);
        }
        assert_eq!(p.component.getBusCount(MediaTypes_::kEvent as i32, BusDirections_::kInput as i32), 0, "no MIDI");
        let (mut mono, mut stereo) = (SpeakerArr::kMono, SpeakerArr::kStereo);
        assert_eq!(p.processor.setBusArrangements(&mut mono, 1, &mut stereo, 1), kResultFalse, "mono input refused");
        assert_eq!(p.processor.setBusArrangements(&mut stereo, 1, &mut mono, 1), kResultFalse, "mono output refused");
        assert_eq!(p.processor.canProcessSampleSize(SymbolicSampleSizes_::kSample64 as i32), kResultFalse, "64-bit declined");
        assert_eq!(p.processor.getLatencySamples(), 0);
        assert_eq!(p.processor.getTailSamples(), 0);
        for bad in [500.0, 1.0e6, f64::NAN] {
            let mut setup = ProcessSetup {
                processMode: 0,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
                maxSamplesPerBlock: 512,
                sampleRate: bad,
            };
            assert_ne!(p.processor.setupProcessing(&mut setup), kResultOk, "rate {bad} accepted");
        }
    }
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        assert_eq!(activate(&p, rate, 4096), kResultOk);
        deactivate(&p);
    }
}

#[test]
fn audio_is_bit_exact_separate_and_in_place_for_every_pattern_block_and_rate() {
    let m = load_module();
    let n = 24_000;
    let inputs = [
        ("impulse", signals::impulse_pair(n)),
        ("sine", signals::sine_pair(n, 48_000.0, 1000.0, 1.0)),
        ("antiphase", signals::antiphase_pair(n, 48_000.0, 220.0)),
        ("random bit patterns", signals::random_bits_pair(n, 9)),
    ];
    let blocks: [&[usize]; 7] = [&[1], &[17], &[64], &[128], &[256], &[1024], &[3, 1, 511, 64, 1000, 7, 2048, 13]];
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        for (name, input) in &inputs {
            for (k, b) in blocks.iter().enumerate() {
                for in_place in [false, true] {
                    let p = instantiate(&m);
                    assert_eq!(activate(&p, rate, 4096), kResultOk);
                    let events = hostile_events(n, k as u64);
                    let out = run(&p, input, &events, b, in_place);
                    assert_bit_exact(input, &out, &format!("{name} at {rate} Hz, blocks {b:?}, in place {in_place}"));
                    deactivate(&p);
                }
            }
        }
    }
}

#[test]
fn input_silence_flags_pass_through() {
    let m = load_module();
    let p = instantiate(&m);
    assert_eq!(activate(&p, 48_000.0, 256), kResultOk);
    let input = [vec![0.0f32; 256], vec![0.0f32; 256]];
    for flags in [0b00u64, 0b01, 0b11] {
        SILENCE_IN.with(|s| s.set(flags));
        let out = run(&p, &input, &[], &[256], false);
        assert_bit_exact(&input, &out, "silence");
        assert_eq!(SILENCE_OUT.with(|s| s.get()), flags, "output silence flags mirror the input's");
    }
    SILENCE_IN.with(|s| s.set(0));
    deactivate(&p);
}

/// The processor linked into this test (same code as the module) so that
/// its allocations are counted and its instance is visible.
fn in_process() -> (ComWrapper<stargate_vst3::Processor>, ComPtr<IComponent>, ComPtr<IAudioProcessor>) {
    let w = ComWrapper::new(stargate_vst3::Processor::new());
    let component = w.to_com_ptr::<IComponent>().unwrap();
    let processor = w.to_com_ptr::<IAudioProcessor>().unwrap();
    (w, component, processor)
}

#[test]
fn processing_does_not_allocate_and_capture_follows_the_editor_and_bypass() {
    let (w, component, processor) = in_process();
    // SAFETY: lifecycle calls as a host makes them.
    unsafe { assert_eq!(component.initialize(std::ptr::null_mut()), kResultOk) };
    let p = Plugin {
        component: component.clone(),
        processor: processor.clone(),
        controller: ComWrapper::new(stargate_vst3::Controller::new()).to_com_ptr().unwrap(),
    };
    assert_eq!(activate(&p, 48_000.0, 1024), kResultOk);
    let inst = w.instance().clone();
    let src = signals::random_bits_pair(1024, 21);
    let (mut il, mut ir) = (src[0].clone(), src[1].clone());
    let (mut ol, mut or) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let queues: Vec<ComPtr<IParamValueQueue>> = ParamId::ALL
        .iter()
        .map(|id| ComWrapper::new(Queue { id: id.id(), points: vec![(5, 1.0), (900, 0.25)] }).to_com_ptr::<IParamValueQueue>().unwrap())
        .collect();
    let changes = ComWrapper::new(Changes { queues }).to_com_ptr::<IParameterChanges>().unwrap();
    let mut total = alloc_guard::HeapUse::NONE;
    // Capture off (no editor): nothing captured.
    let mut step = |active: bool, total: &mut alloc_guard::HeapUse| {
        inst.ring.set_active(active);
        let (r, heap) =
            alloc_guard::guarded(|| process_block(&processor, &mut il, &mut ir, ol.as_mut_ptr(), or.as_mut_ptr(), Some(&changes)));
        assert_eq!(r, kResultOk);
        *total = alloc_guard::HeapUse { allocs: total.allocs + heap.allocs, frees: total.frees + heap.frees };
    };
    step(false, &mut total);
    assert_eq!(inst.ring.captured_frames(), 0, "no capture while no view is open");
    // The changes above set bypass (the last point, 0.25 normalized → off).
    step(true, &mut total);
    let after_on = inst.ring.captured_frames();
    assert!(after_on > 0, "capture runs while a view is open");
    for _ in 0..300 {
        step(true, &mut total);
    }
    assert!(inst.ring.dropped_frames() > 0, "a ring nobody drains drops new frames (and counts them)");
    assert_eq!(total, alloc_guard::HeapUse::NONE, "process allocated on the audio thread");
    assert_bit_exact(&[il.clone(), ir.clone()], &[ol.clone(), or.clone()], "in-process block");
    // Bypass on: capture stops, audio identical.
    inst.ring.discard_pending();
    let bypass_on = ComWrapper::new(Changes {
        queues: vec![ComWrapper::new(Queue { id: ParamId::Bypass.id(), points: vec![(0, 1.0)] }).to_com_ptr::<IParamValueQueue>().unwrap()],
    })
    .to_com_ptr::<IParameterChanges>()
    .unwrap();
    let before = inst.ring.captured_frames();
    let r = process_block(&processor, &mut il, &mut ir, ol.as_mut_ptr(), or.as_mut_ptr(), Some(&bypass_on));
    assert_eq!(r, kResultOk);
    let r = process_block(&processor, &mut il, &mut ir, ol.as_mut_ptr(), or.as_mut_ptr(), None);
    assert_eq!(r, kResultOk);
    assert_eq!(inst.ring.captured_frames(), before, "bypass stops the capture");
    assert_bit_exact(&[il, ir], &[ol, or], "bypassed block");
    deactivate(&p);
}

#[test]
fn state_roundtrips_through_both_streams_and_bad_documents_are_rejected() {
    let m = load_module();
    let p = instantiate(&m);
    let preset = sg_core::presets::find("Klein Paradox").unwrap().preset();
    let doc = PluginState { params: preset.params, routes: preset.routes, ..Default::default() };
    let (_w, s) = stream(&doc.to_bytes());
    // SAFETY: valid stream objects.
    unsafe { assert_eq!(p.component.setState(s.as_ptr()), kResultOk) };
    // SAFETY: as above.
    let saved = get_state(|s| unsafe { p.component.getState(s) });
    assert_eq!(PluginState::from_bytes(&saved).unwrap(), doc);
    let (_w, s) = stream(&saved);
    // SAFETY: as above.
    unsafe { assert_eq!(p.controller.setComponentState(s.as_ptr()), kResultOk) };
    // SAFETY: as above.
    let ctrl = get_state(|s| unsafe { p.controller.getState(s) });
    assert_eq!(ctrl, saved, "both streams hold the same document");
    // SAFETY: plain query.
    let scene = unsafe { p.controller.getParamNormalized(ParamId::Scene.id()) };
    assert!((ParamId::Scene.desc().to_plain(scene) - 7.0).abs() < 1e-9);
    let good = String::from_utf8(saved.clone()).unwrap();
    for bad in [good.replace("stargate-state", "x-state"), good.replace("\"seed\":", "\"seed\":-5,\"q\":"), good[..10].to_string()] {
        let (_w, s) = stream(bad.as_bytes());
        // SAFETY: valid stream objects.
        unsafe {
            assert_eq!(p.component.setState(s.as_ptr()), kResultFalse);
        }
        // SAFETY: as above.
        assert_eq!(get_state(|s| unsafe { p.component.getState(s) }), saved, "a rejected document changed the state");
    }
}

#[test]
fn controller_parameters_match_the_schema_and_follow_the_linked_processor() {
    let m = load_module();
    let p = instantiate(&m);
    // SAFETY: valid pointers throughout.
    unsafe {
        assert_eq!(p.controller.getParameterCount(), PARAM_COUNT as i32);
        let mut bypass = 0;
        for (i, d) in DESCRIPTORS.iter().enumerate() {
            let mut info: ParameterInfo = std::mem::zeroed();
            assert_eq!(p.controller.getParameterInfo(i as i32, &mut info), kResultOk);
            assert_eq!(info.id, d.id.id());
            assert_eq!(wstr(&info.title), d.label);
            assert_eq!(info.stepCount, d.step_count() as i32, "{}", d.key);
            assert!((info.defaultNormalizedValue - d.to_normalized(d.default)).abs() < 1e-12);
            if info.flags & ParameterInfo_::ParameterFlags_::kIsBypass as i32 != 0 {
                bypass += 1;
                assert_eq!(d.id, ParamId::Bypass);
            }
            let n = 0.37;
            let plain = p.controller.normalizedParamToPlain(d.id.id(), n);
            assert!((p.controller.plainParamToNormalized(d.id.id(), plain) - d.to_normalized(plain)).abs() < 1e-9);
            let mut text: String128 = [0; 128];
            assert_eq!(p.controller.getParamStringByValue(d.id.id(), n, &mut text), kResultOk);
            let mut back = 0.0;
            assert_eq!(
                p.controller.getParamValueByString(d.id.id(), text.as_mut_ptr(), &mut back),
                kResultOk,
                "{}: '{}'",
                d.key,
                wstr(&text)
            );
        }
        assert_eq!(bypass, 1);
        // Link: the processor tells the controller which instance it owns.
        let pc = p.component.cast::<IConnectionPoint>().expect("processor connection point");
        let cc = p.controller.cast::<IConnectionPoint>().expect("controller connection point");
        assert_eq!(pc.connect(cc.as_ptr()), kResultOk);
        assert_eq!(cc.connect(pc.as_ptr()), kResultOk);
    }
    assert_eq!(activate(&p, 48_000.0, 512), kResultOk);
    let input = signals::sine_pair(512, 48_000.0, 300.0, 0.5);
    let out = run(&p, &input, &[Ev { at: 10, id: ParamId::Hue, plain: 77.0 }], &[512], false);
    assert_bit_exact(&input, &out, "linked block");
    // SAFETY: plain query.
    let hue = unsafe { p.controller.getParamNormalized(ParamId::Hue.id()) };
    assert!((ParamId::Hue.desc().to_plain(hue) - 77.0).abs() < 1e-9, "the controller sees the processor's automation once linked");
    deactivate(&p);
}

/// CO-11 / ADR 0005: automation a host recorded against release v0.2.0
/// (normalized values) and its version-1 sessions mean what they meant.
#[test]
fn released_normalized_automation_and_v1_sessions_keep_their_meaning() {
    let m = load_module();
    let p = instantiate(&m);
    let v1 =
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/v1/state-high-index.json")).unwrap();
    let (_w, s) = stream(&v1);
    // SAFETY: valid stream objects.
    unsafe { assert_eq!(p.component.setState(s.as_ptr()), kResultOk) };
    // SAFETY: as above.
    let saved = PluginState::from_bytes(&get_state(|s| unsafe { p.component.getState(s) })).unwrap();
    assert_eq!(saved.params.get(ParamId::Scene), 12.0);
    assert_eq!(saved.params.get(ParamId::Palette), 7.0);
    assert_eq!(saved.params.scene(), sg_core::scenes::SceneId::CurvatureWell);
    assert_eq!(saved.params.get(ParamId::SceneExtension), 0.0);
    assert_eq!(saved.params.response_profile(), sg_core::params::ResponseProfile::Legacy);
    assert_eq!(activate(&p, 48_000.0, 64), kResultOk);
    // Every step of the released Scene (s/12) and Palette (p/7) ranges, as
    // a host replays it, through the processor's parameter queues.
    let cases: Vec<(ParamId, f64, f64)> = (0..=12)
        .map(|s| (ParamId::Scene, s as f64 / 12.0, s as f64))
        .chain((0..=7).map(|q| (ParamId::Palette, q as f64 / 7.0, q as f64)))
        .collect();
    for (id, n, plain) in cases {
        let queue = ComWrapper::new(Queue { id: id.id(), points: vec![(0, n)] }).to_com_ptr::<IParamValueQueue>().unwrap();
        let changes = ComWrapper::new(Changes { queues: vec![queue] }).to_com_ptr::<IParameterChanges>().unwrap();
        let (mut il, mut ir) = (vec![0.25f32; 64], vec![-0.25f32; 64]);
        let (mut ol, mut or) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        assert_eq!(process_block(&p.processor, &mut il, &mut ir, ol.as_mut_ptr(), or.as_mut_ptr(), Some(&changes)), kResultOk);
        assert_eq!(ol, il, "audio stays exact");
        // SAFETY: as above.
        let st = PluginState::from_bytes(&get_state(|s| unsafe { p.component.getState(s) })).unwrap();
        assert_eq!(st.params.get(id), plain, "{id:?} n = {n}");
        if id == ParamId::Scene {
            assert_eq!(st.params.scene(), sg_core::scenes::SceneId::ALL[plain as usize], "the released engine at n = {n}");
        } else {
            assert_eq!(st.params.palette(), plain as usize);
        }
        // The controller's text for the stored value is the released one.
        let mut text: String128 = [0; 128];
        // SAFETY: valid pointers.
        unsafe { assert_eq!(p.controller.getParamStringByValue(id.id(), n, &mut text), kResultOk) };
        assert_eq!(wstr(&text), id.desc().format_plain(plain));
    }
    deactivate(&p);
}
