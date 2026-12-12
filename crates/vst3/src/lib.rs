//! Stargate as a VST3 plugin: an audio [`Processor`] component (a bit-exact
//! copy plus the optional analysis capture) and an edit [`Controller`]
//! whose view is the shared GPU editor.
//!
//! Structure adapted from Event Horizon's VST3 adapter (same owner and
//! licence). The processor owns the instance's [`InstanceShared`]
//! (parameters, capture ring, telemetry); it hands it to the controller of
//! the same plugin over `IConnectionPoint`, so the editor analyses the audio
//! this processor sees. If a host does not connect them, the controller
//! keeps its own instance and the editor reports that no audio is analysed;
//! it never invents data.
//!
//! The processor's `process` copies audio before anything else and
//! independently of every other state: no lock, allocation, I/O or GPU work.

#![allow(non_snake_case)]
// Generated bindings use different integer types per platform.
#![allow(clippy::unnecessary_cast)]

mod util;

use sg_core::audio::AudioTap;
use sg_core::instance::InstanceShared;
use sg_core::params::{Kind, ParamId, DESCRIPTORS, PARAM_COUNT};
use sg_core::rt::{EditEvent, EditKind};
use sg_core::state::{PluginState, MAX_STATE_BYTES};
use sg_editor::{EditorContext, EditorStatus, EditorWindow, HostHooks, HostPort, ParentWindow};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use util::{copy_cstring, copy_wstring, cstr_eq, read_stream, read_wstring, write_stream, TryCell};
use vst3::Steinberg::Linux::IRunLoopTrait;
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{uid, Class, ComPtr, ComRef, ComWrapper};

/// Processor class ID, generated once (ADR 0001). Never change, never reuse.
pub const PROCESSOR_CID: TUID = uid(0xC4B2592E, 0x5181492C, 0xBDAA721C, 0xAA336DBF);
/// Controller class ID, generated once (ADR 0001).
pub const CONTROLLER_CID: TUID = uid(0xD2DECBED, 0x640D4F14, 0xA19E3EB0, 0x6F887975);
/// Sub-categories shown to hosts.
pub const SUBCATEGORIES: &str = "Fx|Analyzer";
/// Period of the UI-thread service timer on Linux, in milliseconds.
const TIMER_MS: u64 = 30;
const LINK_MESSAGE: &str = "Stargate.Link";
const LINK_TOKEN: &[u8] = b"token\0";
/// Largest block a host may announce.
pub const MAX_BLOCK: i32 = 1 << 16;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

// ---------------------------------------------------------------------------
// Processor <-> controller link
// ---------------------------------------------------------------------------

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
/// Weak references only: an entry never keeps an instance alive, and dead
/// entries are pruned on every registration (bounded by live processors).
static LINKS: Mutex<Vec<(u64, Weak<InstanceShared>)>> = Mutex::new(Vec::new());

fn register_link(inst: &Arc<InstanceShared>) -> u64 {
    let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    let mut links = lock(&LINKS);
    links.retain(|(_, w)| w.strong_count() > 0);
    links.push((token, Arc::downgrade(inst)));
    token
}

fn find_link(token: u64) -> Option<Arc<InstanceShared>> {
    lock(&LINKS).iter().find(|(t, _)| *t == token).and_then(|(_, w)| w.upgrade())
}

/// Attribute list that carries one integer.
struct Attributes {
    token: Cell<i64>,
}

impl Class for Attributes {
    type Interfaces = (IAttributeList,);
}

impl IAttributeListTrait for Attributes {
    unsafe fn setInt(&self, id: *const c_char, value: int64) -> tresult {
        // SAFETY: `id` is a NUL-terminated string per the interface contract.
        if unsafe { cstr_eq(id, "token") } {
            self.token.set(value);
            kResultOk
        } else {
            kResultFalse
        }
    }
    unsafe fn getInt(&self, id: *const c_char, value: *mut int64) -> tresult {
        // SAFETY: `id` is a NUL-terminated string per the interface contract.
        if value.is_null() || !unsafe { cstr_eq(id, "token") } {
            return kResultFalse;
        }
        // SAFETY: `value` was checked for null and is a valid out-pointer.
        unsafe { *value = self.token.get() };
        kResultOk
    }
    unsafe fn setFloat(&self, _id: *const c_char, _value: f64) -> tresult {
        kNotImplemented
    }
    unsafe fn getFloat(&self, _id: *const c_char, _value: *mut f64) -> tresult {
        kNotImplemented
    }
    unsafe fn setString(&self, _id: *const c_char, _string: *const TChar) -> tresult {
        kNotImplemented
    }
    unsafe fn getString(&self, _id: *const c_char, _string: *mut TChar, _size: uint32) -> tresult {
        kNotImplemented
    }
    unsafe fn setBinary(&self, _id: *const c_char, _data: *const c_void, _size: uint32) -> tresult {
        kNotImplemented
    }
    unsafe fn getBinary(&self, _id: *const c_char, _data: *mut *const c_void, _size: *mut uint32) -> tresult {
        kNotImplemented
    }
}

/// Plugin-owned message, so linking does not depend on a host message factory.
struct LinkMessage {
    id: std::ffi::CString,
    attributes: ComPtr<IAttributeList>,
}

impl Class for LinkMessage {
    type Interfaces = (IMessage,);
}

impl IMessageTrait for LinkMessage {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.as_ptr()
    }
    unsafe fn setMessageID(&self, _id: FIDString) {}
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.attributes.as_ptr()
    }
}

// ---------------------------------------------------------------------------
// Processor
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Setup {
    sample_rate: f64,
    max_block: i32,
}

/// The audio component.
pub struct Processor {
    inst: Arc<InstanceShared>,
    /// The capture tap: only touched by the audio thread while processing
    /// and by the UI thread in `setActive`/`setProcessing` (never waited for
    /// on the audio thread).
    tap: TryCell<Option<AudioTap>>,
    setup: Mutex<Setup>,
    token: u64,
    activations: AtomicU32,
}

impl Class for Processor {
    type Interfaces = (IComponent, IAudioProcessor, IConnectionPoint, IProcessContextRequirements);
}

impl Processor {
    pub fn new() -> Processor {
        let inst = InstanceShared::new();
        let token = register_link(&inst);
        Processor {
            inst,
            tap: TryCell::new(None),
            setup: Mutex::new(Setup { sample_rate: 48_000.0, max_block: 1024 }),
            token,
            activations: AtomicU32::new(0),
        }
    }

    /// The instance this processor owns (tests and tools).
    #[doc(hidden)]
    pub fn instance(&self) -> &Arc<InstanceShared> {
        &self.inst
    }
}

impl Default for Processor {
    fn default() -> Self {
        Self::new()
    }
}

impl IPluginBaseTrait for Processor {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        *self.tap.lock() = None;
        kResultOk
    }
}

fn fill_bus(bus: &mut BusInfo, name: &str, direction: BusDirections) {
    bus.mediaType = MediaTypes_::kAudio as MediaType;
    bus.direction = direction as BusDirection;
    bus.channelCount = 2;
    copy_wstring(name, &mut bus.name);
    bus.busType = BusTypes_::kMain as BusType;
    bus.flags = BusInfo_::BusFlags_::kDefaultActive as u32;
}

impl IComponentTrait for Processor {
    unsafe fn getControllerClassId(&self, classId: *mut TUID) -> tresult {
        if classId.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; the host passes a valid `TUID` out-pointer.
        unsafe { *classId = CONTROLLER_CID };
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, mediaType: MediaType, dir: BusDirection) -> int32 {
        let is_audio = mediaType as MediaTypes == MediaTypes_::kAudio;
        let known_dir = dir as BusDirections == BusDirections_::kInput || dir as BusDirections == BusDirections_::kOutput;
        if is_audio && known_dir {
            1
        } else {
            0
        }
    }

    unsafe fn getBusInfo(&self, mediaType: MediaType, dir: BusDirection, index: int32, bus: *mut BusInfo) -> tresult {
        if bus.is_null() || index != 0 || mediaType as MediaTypes != MediaTypes_::kAudio {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; the host passes a valid `BusInfo` out-pointer.
        let bus = unsafe { &mut *bus };
        match dir as BusDirections {
            BusDirections_::kInput => fill_bus(bus, "Input", BusDirections_::kInput),
            BusDirections_::kOutput => fill_bus(bus, "Output", BusDirections_::kOutput),
            _ => return kInvalidArgument,
        }
        kResultOk
    }

    unsafe fn getRoutingInfo(&self, _inInfo: *mut RoutingInfo, _outInfo: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(&self, mediaType: MediaType, _dir: BusDirection, index: int32, _state: TBool) -> tresult {
        if mediaType as MediaTypes == MediaTypes_::kAudio && index == 0 {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        let setup = *lock(&self.setup);
        let mut tap = self.tap.lock();
        if state != 0 {
            self.inst.ring.set_sample_rate(setup.sample_rate.round() as u32);
            let generation = self.activations.fetch_add(1, Ordering::AcqRel).wrapping_add(1).wrapping_mul(1 << 16);
            *tap = Some(AudioTap::new(&self.inst.ring, generation));
        } else {
            *tap = None;
        }
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host passes a valid stream for the duration of the call.
        let Some(bytes) = (unsafe { read_stream(state, MAX_STATE_BYTES) }) else { return kResultFalse };
        // Validate completely first; on any error nothing changes.
        let Ok(parsed) = PluginState::from_bytes(&bytes) else { return kResultFalse };
        self.inst.apply_state(&parsed);
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host passes a valid stream for the duration of the call.
        if unsafe { write_stream(state, &self.inst.state().to_bytes()) } {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

/// Applies the block's parameter changes to the shared values: in host
/// order, the last point of each queue wins. No allocation.
///
/// # Safety
/// `changes` must be null or a valid `IParameterChanges`.
unsafe fn apply_changes(inst: &InstanceShared, changes: *mut IParameterChanges) {
    // SAFETY: the caller guarantees the pointer is null or valid.
    let Some(changes) = (unsafe { ComRef::from_raw(changes) }) else { return };
    // SAFETY: plain query on a valid interface.
    let queues = unsafe { changes.getParameterCount() }.max(0);
    for q in 0..queues {
        // SAFETY: index within the count just returned; the result may be null.
        let Some(queue) = (unsafe { ComRef::from_raw(changes.getParameterData(q)) }) else { continue };
        // SAFETY: plain queries on a valid interface.
        let (raw_id, count) = unsafe { (queue.getParameterId(), queue.getPointCount().max(0)) };
        let Some(id) = ParamId::from_id(raw_id) else { continue };
        if count == 0 {
            continue;
        }
        let (mut offset, mut value) = (0i32, 0f64);
        // SAFETY: index within the count; both out-pointers are valid locals.
        if unsafe { queue.getPoint(count - 1, &mut offset, &mut value) } == kResultOk && value.is_finite() {
            inst.params.set(id, id.desc().to_plain(value));
        }
    }
}

impl IAudioProcessorTrait for Processor {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        numIns: int32,
        outputs: *mut SpeakerArrangement,
        numOuts: int32,
    ) -> tresult {
        if numIns != 1 || numOuts != 1 || inputs.is_null() || outputs.is_null() {
            return kResultFalse;
        }
        // SAFETY: both pointers were checked and point to one element each.
        let (i, o) = unsafe { (*inputs, *outputs) };
        if i == SpeakerArr::kStereo && o == SpeakerArr::kStereo {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(&self, dir: BusDirection, index: int32, arr: *mut SpeakerArrangement) -> tresult {
        let known = dir as BusDirections == BusDirections_::kInput || dir as BusDirections == BusDirections_::kOutput;
        if arr.is_null() || index != 0 || !known {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; valid out-pointer from the host.
        unsafe { *arr = SpeakerArr::kStereo };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, symbolicSampleSize: int32) -> tresult {
        // 64-bit processing is declined explicitly (TDD §2.2).
        if symbolicSampleSize as SymbolicSampleSizes == SymbolicSampleSizes_::kSample32 {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> uint32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if setup.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; the host passes a valid `ProcessSetup`.
        let s = unsafe { &*setup };
        if s.symbolicSampleSize as SymbolicSampleSizes != SymbolicSampleSizes_::kSample32 {
            return kResultFalse;
        }
        let rate_ok =
            s.sampleRate.is_finite() && (sg_core::analysis::MIN_RATE as f64..=sg_core::analysis::MAX_RATE as f64).contains(&s.sampleRate);
        if !rate_ok || s.maxSamplesPerBlock < 1 || s.maxSamplesPerBlock > MAX_BLOCK {
            return kResultFalse;
        }
        let mut mine = lock(&self.setup);
        mine.sample_rate = s.sampleRate;
        mine.max_block = s.maxSamplesPerBlock;
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        // A (re)start of processing is a discontinuity for the analysis.
        if state != 0 {
            if let Some(tap) = self.tap.lock().as_mut() {
                tap.reset();
            }
        }
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        if data.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; valid for the duration of the call.
        let data = unsafe { &mut *data };
        if data.symbolicSampleSize as SymbolicSampleSizes != SymbolicSampleSizes_::kSample32 {
            return kInvalidArgument;
        }
        // SAFETY: `inputParameterChanges` is null or valid during the call.
        unsafe { apply_changes(&self.inst, data.inputParameterChanges) };
        let frames = data.numSamples.max(0) as usize;
        let outputs = if frames > 0 && data.numOutputs >= 1 && !data.outputs.is_null() {
            // SAFETY: the array has at least one element (checked above).
            let output = unsafe { &*data.outputs };
            // SAFETY: the 32-bit union member is the active one (sample size checked).
            let out_ch = unsafe { output.__field0.channelBuffers32 };
            if output.numChannels == 2 && !out_ch.is_null() {
                // SAFETY: the array holds `numChannels` (two) channel pointers.
                let (ol, or) = unsafe { (*out_ch, *out_ch.add(1)) };
                (!ol.is_null() && !or.is_null() && ol != or).then_some((ol, or))
            } else {
                None
            }
        } else {
            None
        };
        // A call that only carries parameter changes.
        let Some((ol, or)) = outputs else { return kResultOk };
        let (inputs, in_silence) = if data.numInputs >= 1 && !data.inputs.is_null() {
            // SAFETY: the array has at least one element (checked above).
            let input = unsafe { &*data.inputs };
            // SAFETY: the 32-bit union member is the active one (sample size checked).
            let in_ch = unsafe { input.__field0.channelBuffers32 };
            if input.numChannels == 2 && !in_ch.is_null() {
                // SAFETY: the array holds `numChannels` (two) channel pointers.
                let (il, ir) = unsafe { (*in_ch, *in_ch.add(1)) };
                ((!il.is_null() && !ir.is_null()).then_some((il, ir)), input.silenceFlags)
            } else {
                (None, 0)
            }
        } else {
            (None, 0)
        };
        // The passthrough: a byte copy (memmove) unless the host processes
        // in place; no input is silence in.
        // SAFETY: each channel pointer addresses `numSamples` samples; `copy`
        // allows overlap; the two output channels are distinct buffers.
        let (left, right) = unsafe {
            match inputs {
                Some((il, ir)) => {
                    if il != ol {
                        std::ptr::copy(il, ol, frames);
                    }
                    if ir != or {
                        std::ptr::copy(ir, or, frames);
                    }
                }
                None => {
                    std::ptr::write_bytes(ol, 0, frames);
                    std::ptr::write_bytes(or, 0, frames);
                }
            }
            (std::slice::from_raw_parts(ol as *const f32, frames), std::slice::from_raw_parts(or as *const f32, frames))
        };
        // SAFETY: `outputs` was checked non-null with at least one element.
        unsafe { (*data.outputs).silenceFlags = if inputs.is_some() { in_silence } else { 0b11 } };
        // The analysis capture never waits: if the UI thread holds the tap
        // (a host calling setActive concurrently), this block is not captured.
        if let Some(mut tap) = self.tap.try_lock() {
            if let Some(tap) = tap.as_mut() {
                let bypass = self.inst.params.get(ParamId::Bypass) >= 0.5;
                tap.after_block(&self.inst.ring, left, right, bypass);
            }
        }
        self.inst.telemetry.blocks.fetch_add(1, Ordering::Relaxed);
        self.inst.telemetry.frames.fetch_add(frames as u64, Ordering::Relaxed);
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}

impl IProcessContextRequirementsTrait for Processor {
    unsafe fn getProcessContextRequirements(&self) -> uint32 {
        0
    }
}

impl IConnectionPointTrait for Processor {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        // SAFETY: the host passes null or a valid connection point.
        let Some(other) = (unsafe { ComRef::from_raw(other) }) else { return kInvalidArgument };
        let attributes = ComWrapper::new(Attributes { token: Cell::new(self.token as i64) });
        let Some(attributes) = attributes.to_com_ptr::<IAttributeList>() else { return kResultOk };
        let id = std::ffi::CString::new(LINK_MESSAGE).unwrap_or_default();
        let message = ComWrapper::new(LinkMessage { id, attributes });
        if let Some(message) = message.to_com_ptr::<IMessage>() {
            // SAFETY: `message` is a valid `IMessage` for the duration of the call.
            unsafe { other.notify(message.as_ptr()) };
        }
        kResultOk
    }

    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        kResultOk
    }

    unsafe fn notify(&self, _message: *mut IMessage) -> tresult {
        kResultOk
    }
}

// ---------------------------------------------------------------------------
// Controller
// ---------------------------------------------------------------------------

/// Host handler pointer used from the UI thread.
struct Handler(ComPtr<IComponentHandler>);

// SAFETY: the pointer is only used to call `IComponentHandler` methods on the
// host's UI thread (directly on Windows, from the run-loop timer on Linux).
// Without a host run loop on Linux (a host that violates the VST3 Linux
// requirement) calls are made from the editor thread, the only option left;
// this is documented as an accepted limitation.
unsafe impl Send for Handler {}

/// State shared by the controller, its view and the editor port.
pub struct ControllerShared {
    /// Used until the processor links its instance.
    own: Arc<InstanceShared>,
    linked: Mutex<Option<Arc<InstanceShared>>>,
    handler: Mutex<Option<Handler>>,
    edits: Mutex<VecDeque<EditEvent>>,
    deferred: AtomicBool,
    dirty: AtomicBool,
    window_wants_main_thread: AtomicBool,
    pub status: Arc<EditorStatus>,
}

impl ControllerShared {
    fn new() -> ControllerShared {
        ControllerShared {
            own: InstanceShared::new(),
            linked: Mutex::new(None),
            handler: Mutex::new(None),
            edits: Mutex::new(VecDeque::new()),
            deferred: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
            window_wants_main_thread: AtomicBool::new(false),
            status: Arc::new(EditorStatus::default()),
        }
    }

    /// The instance the controller works on: the processor's once linked.
    pub fn inst(&self) -> Arc<InstanceShared> {
        lock(&self.linked).clone().unwrap_or_else(|| self.own.clone())
    }

    pub fn is_linked(&self) -> bool {
        lock(&self.linked).is_some()
    }

    fn send(&self, e: EditEvent) {
        let guard = lock(&self.handler);
        let Some(Handler(handler)) = guard.as_ref() else { return };
        let id = e.id.id();
        // SAFETY: `handler` is a valid `IComponentHandler` kept alive by the
        // `ComPtr`; the methods take plain values.
        unsafe {
            match e.kind {
                EditKind::Begin => handler.beginEdit(id),
                EditKind::Value => handler.performEdit(id, e.id.desc().to_normalized(e.value)),
                EditKind::End => handler.endEdit(id),
            };
        }
    }

    /// Delivers queued editor edits to the host. UI thread.
    pub fn drain_edits(&self) {
        loop {
            let next = lock(&self.edits).pop_front();
            match next {
                Some(e) => self.send(e),
                None => break,
            }
        }
        if self.dirty.swap(false, Ordering::AcqRel) {
            let guard = lock(&self.handler);
            if let Some(Handler(handler)) = guard.as_ref() {
                if let Some(h2) = handler.cast::<IComponentHandler2>() {
                    // SAFETY: valid interface obtained from the host handler.
                    unsafe { h2.setDirty(1) };
                }
            }
        }
    }

    /// Queues an editor edit; never calls the host from here.
    fn submit(&self, e: EditEvent) {
        lock(&self.edits).push_back(e);
    }
}

struct Port(Arc<ControllerShared>);

impl HostPort for Port {
    fn begin(&self, id: ParamId) {
        self.0.submit(EditEvent { kind: EditKind::Begin, id, value: 0.0, epoch: 0 });
    }
    fn set(&self, id: ParamId, plain: f64) {
        let Some(v) = id.desc().sanitize_plain(plain) else { return };
        self.0.inst().params.set(id, v);
        self.0.submit(EditEvent { kind: EditKind::Value, id, value: v, epoch: 0 });
    }
    fn end(&self, id: ParamId) {
        self.0.submit(EditEvent { kind: EditKind::End, id, value: 0.0, epoch: 0 });
    }
    fn state_changed(&self) {
        self.0.dirty.store(true, Ordering::Release);
    }
    fn frame_done(&self) {
        // With a run-loop timer the UI thread delivers the queued edits;
        // without one (Windows, where this is the UI thread) here.
        if !self.0.deferred.load(Ordering::Acquire) {
            self.0.drain_edits();
        }
    }
}

/// The edit controller.
pub struct Controller {
    shared: Arc<ControllerShared>,
}

impl Class for Controller {
    type Interfaces = (IEditController, IConnectionPoint);
}

impl Controller {
    pub fn new() -> Controller {
        Controller { shared: Arc::new(ControllerShared::new()) }
    }

    #[doc(hidden)]
    pub fn shared(&self) -> &Arc<ControllerShared> {
        &self.shared
    }
}

impl Default for Controller {
    fn default() -> Self {
        Self::new()
    }
}

impl IPluginBaseTrait for Controller {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        *lock(&self.shared.handler) = None;
        *lock(&self.shared.linked) = None;
        kResultOk
    }
}

fn apply_doc(shared: &ControllerShared, state: *mut IBStream) -> tresult {
    // SAFETY: the host passes a valid stream for the duration of the call.
    let Some(bytes) = (unsafe { read_stream(state, MAX_STATE_BYTES) }) else { return kResultFalse };
    let Ok(parsed) = PluginState::from_bytes(&bytes) else { return kResultFalse };
    shared.inst().apply_state(&parsed);
    kResultOk
}

impl IEditControllerTrait for Controller {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        // The component state is the whole document.
        apply_doc(&self.shared, state)
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        // The controller stream holds the same document.
        apply_doc(&self.shared, state)
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host passes a valid stream for the duration of the call.
        if unsafe { write_stream(state, &self.shared.inst().state().to_bytes()) } {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getParameterCount(&self) -> int32 {
        PARAM_COUNT as int32
    }

    unsafe fn getParameterInfo(&self, paramIndex: int32, info: *mut ParameterInfo) -> tresult {
        let Some(d) = usize::try_from(paramIndex).ok().and_then(|i| DESCRIPTORS.get(i)) else { return kInvalidArgument };
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; valid out-pointer from the host.
        let info = unsafe { &mut *info };
        info.id = d.id.id();
        copy_wstring(d.label, &mut info.title);
        copy_wstring(d.label, &mut info.shortTitle);
        copy_wstring("", &mut info.units);
        info.stepCount = d.step_count() as int32;
        info.defaultNormalizedValue = d.to_normalized(d.default);
        info.unitId = kRootUnitId;
        let mut flags = ParameterInfo_::ParameterFlags_::kCanAutomate as int32;
        if d.is_bypass {
            flags |= ParameterInfo_::ParameterFlags_::kIsBypass as int32;
        }
        if d.kind == Kind::Enum {
            flags |= ParameterInfo_::ParameterFlags_::kIsList as int32;
        }
        info.flags = flags;
        kResultOk
    }

    unsafe fn getParamStringByValue(&self, id: ParamID, valueNormalized: ParamValue, string: *mut String128) -> tresult {
        let Some(pid) = ParamId::from_id(id) else { return kInvalidArgument };
        if string.is_null() || !valueNormalized.is_finite() {
            return kInvalidArgument;
        }
        let text = pid.desc().format_plain(pid.desc().to_plain(valueNormalized));
        // SAFETY: checked for null; valid out-pointer from the host.
        copy_wstring(&text, unsafe { &mut *string });
        kResultOk
    }

    unsafe fn getParamValueByString(&self, id: ParamID, string: *mut TChar, valueNormalized: *mut ParamValue) -> tresult {
        let Some(pid) = ParamId::from_id(id) else { return kInvalidArgument };
        if valueNormalized.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the host passes a NUL-terminated UTF-16 string (or null).
        let Some(text) = (unsafe { read_wstring(string, 256) }) else { return kInvalidArgument };
        match pid.desc().parse_plain(&text) {
            Some(plain) => {
                // SAFETY: checked for null; valid out-pointer from the host.
                unsafe { *valueNormalized = pid.desc().to_normalized(plain) };
                kResultOk
            }
            None => kResultFalse,
        }
    }

    unsafe fn normalizedParamToPlain(&self, id: ParamID, valueNormalized: ParamValue) -> ParamValue {
        ParamId::from_id(id).map(|p| p.desc().to_plain(valueNormalized)).unwrap_or(valueNormalized)
    }

    unsafe fn plainParamToNormalized(&self, id: ParamID, plainValue: ParamValue) -> ParamValue {
        ParamId::from_id(id).map(|p| p.desc().to_normalized(plainValue)).unwrap_or(plainValue)
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        ParamId::from_id(id).map(|p| p.desc().to_normalized(self.shared.inst().params.get(p))).unwrap_or(0.0)
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        let Some(pid) = ParamId::from_id(id) else { return kInvalidArgument };
        if !value.is_finite() {
            return kInvalidArgument;
        }
        self.shared.inst().params.set(pid, pid.desc().to_plain(value));
        kResultOk
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        // SAFETY: the host passes null or a valid handler.
        let handler = unsafe { ComRef::from_raw(handler) }.map(|h| Handler(h.to_com_ptr()));
        *lock(&self.shared.handler) = handler;
        kResultOk
    }

    unsafe fn createView(&self, name: FIDString) -> *mut IPlugView {
        // SAFETY: `name` is null or a NUL-terminated string.
        if !unsafe { cstr_eq(name, "editor") } {
            return std::ptr::null_mut();
        }
        // Only the view object: no window, GPU device or thread exists until
        // `attached` (hosts create and release views while scanning).
        let view = ComWrapper::new(View::new(self.shared.clone()));
        view.to_com_ptr::<IPlugView>().map(|p| p.into_raw()).unwrap_or(std::ptr::null_mut())
    }
}

impl IConnectionPointTrait for Controller {
    unsafe fn connect(&self, _other: *mut IConnectionPoint) -> tresult {
        kResultOk
    }

    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        *lock(&self.shared.linked) = None;
        kResultOk
    }

    unsafe fn notify(&self, message: *mut IMessage) -> tresult {
        // SAFETY: the host (or the peer) passes null or a valid message.
        let Some(message) = (unsafe { ComRef::from_raw(message) }) else { return kInvalidArgument };
        // SAFETY: plain queries on a valid message; the ID is NUL-terminated.
        if !unsafe { cstr_eq(message.getMessageID(), LINK_MESSAGE) } {
            return kResultFalse;
        }
        // SAFETY: the attribute list belongs to the message and outlives this call.
        let Some(attrs) = (unsafe { ComRef::from_raw(message.getAttributes()) }) else { return kResultFalse };
        let mut token: int64 = 0;
        // SAFETY: valid NUL-terminated key and a valid out-pointer.
        if unsafe { attrs.getInt(LINK_TOKEN.as_ptr() as *const c_char, &mut token) } != kResultOk {
            return kResultFalse;
        }
        let Some(inst) = find_link(token as u64) else { return kResultFalse };
        *lock(&self.shared.linked) = Some(inst);
        kResultOk
    }
}

// ---------------------------------------------------------------------------
// Editor view
// ---------------------------------------------------------------------------

/// Runs UI-thread work for a view from the host's run loop (Linux).
struct Tick {
    shared: Arc<ControllerShared>,
    window: Arc<Mutex<Option<WindowSlot>>>,
}

/// The window lives on the UI thread; the slot is only touched there.
struct WindowSlot(EditorWindow);

// SAFETY: `EditorWindow` is created, used and dropped only on the host's UI
// thread (`attached`, `removed`, `onSize`, the run-loop timer). The mutex lets
// the timer object share it; it never moves the window between threads.
unsafe impl Send for WindowSlot {}

impl Class for Tick {
    type Interfaces = (Linux::ITimerHandler,);
}

impl Linux::ITimerHandlerTrait for Tick {
    unsafe fn onTimer(&self) {
        if self.shared.window_wants_main_thread.swap(false, Ordering::AcqRel) {
            if let Some(slot) = lock(&self.window).as_ref() {
                slot.0.host_main_thread_callback();
            }
        }
        self.shared.drain_edits();
    }
}

struct View {
    shared: Arc<ControllerShared>,
    window: Arc<Mutex<Option<WindowSlot>>>,
    frame: RefCell<Option<ComPtr<IPlugFrame>>>,
    timer: RefCell<Option<(ComPtr<Linux::IRunLoop>, ComPtr<Linux::ITimerHandler>)>>,
    /// Physical size in pixels.
    size: Cell<(i32, i32)>,
    scale: Cell<f64>,
}

impl Class for View {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

impl View {
    fn new(shared: Arc<ControllerShared>) -> View {
        View {
            shared,
            window: Arc::new(Mutex::new(None)),
            frame: RefCell::new(None),
            timer: RefCell::new(None),
            size: Cell::new((sg_editor::INITIAL_SIZE.0 as i32, sg_editor::INITIAL_SIZE.1 as i32)),
            scale: Cell::new(1.0),
        }
    }

    fn limits(&self) -> ((i32, i32), (i32, i32)) {
        let s = self.scale.get();
        let px = |v: u32| (v as f64 * s).round() as i32;
        ((px(sg_editor::MIN_SIZE.0), px(sg_editor::MIN_SIZE.1)), (px(sg_editor::MAX_SIZE.0), px(sg_editor::MAX_SIZE.1)))
    }

    fn stop_timer(&self) {
        if let Some((run_loop, handler)) = self.timer.borrow_mut().take() {
            // SAFETY: both are valid interfaces; the handler was registered with this run loop.
            unsafe { run_loop.unregisterTimer(handler.as_ptr()) };
        }
        self.shared.deferred.store(false, Ordering::Release);
    }

    fn close(&self) {
        self.stop_timer();
        let slot = lock(&self.window).take();
        if let Some(WindowSlot(w)) = slot {
            w.close();
        }
        // Anything the editor queued just before closing still reaches the host.
        self.shared.drain_edits();
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.close();
    }
}

fn platform_type() -> Option<&'static str> {
    if cfg!(target_os = "linux") {
        Some("X11EmbedWindowID")
    } else if cfg!(target_os = "windows") {
        Some("HWND")
    } else {
        None
    }
}

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, r#type: FIDString) -> tresult {
        let Some(expected) = platform_type() else { return kResultFalse };
        // SAFETY: `type` is null or a NUL-terminated string.
        if unsafe { cstr_eq(r#type, expected) } {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn attached(&self, parent: *mut c_void, r#type: FIDString) -> tresult {
        // SAFETY: forwarded pointer; the callee only compares the string.
        if unsafe { self.isPlatformTypeSupported(r#type) } != kResultTrue || parent.is_null() {
            return kResultFalse;
        }
        if lock(&self.window).is_some() {
            return kResultFalse;
        }
        let parent =
            if cfg!(target_os = "windows") { ParentWindow::Win32(parent as isize) } else { ParentWindow::X11(parent as usize as u32) };
        // On Linux the editor draws on its own thread: host calls are
        // deferred to the host's run loop when it offers one.
        if cfg!(target_os = "linux") {
            let run_loop = self.frame.borrow().as_ref().and_then(|f| f.cast::<Linux::IRunLoop>());
            if let Some(run_loop) = run_loop {
                let tick = ComWrapper::new(Tick { shared: self.shared.clone(), window: self.window.clone() });
                if let Some(handler) = tick.to_com_ptr::<Linux::ITimerHandler>() {
                    // SAFETY: valid run loop and handler; the handler stays
                    // alive (held in `self.timer`) until it is unregistered.
                    if unsafe { run_loop.registerTimer(handler.as_ptr(), TIMER_MS) } == kResultOk {
                        self.shared.deferred.store(true, Ordering::Release);
                        *self.timer.borrow_mut() = Some((run_loop, handler));
                    }
                }
            }
        }
        let wake = self.shared.clone();
        // The editor never resizes itself (hosts resize it), so no
        // `IPlugFrame::resizeView` route is needed.
        let hooks = HostHooks {
            call_main_thread: Some(Box::new(move || wake.window_wants_main_thread.store(true, Ordering::Release))),
            request_resize: None,
            destroyed: None,
        };
        let (w, h) = self.size.get();
        let ctx = EditorContext { inst: self.shared.inst(), port: Arc::new(Port(self.shared.clone())), status: self.shared.status.clone() };
        match EditorWindow::open(parent, (w.max(1) as u32, h.max(1) as u32), true, Some(self.scale.get()), ctx, hooks) {
            Ok(window) => {
                *lock(&self.window) = Some(WindowSlot(window));
                kResultOk
            }
            Err(_) => {
                self.stop_timer();
                kResultFalse
            }
        }
    }

    unsafe fn removed(&self) -> tresult {
        self.close();
        kResultOk
    }

    unsafe fn onWheel(&self, _distance: f32) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyDown(&self, _key: char16, _keyCode: int16, _modifiers: int16) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyUp(&self, _key: char16, _keyCode: int16, _modifiers: int16) -> tresult {
        kResultFalse
    }

    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        let (w, h) = lock(&self.window).as_ref().and_then(|s| s.0.size()).map(|(w, h)| (w as i32, h as i32)).unwrap_or(self.size.get());
        // SAFETY: checked for null; valid out-pointer from the host.
        unsafe { *size = ViewRect { left: 0, top: 0, right: w, bottom: h } };
        kResultOk
    }

    unsafe fn onSize(&self, newSize: *mut ViewRect) -> tresult {
        if newSize.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; the host passes a valid rectangle.
        let r = unsafe { *newSize };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return kInvalidArgument;
        }
        self.size.set((w, h));
        if let Some(slot) = lock(&self.window).as_ref() {
            if slot.0.resize(w as u32, h as u32).is_err() {
                return kResultFalse;
            }
        }
        kResultOk
    }

    unsafe fn onFocus(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        // SAFETY: the host passes null or a valid frame.
        *self.frame.borrow_mut() = unsafe { ComRef::from_raw(frame) }.map(|f| f.to_com_ptr());
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        kResultTrue
    }

    unsafe fn checkSizeConstraint(&self, rect: *mut ViewRect) -> tresult {
        if rect.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; the host passes a valid rectangle.
        let r = unsafe { &mut *rect };
        let (min, max) = self.limits();
        r.right = r.left + (r.right - r.left).clamp(min.0, max.0);
        r.bottom = r.top + (r.bottom - r.top).clamp(min.1, max.1);
        kResultOk
    }
}

impl IPlugViewContentScaleSupportTrait for View {
    unsafe fn setContentScaleFactor(&self, factor: IPlugViewContentScaleSupport_::ScaleFactor) -> tresult {
        if !(factor.is_finite() && (0.25..=8.0).contains(&factor)) {
            return kInvalidArgument;
        }
        let old = self.scale.replace(factor as f64);
        if lock(&self.window).is_none() {
            let (w, h) = self.size.get();
            let k = factor as f64 / old;
            self.size.set(((w as f64 * k).round() as i32, (h as f64 * k).round() as i32));
        }
        kResultOk
    }
}

// ---------------------------------------------------------------------------
// Factory and module entry points
// ---------------------------------------------------------------------------

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory2,);
}

const CLASS_PROCESSOR: &str = "Audio Module Class";
const CLASS_CONTROLLER: &str = "Component Controller Class";

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; valid out-pointer from the host.
        let info = unsafe { &mut *info };
        copy_cstring(sg_core::VENDOR, &mut info.vendor);
        copy_cstring(sg_core::URL, &mut info.url);
        copy_cstring("", &mut info.email);
        info.flags = PFactoryInfo_::FactoryFlags_::kUnicode as int32;
        kResultOk
    }

    unsafe fn countClasses(&self) -> int32 {
        2
    }

    unsafe fn getClassInfo(&self, index: int32, info: *mut PClassInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; valid out-pointer from the host.
        let info = unsafe { &mut *info };
        let (cid, category) = match index {
            0 => (PROCESSOR_CID, CLASS_PROCESSOR),
            1 => (CONTROLLER_CID, CLASS_CONTROLLER),
            _ => return kInvalidArgument,
        };
        info.cid = cid;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy_cstring(category, &mut info.category);
        copy_cstring(sg_core::PRODUCT_NAME, &mut info.name);
        kResultOk
    }

    unsafe fn createInstance(&self, cid: FIDString, iid: FIDString, obj: *mut *mut c_void) -> tresult {
        if cid.is_null() || iid.is_null() || obj.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: `cid` points to a 16-byte class ID per the interface contract.
        let cid = unsafe { *(cid as *const TUID) };
        let unknown = if cid == PROCESSOR_CID {
            ComWrapper::new(Processor::new()).to_com_ptr::<FUnknown>()
        } else if cid == CONTROLLER_CID {
            ComWrapper::new(Controller::new()).to_com_ptr::<FUnknown>()
        } else {
            None
        };
        match unknown {
            Some(unknown) => {
                let ptr = unknown.as_ptr();
                // SAFETY: `ptr` is a valid COM object; `iid` points to a 16-byte
                // interface ID and `obj` is a valid out-pointer.
                unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid as *mut TUID, obj) }
            }
            None => {
                // SAFETY: checked for null above.
                unsafe { *obj = std::ptr::null_mut() };
                kInvalidArgument
            }
        }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: int32, info: *mut PClassInfo2) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: checked for null; valid out-pointer from the host.
        let info = unsafe { &mut *info };
        let (cid, category, sub) = match index {
            0 => (PROCESSOR_CID, CLASS_PROCESSOR, SUBCATEGORIES),
            1 => (CONTROLLER_CID, CLASS_CONTROLLER, ""),
            _ => return kInvalidArgument,
        };
        info.cid = cid;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy_cstring(category, &mut info.category);
        copy_cstring(sg_core::PRODUCT_NAME, &mut info.name);
        info.classFlags = 0;
        copy_cstring(sub, &mut info.subCategories);
        copy_cstring(sg_core::VENDOR, &mut info.vendor);
        copy_cstring(sg_core::VERSION, &mut info.version);
        copy_cstring("VST 3.8.0", &mut info.sdkVersion);
        kResultOk
    }
}

/// Standard VST3 factory entry point.
#[no_mangle]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory).to_com_ptr::<IPluginFactory>().map(|p| p.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Linux module entry point.
#[cfg(target_os = "linux")]
#[no_mangle]
pub extern "system" fn ModuleEntry(_library_handle: *mut c_void) -> bool {
    true
}

/// Linux module exit point.
#[cfg(target_os = "linux")]
#[no_mangle]
pub extern "system" fn ModuleExit() -> bool {
    true
}

/// Windows module entry point.
#[cfg(target_os = "windows")]
#[no_mangle]
pub extern "system" fn InitDll() -> bool {
    true
}

/// Windows module exit point.
#[cfg(target_os = "windows")]
#[no_mangle]
pub extern "system" fn ExitDll() -> bool {
    true
}
