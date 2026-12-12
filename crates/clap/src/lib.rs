//! Stargate as a CLAP plugin: a transparent stereo audio effect with a GPU
//! visual editor.
//!
//! Glue only: parameters, state, capture and analysis live in `sg_core`,
//! the editor in `sg_editor`. Adapted from Event Horizon's CLAP adapter
//! (same owner and licence); the audio path here is a bit-exact copy.
//!
//! Threads (CLAP names):
//!
//! * **audio-thread** ([`Processor`]): copies input to output bit for bit,
//!   applies host parameter events to the shared parameter atomics, feeds
//!   the capture ring when the editor is open and the plugin is not
//!   bypassed, and reports editor gestures to the host. No allocation,
//!   locks, I/O, FFT, GPU or waiting.
//! * **main-thread** ([`MainThread`]): parameter queries, state, the
//!   editor window (which owns the GPU session and analysis worker).
//! * the editor's UI thread (on X11 a thread of its own) only touches the
//!   instance's atomics and the gesture queue's non-real-time backlog.

use clack_extensions::audio_ports::{
    AudioPortFlags, AudioPortInfo, AudioPortInfoWriter, AudioPortType, PluginAudioPorts, PluginAudioPortsImpl,
};
use clack_extensions::gui::{
    GuiApiType, GuiConfiguration, GuiResizeHints, GuiSize, HostGui, PluginGui, PluginGuiImpl, Window as ClapWindow,
};
use clack_extensions::latency::{PluginLatency, PluginLatencyImpl};
use clack_extensions::params::{
    HostParams, ParamDisplayWriter, ParamInfo, ParamInfoFlags, ParamInfoWriter, ParamRescanFlags, PluginAudioProcessorParams,
    PluginMainThreadParams, PluginParams,
};
use clack_extensions::state::{HostState, PluginState, PluginStateImpl};
use clack_extensions::tail::{PluginTail, PluginTailImpl, TailLength};
use clack_extensions::timer::{HostTimer, PluginTimer, PluginTimerImpl, TimerId};
use clack_plugin::events::event_types::{ParamGestureBeginEvent, ParamGestureEndEvent, ParamValueEvent};
use clack_plugin::events::spaces::CoreEventSpace;
use clack_plugin::events::Pckn;
use clack_plugin::prelude::*;
use clack_plugin::stream::{InputStream, OutputStream};
use clack_plugin::utils::Cookie;
use sg_core::audio::{copy_exact, AudioTap};
use sg_core::instance::InstanceShared;
use sg_core::params::{Group, Kind, ParamId, DESCRIPTORS, PARAM_COUNT};
use sg_core::rt::{edit_epoch, EditEvent, EditKind, EditQueue, EDIT_EPOCHS};
use sg_core::state::{PluginState as SgState, MAX_STATE_BYTES};
use sg_editor::{EditorContext, EditorStatus, EditorWindow, HostHooks, HostPort, ParentWindow};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::CStr;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Capacity of the editor-to-host gesture queue.
const QUEUE_CAPACITY: usize = 1024;
/// Period of the main-thread service timer while the editor exists.
const TIMER_MS: u32 = 30;
/// Bounded size of the non-real-time backlog in front of the queue: when
/// it is full the oldest *value* event of the same parameter is replaced
/// (the newest value wins), never a begin/end.
const BACKLOG_LIMIT: usize = 4096;

/// State shared by every thread of one plugin instance.
pub struct Core {
    pub inst: Arc<InstanceShared>,
    queue: EditQueue,
    backlog: Mutex<VecDeque<EditEvent>>,
    /// Raw host pointer for the thread-safe host calls made from the editor
    /// thread. Null once the plugin is being destroyed.
    host: AtomicPtr<()>,
    dirty: AtomicBool,
    window_wants_main_thread: AtomicBool,
    active: AtomicBool,
    restores: AtomicU32,
    /// Activations so far: each starts a new capture generation.
    activations: AtomicU32,
    pub status: Arc<EditorStatus>,
}

impl Core {
    #[doc(hidden)]
    pub fn detached() -> Core {
        Core::with_host_ptr(std::ptr::null_mut())
    }

    fn new(host: &HostSharedHandle) -> Core {
        Core::with_host_ptr(std::ptr::from_ref(host.as_raw()).cast::<()>().cast_mut())
    }

    fn with_host_ptr(host: *mut ()) -> Core {
        Core {
            inst: InstanceShared::new(),
            queue: EditQueue::new(QUEUE_CAPACITY),
            backlog: Mutex::new(VecDeque::new()),
            host: AtomicPtr::new(host),
            dirty: AtomicBool::new(false),
            window_wants_main_thread: AtomicBool::new(false),
            active: AtomicBool::new(false),
            restores: AtomicU32::new(0),
            activations: AtomicU32::new(0),
            status: Arc::new(EditorStatus::default()),
        }
    }

    fn with_host<R>(&self, f: impl FnOnce(&HostSharedHandle) -> R) -> Option<R> {
        let ptr = NonNull::new(self.host.load(Ordering::Acquire))?;
        // SAFETY: the pointer was taken from the host handle given to this
        // instance and stays valid until `clap_plugin.destroy`. It is set to
        // null in `MainThread::drop`, after the editor window (the only
        // other thread that calls this) has been closed, so a non-null value
        // read here is still valid. Only thread-safe host functions are
        // called through it.
        let handle = unsafe { HostSharedHandle::from_raw(ptr.cast()) };
        Some(f(&handle))
    }

    fn wake_main_thread(&self) {
        self.with_host(|h| h.request_callback());
    }

    fn epoch(&self) -> u8 {
        edit_epoch(self.restores.load(Ordering::Acquire))
    }

    /// Queues an editor gesture for the host, keeping order. What does not
    /// fit waits in a bounded backlog (non-real-time side only).
    fn enqueue(&self, event: EditEvent) {
        let mut backlog = self.backlog.lock().unwrap_or_else(|p| p.into_inner());
        while let Some(first) = backlog.front().copied() {
            if self.queue.push(first) {
                backlog.pop_front();
            } else {
                break;
            }
        }
        if !backlog.is_empty() || !self.queue.push(event) {
            if backlog.len() >= BACKLOG_LIMIT {
                if let Some(pos) = backlog.iter().position(|e| e.kind == EditKind::Value && e.id == event.id) {
                    backlog.remove(pos);
                }
            }
            if backlog.len() < BACKLOG_LIMIT || event.kind != EditKind::Value {
                backlog.push_back(event);
            }
        }
        drop(backlog);
        if !self.active.load(Ordering::Relaxed) {
            self.wake_main_thread();
        }
    }

    fn pump_backlog(&self) {
        let mut backlog = self.backlog.lock().unwrap_or_else(|p| p.into_inner());
        while let Some(first) = backlog.front().copied() {
            if self.queue.push(first) {
                backlog.pop_front();
            } else {
                break;
            }
        }
    }

    fn has_pending_edits(&self) -> bool {
        !self.queue.is_empty() || !self.backlog.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
    }
}

/// The editor's port into this instance.
struct Port(Arc<Core>);

impl HostPort for Port {
    fn begin(&self, id: ParamId) {
        self.0.enqueue(EditEvent { kind: EditKind::Begin, id, value: 0.0, epoch: self.0.epoch() });
    }
    fn set(&self, id: ParamId, plain: f64) {
        let Some(v) = id.desc().sanitize_plain(plain) else { return };
        // Visible at once to `get_value`, state saving and hosts that do
        // not read output events; the queue reports it to hosts that do.
        self.0.inst.params.set(id, v);
        self.0.enqueue(EditEvent { kind: EditKind::Value, id, value: v, epoch: self.0.epoch() });
    }
    fn end(&self, id: ParamId) {
        self.0.enqueue(EditEvent { kind: EditKind::End, id, value: 0.0, epoch: self.0.epoch() });
    }
    fn state_changed(&self) {
        self.0.dirty.store(true, Ordering::Release);
        self.0.wake_main_thread();
    }
}

/// The plugin type registered with CLAP.
pub struct Stargate;

impl Plugin for Stargate {
    type AudioProcessor<'a> = Processor<'a>;
    type Shared<'a> = Shared<'a>;
    type MainThread<'a> = MainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&Shared<'_>>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginParams>()
            .register::<PluginState>()
            .register::<PluginLatency>()
            .register::<PluginTail>()
            .register::<PluginGui>()
            .register::<PluginTimer>();
    }
}

impl DefaultPluginFactory for Stargate {
    fn get_descriptor() -> PluginDescriptor {
        use clack_plugin::plugin::features::*;
        PluginDescriptor::new(sg_core::CLAP_ID, sg_core::PRODUCT_NAME)
            .with_vendor(sg_core::VENDOR)
            .with_url(sg_core::URL)
            .with_version(sg_core::VERSION)
            .with_description(sg_core::DESCRIPTION)
            .with_features([AUDIO_EFFECT, ANALYZER, STEREO])
    }

    fn new_shared(host: HostSharedHandle<'_>) -> Result<Shared<'_>, PluginError> {
        Ok(Shared { core: Arc::new(Core::new(&host)), host })
    }

    fn new_main_thread<'a>(host: HostMainThreadHandle<'a>, shared: &'a Shared<'a>) -> Result<MainThread<'a>, PluginError> {
        Ok(MainThread { shared, host, gui: RefCell::new(Gui::default()), timer: Cell::new(None) })
    }
}

/// Thread-safe part of an instance.
pub struct Shared<'a> {
    host: HostSharedHandle<'a>,
    pub core: Arc<Core>,
}

impl<'a> PluginShared<'a> for Shared<'a> {}

// ---------------------------------------------------------------------------
// Audio thread
// ---------------------------------------------------------------------------

/// Audio-thread half of an instance.
pub struct Processor<'a> {
    shared: &'a Shared<'a>,
    tap: AudioTap,
    renotify: [bool; PARAM_COUNT],
}

fn clap_id(id: ParamId) -> ClapId {
    ClapId::new(id.id())
}

fn param_of(id: Option<ClapId>) -> Option<ParamId> {
    ParamId::from_id(id?.get())
}

/// Age of an edit relative to the current restore generation.
#[derive(PartialEq, Eq)]
enum Age {
    Current,
    Stale,
    Ahead,
}

fn age(event: u8, now: u8) -> Age {
    match (event as u32 + EDIT_EPOCHS - now as u32) % EDIT_EPOCHS {
        0 => Age::Current,
        d if d < EDIT_EPOCHS / 2 => Age::Ahead,
        _ => Age::Stale,
    }
}

/// Reports queued editor gestures to the host as output events at `time`.
/// Values made before the last state restore are dropped (the restored
/// state is newer); begin/end always reach the host so no gesture stays
/// open. Audio-thread safe.
fn drain_editor(core: &Core, renotify: &mut [bool; PARAM_COUNT], out: &mut OutputEvents, time: u32) {
    let now = core.epoch();
    while let Some(e) = core.queue.pop() {
        let a = age(e.epoch, now);
        let _ = match e.kind {
            EditKind::Begin => out.try_push(ParamGestureBeginEvent::new(time, clap_id(e.id))).map(|_| ()),
            EditKind::End => out.try_push(ParamGestureEndEvent::new(time, clap_id(e.id))).map(|_| ()),
            EditKind::Value if a != Age::Current => Ok(()),
            EditKind::Value => {
                let ev = ParamValueEvent::new(time, clap_id(e.id), Pckn::match_all(), e.value);
                if out.try_push(ev).is_err() {
                    renotify[e.id.index()] = true;
                }
                Ok(())
            }
        };
    }
    for i in 0..PARAM_COUNT {
        if renotify[i] {
            let id = ParamId::ALL[i];
            let ev = ParamValueEvent::new(time, clap_id(id), Pckn::match_all(), core.inst.params.get(id));
            if out.try_push(ev).is_ok() {
                renotify[i] = false;
            }
        }
    }
}

fn apply_host_event(core: &Core, event: &UnknownEvent) {
    if let Some(CoreEventSpace::ParamValue(e)) = event.as_core_event() {
        if let Some(id) = param_of(e.param_id()) {
            if let Some(v) = id.desc().sanitize_plain(e.value()) {
                core.inst.params.set(id, v);
            }
        }
    }
}

impl<'a> PluginAudioProcessor<'a, Shared<'a>, MainThread<'a>> for Processor<'a> {
    fn activate(
        host: HostAudioProcessorHandle<'a>,
        _main_thread: &MainThread<'a>,
        shared: &'a Shared<'a>,
        config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        let _ = host;
        let sr = config.sample_rate;
        if !(sr.is_finite() && (sg_core::analysis::MIN_RATE as f64..=sg_core::analysis::MAX_RATE as f64).contains(&sr)) {
            return Err(PluginError::Message("unsupported sample rate"));
        }
        let core = &shared.core;
        core.inst.ring.set_sample_rate(sr.round() as u32);
        let generation = core.activations.fetch_add(1, Ordering::AcqRel).wrapping_add(1).wrapping_mul(1 << 16);
        let tap = AudioTap::new(&core.inst.ring, generation);
        core.active.store(true, Ordering::Release);
        Ok(Processor { shared, tap, renotify: [false; PARAM_COUNT] })
    }

    fn deactivate(self, _main_thread: &MainThread<'a>) {
        self.shared.core.active.store(false, Ordering::Release);
    }

    fn reset(&mut self) {
        self.tap.reset();
    }

    fn process(&mut self, _process: Process, mut audio: Audio, events: Events) -> Result<ProcessStatus, PluginError> {
        let core = &self.shared.core;
        drain_editor(core, &mut self.renotify, events.output, 0);
        // Parameters never change audio: every event updates the latest
        // value (in host order; the last one at a position wins).
        for event in events.input.iter() {
            apply_host_event(core, event);
        }
        let frames = audio.frames_count() as usize;
        let mut port = audio.port_pair(0).ok_or(PluginError::Message("no main audio port"))?;
        let mut channels = port.channels()?.into_f32().ok_or(PluginError::Message("only 32-bit float audio is supported"))?;
        if channels.channel_pair_count() != 2 {
            return Err(PluginError::Message("only stereo is supported"));
        }
        let mut bufs: [Option<&mut [f32]>; 2] = [None, None];
        for (slot, pair) in bufs.iter_mut().zip(channels.iter_mut()) {
            *slot = match pair {
                ChannelPair::InputOutput(input, output) => {
                    if input.len() != output.len() {
                        return Err(PluginError::Message("input and output lengths differ"));
                    }
                    copy_exact(input, output);
                    Some(output)
                }
                // In place: the buffer already holds the input, which is the output.
                ChannelPair::InPlace(buf) => Some(buf),
                // No input connected: the passthrough of nothing is silence.
                ChannelPair::OutputOnly(output) => {
                    output.fill(0.0);
                    Some(output)
                }
                ChannelPair::InputOnly(_) => None,
            };
        }
        if let [Some(left), Some(right)] = bufs {
            let n = frames.min(left.len()).min(right.len());
            let bypass = core.inst.params.get(ParamId::Bypass) >= 0.5;
            self.tap.after_block(&core.inst.ring, &left[..n], &right[..n], bypass);
        }
        core.inst.telemetry.blocks.fetch_add(1, Ordering::Relaxed);
        core.inst.telemetry.frames.fetch_add(frames as u64, Ordering::Relaxed);
        Ok(ProcessStatus::ContinueIfNotQuiet)
    }
}

impl PluginAudioProcessorParams for Processor<'_> {
    fn flush(&mut self, input: &InputEvents, output: &mut OutputEvents) {
        let core = &self.shared.core;
        drain_editor(core, &mut self.renotify, output, 0);
        for event in input.iter() {
            apply_host_event(core, event);
        }
    }
}

impl PluginTailImpl for Processor<'_> {
    fn get(&self) -> TailLength {
        // A passthrough has no tail.
        TailLength::Finite(0)
    }
}

// ---------------------------------------------------------------------------
// Main thread
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Gui {
    created: bool,
    scale: f64,
    size: Option<(u32, u32)>,
    window: Option<Rc<EditorWindow>>,
}

impl Gui {
    fn scale(&self) -> f64 {
        if self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    fn default_size(&self) -> (u32, u32) {
        sg_editor::default_size(self.scale())
    }

    fn limits(&self) -> ((u32, u32), (u32, u32)) {
        let s = self.scale();
        let px = |v: u32| (v as f64 * s).round() as u32;
        ((px(sg_editor::MIN_SIZE.0), px(sg_editor::MIN_SIZE.1)), (px(sg_editor::MAX_SIZE.0), px(sg_editor::MAX_SIZE.1)))
    }
}

/// Main-thread half of an instance.
pub struct MainThread<'a> {
    shared: &'a Shared<'a>,
    host: HostMainThreadHandle<'a>,
    gui: RefCell<Gui>,
    timer: Cell<Option<TimerId>>,
}

impl MainThread<'_> {
    fn service(&self) {
        let core = &self.shared.core;
        if core.window_wants_main_thread.swap(false, Ordering::AcqRel) {
            let window = self.gui.try_borrow().ok().and_then(|gui| gui.window.clone());
            if let Some(w) = window {
                w.host_main_thread_callback();
            }
        }
        if core.dirty.swap(false, Ordering::AcqRel) {
            if let Some(ext) = self.host.get_extension::<HostState>() {
                ext.mark_dirty(&self.host);
            }
        }
        core.pump_backlog();
        if core.has_pending_edits() && !core.active.load(Ordering::Acquire) {
            if let Some(ext) = self.host.get_extension::<HostParams>() {
                ext.request_flush(&self.shared.host);
            }
        }
    }

    fn close_window(&self) {
        let window = self.gui.borrow_mut().window.take();
        drop(window);
    }

    fn stop_timer(&self) {
        if let Some(id) = self.timer.take() {
            if let Some(ext) = self.host.get_extension::<HostTimer>() {
                let _ = ext.unregister_timer(&self.host, id);
            }
        }
    }
}

impl<'a> PluginMainThread<'a, Shared<'a>> for MainThread<'a> {
    fn on_main_thread(&self) {
        self.service();
    }
}

impl Drop for MainThread<'_> {
    fn drop(&mut self) {
        // Close the editor (its thread, GPU session and worker) first, then
        // forbid host calls.
        self.close_window();
        self.stop_timer();
        self.shared.core.host.store(std::ptr::null_mut(), Ordering::Release);
    }
}

impl PluginAudioPortsImpl for MainThread<'_> {
    fn count(&self, _is_input: bool) -> u32 {
        1
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut AudioPortInfoWriter) {
        if index != 0 {
            return;
        }
        writer.set(&AudioPortInfo {
            id: ClapId::new(0),
            name: if is_input { b"Input" } else { b"Output" },
            channel_count: 2,
            flags: AudioPortFlags::IS_MAIN,
            port_type: Some(AudioPortType::STEREO),
            in_place_pair: Some(ClapId::new(0)),
        });
    }
}

impl PluginLatencyImpl for MainThread<'_> {
    fn get(&self) -> u32 {
        0
    }
}

fn module_of(group: Group) -> &'static [u8] {
    match group {
        Group::Scene => b"Scene",
        Group::Audio => b"Audio",
        Group::Motion => b"Motion",
        Group::Geometry => b"Geometry",
        Group::Look => b"Look",
        Group::Color => b"Colour",
        Group::Utility => b"",
    }
}

fn info_flags(id: ParamId) -> ParamInfoFlags {
    let d = id.desc();
    let mut f = ParamInfoFlags::empty();
    if d.automatable {
        f |= ParamInfoFlags::IS_AUTOMATABLE;
    }
    if d.is_stepped() {
        f |= ParamInfoFlags::IS_STEPPED;
    }
    if d.kind == Kind::Enum {
        f |= ParamInfoFlags::IS_ENUM;
    }
    if d.is_bypass {
        f |= ParamInfoFlags::IS_BYPASS;
    }
    f
}

impl PluginMainThreadParams for MainThread<'_> {
    fn count(&self) -> u32 {
        PARAM_COUNT as u32
    }

    fn get_info(&self, param_index: u32, info: &mut ParamInfoWriter) {
        let Some(d) = DESCRIPTORS.get(param_index as usize) else { return };
        info.set(&ParamInfo {
            id: clap_id(d.id),
            flags: info_flags(d.id),
            cookie: Cookie::empty(),
            name: d.label.as_bytes(),
            module: module_of(d.group),
            min_value: d.min,
            max_value: d.max,
            default_value: d.default,
        });
    }

    fn get_value(&self, param_id: ClapId) -> Option<f64> {
        let id = ParamId::from_id(param_id.get())?;
        Some(self.shared.core.inst.params.get(id))
    }

    fn value_to_text(&self, param_id: ClapId, value: f64, writer: &mut ParamDisplayWriter) -> std::fmt::Result {
        let id = ParamId::from_id(param_id.get()).ok_or(std::fmt::Error)?;
        if !value.is_finite() {
            return Err(std::fmt::Error);
        }
        writer.write_str(&id.desc().format_plain(value.clamp(id.desc().min, id.desc().max)))
    }

    fn text_to_value(&self, param_id: ClapId, text: &CStr) -> Option<f64> {
        let id = ParamId::from_id(param_id.get())?;
        id.desc().parse_plain(text.to_str().ok()?)
    }

    fn flush(&self, input: &InputEvents, output: &mut OutputEvents) {
        let core = &self.shared.core;
        core.pump_backlog();
        let mut renotify = [false; PARAM_COUNT];
        drain_editor(core, &mut renotify, output, 0);
        for event in input.iter() {
            apply_host_event(core, event);
        }
    }
}

impl PluginStateImpl for MainThread<'_> {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        output.write_all(&self.shared.core.inst.state().to_bytes())?;
        Ok(())
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        // Bounded read: one byte past the limit is enough to know it is too big.
        let mut bytes = Vec::new();
        input.take(MAX_STATE_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        // Validate completely before touching anything.
        let state = SgState::from_bytes(&bytes).map_err(|e| PluginError::Error(e.to_string().into()))?;
        let core = &self.shared.core;
        // A new generation first: editor values made before this point are
        // older than the state being restored.
        core.restores.fetch_add(1, Ordering::AcqRel);
        core.inst.apply_state(&state);
        if let Some(ext) = self.host.get_extension::<HostParams>() {
            ext.rescan(&self.host, ParamRescanFlags::VALUES);
        }
        Ok(())
    }
}

impl PluginTimerImpl for MainThread<'_> {
    fn on_timer(&self, timer_id: TimerId) {
        if self.timer.get() == Some(timer_id) {
            self.service();
        }
    }
}

fn platform_api() -> Option<GuiApiType<'static>> {
    if cfg!(target_os = "linux") {
        Some(GuiApiType::X11)
    } else if cfg!(target_os = "windows") {
        Some(GuiApiType::WIN32)
    } else {
        None
    }
}

impl PluginGuiImpl for MainThread<'_> {
    fn is_api_supported(&self, configuration: GuiConfiguration) -> bool {
        !configuration.is_floating && Some(configuration.api_type) == platform_api()
    }

    fn get_preferred_api(&self) -> Option<GuiConfiguration<'_>> {
        platform_api().map(|api_type| GuiConfiguration { api_type, is_floating: false })
    }

    fn create(&self, configuration: GuiConfiguration) -> Result<(), PluginError> {
        if !self.is_api_supported(configuration) {
            return Err(PluginError::Message("unsupported GUI configuration"));
        }
        let mut gui = self.gui.borrow_mut();
        if gui.created {
            return Err(PluginError::Message("GUI already created"));
        }
        gui.created = true;
        gui.size = None;
        drop(gui);
        if self.timer.get().is_none() {
            if let Some(ext) = self.host.get_extension::<HostTimer>() {
                self.timer.set(ext.register_timer(&self.host, TIMER_MS).ok());
            }
        }
        Ok(())
    }

    fn destroy(&self) {
        self.close_window();
        self.stop_timer();
        let mut gui = self.gui.borrow_mut();
        gui.created = false;
        gui.size = None;
    }

    fn set_scale(&self, scale: f64) -> Result<(), PluginError> {
        if !(scale.is_finite() && (0.25..=8.0).contains(&scale)) {
            return Err(PluginError::Message("unsupported scale"));
        }
        self.gui.borrow_mut().scale = scale;
        Ok(())
    }

    fn get_size(&self) -> Option<GuiSize> {
        let gui = self.gui.borrow();
        if !gui.created {
            return None;
        }
        let (width, height) = gui.window.as_ref().and_then(|w| w.size()).or(gui.size).unwrap_or_else(|| gui.default_size());
        Some(GuiSize { width, height })
    }

    fn can_resize(&self) -> bool {
        true
    }

    fn get_resize_hints(&self) -> Option<GuiResizeHints> {
        Some(GuiResizeHints {
            can_resize_horizontally: true,
            can_resize_vertically: true,
            strategy: clack_extensions::gui::AspectRatioStrategy::Disregard,
        })
    }

    fn adjust_size(&self, size: GuiSize) -> Option<GuiSize> {
        let gui = self.gui.borrow();
        let (min, max) = gui.limits();
        Some(GuiSize { width: size.width.clamp(min.0, max.0), height: size.height.clamp(min.1, max.1) })
    }

    fn set_size(&self, size: GuiSize) -> Result<(), PluginError> {
        let mut gui = self.gui.borrow_mut();
        if !gui.created {
            return Err(PluginError::Message("GUI not created"));
        }
        let (min, max) = gui.limits();
        if size.width < min.0 || size.height < min.1 || size.width > max.0 || size.height > max.1 {
            return Err(PluginError::Message("size outside the supported range"));
        }
        gui.size = Some((size.width, size.height));
        if let Some(w) = &gui.window {
            w.resize(size.width, size.height).map_err(|_| PluginError::Message("resize failed"))?;
        }
        Ok(())
    }

    fn set_parent(&self, window: ClapWindow) -> Result<(), PluginError> {
        let parent = if let Some(id) = window.as_x11_handle() {
            // The CLAP X11 handle is a C `unsigned long`: 64 bits on Linux.
            #[allow(clippy::unnecessary_cast)]
            ParentWindow::X11(id as u32)
        } else if let Some(hwnd) = window.as_win32_hwnd() {
            ParentWindow::Win32(hwnd as isize)
        } else {
            return Err(PluginError::Message("unsupported parent window type"));
        };
        let mut gui = self.gui.borrow_mut();
        if !gui.created {
            return Err(PluginError::Message("GUI not created"));
        }
        if gui.window.is_some() {
            return Err(PluginError::Message("parent already set"));
        }
        let size = gui.size.unwrap_or_else(|| gui.default_size());
        let core = self.shared.core.clone();
        let wake = core.clone();
        let resize = core.clone();
        let hooks = HostHooks {
            call_main_thread: Some(Box::new(move || {
                wake.window_wants_main_thread.store(true, Ordering::Release);
                wake.wake_main_thread();
            })),
            request_resize: Some(Box::new(move |w, h| {
                resize
                    .with_host(|host| match host.get_extension::<HostGui>() {
                        Some(ext) => ext.request_resize(host, w, h).is_ok(),
                        None => false,
                    })
                    .unwrap_or(false)
            })),
            destroyed: None,
        };
        let fallback = (gui.scale > 0.0).then_some(gui.scale);
        let ctx = EditorContext { inst: core.inst.clone(), port: Arc::new(Port(core.clone())), status: core.status.clone() };
        let window = EditorWindow::open(parent, size, false, fallback, ctx, hooks)
            .map_err(|e| PluginError::Error(format!("could not create the editor window: {e}").into()))?;
        gui.window = Some(Rc::new(window));
        Ok(())
    }

    fn set_transient(&self, _window: ClapWindow) -> Result<(), PluginError> {
        Err(PluginError::Message("floating windows are not supported"))
    }

    fn show(&self) -> Result<(), PluginError> {
        match &self.gui.borrow().window {
            Some(w) => w.show().map_err(|_| PluginError::Message("show failed")),
            None => Err(PluginError::Message("no editor window")),
        }
    }

    fn hide(&self) -> Result<(), PluginError> {
        match &self.gui.borrow().window {
            Some(w) => w.hide().map_err(|_| PluginError::Message("hide failed")),
            None => Err(PluginError::Message("no editor window")),
        }
    }
}

clack_export_entry!(SinglePluginEntry<Stargate>);
