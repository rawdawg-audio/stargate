# ADR 0002 — Real-time path, threads and native GUI embedding

Status: accepted · 2026-12-12

## Decision

1. **Audio thread = copy + atomics.** `process` copies input to output with `copy_from_slice` (a `memcpy`) or leaves
   an in-place buffer untouched, applies host parameter events to `SharedParams` (atomics), and — only while an
   editor view is open and the plugin is not bypassed — pushes the block into the capture ring. It never allocates,
   locks, waits, formats, logs, does I/O, FFT or GPU work. Parameters never influence audio.
2. **Capture ring** (`sg_core::capture`): 256 chunks × 64 stereo frames (16384 frames) allocated at instance
   creation; chunks carry absolute sample index and generation; single producer (audio) / single consumer (worker);
   full ring drops new frames and counts them; samples stored as `f32` bit patterns in atomics, so core stays
   `#![forbid(unsafe_code)]`.
3. **Analysis worker** (`sg_core::worker`): one thread per open view, started when the editor window's GPU session is
   created, stopped and joined when it is dropped. Polls every 5 ms, never waits on the audio thread, discards backlog
   beyond 250 ms (recording a gap), publishes the latest frame through a seqlock mailbox at most 60×/s of audio.
4. **Editor**: baseview child window (X11 incl. XWayland, Win32 `HWND`), wgpu surface on that window, egui painted
   with `egui-wgpu` on the same device; the scene is rendered into an offscreen texture shown as an egui image. On
   Windows everything runs on the host's UI thread driven by its message loop; on X11 baseview runs the child
   window's X connection on a plugin-owned thread, which also owns the GPU session. Host calls are marshalled to the
   main thread (CLAP `request_callback` + `timer-support`; VST3 `IRunLoop` on Linux).
5. **Nothing at scan/init/activate**: no window, GPU device or worker until the host opens the editor (CLAP
   `gui.set_parent`, VST3 `IPlugView::attached` — not `createView`, which rawDAWg calls during its scan).
6. **Frame pacing**: an 8 ms baseview timer requests redraws; `draw` renders at most at the preference cap (30/60
   fps) and never spins. Surface present mode Mailbox → Immediate → Fifo, latency ≤ 2 frames, so the host's UI
   thread is not blocked on vsync where avoidable.
7. **Failure isolation**: GPU creation and every editor frame run inside `catch_unwind`; wgpu's uncaptured-error
   handler records instead of panicking; device loss sets a flag. Failures disable drawing and are shown; they cannot
   reach the audio thread (which shares only atomics with the editor).

## Failure model

| Situation | Behaviour | Evidence |
|---|---|---|
| No GPU / no adapter for the surface | hardware → software adapter → editor refuses to open with the reason; audio, params, state unaffected | SG-11 tests |
| Scene kernel fails to compile / validate | that engine draws nothing; diagnostic + Retry in the viewport; UI and audio continue | renderer tests |
| Device lost mid-session | renderer recreated at most 3 times, then diagnostic | session code |
| Worker stalls | ring fills, new frames dropped and counted; audio unaffected | SG-02 saturation test |
| Editor closed while capture runs | capture switched off, worker joined, GPU released on the window thread | SG-13 thread-count assertion |
| Host stops calling `process` | features stop arriving; after 0.5 s the scene decays to autonomous motion | session |
| Hidden / minimized | drawing and capture stop; resume without catch-up | `EditorWindow::hide` |

## Accepted limitations

1. Editor embedding: X11 (incl. XWayland) and Win32 only; no floating window, no native Wayland.
2. Linux graphics libraries loaded while the editor creates its device and draws its first frames are pinned
   (`RTLD_NODELETE`) for the life of the host process (Event Horizon's finding; unloading them crashes hosts).
3. WSL's hardware D3D12 OpenGL driver leaves 4 driver threads per device creation (measured; with llvmpipe the
   count returns exactly). Tests on WSL use `LIBGL_ALWAYS_SOFTWARE=1`.
4. NVIDIA's Windows Vulkan swap chain is not captured by `PrintWindow`; DX12 is preferred on Windows (ADR 0004).
5. rawDAWg ignores CLAP `request_callback`, `state.mark_dirty` and output events: edits are written to the shared
   parameters directly (rawDAWg polls `get_value`); route/preference edits reach a rawDAWg project only when the host
   next saves state (documented in `docs/verification/rawdawg-host-findings.md`).
