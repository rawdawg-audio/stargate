# rawDAWg as a host for Stargate — findings from reading its source

Read-only inspection of `rawdawg-audio/rawDAWg` at `ef18f646401d3482074f7ade084bb3d475c84aef` (2026-12-12). Line
references are into `crates/plugin-host/src/` unless stated. Nothing in rawDAWg was changed, built or run for this
document; these are statements about its code, to be confirmed by running it (SG-15).

## Scanning

* Paths: Linux CLAP `$HOME/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap`, plus `CLAP_PATH`; Linux VST3 `$HOME/.vst3`,
  `/usr/lib/vst3`, `/usr/local/lib/vst3`; Windows `%COMMONPROGRAMFILES%\CLAP|VST3` and
  `%LOCALAPPDATA%\Programs\Common\CLAP|VST3` (`scan.rs:31-72`). Extra folders in Settings › Plugins.
* Each module is scanned in a subprocess (`rawdawg --scan-plugin <path> --scan-format clap|vst3`), 15 s timeout,
  crash/timeout quarantined until the file changes (`scan.rs:212-276`, `catalog.rs:99-108`).
* CLAP scan calls `init()` and reads ports/params/gui presence, no activation and no host extensions
  (`describe.rs:57-84`). **VST3 scan calls `createView("editor")` and releases the view without attaching it**
  (`vst3.rs:594-686`): Stargate creates nothing GPU-related before `attached()`.

## CLAP hosting

* Host extensions offered: `timer-support`, `gui`, `params` (`request_flush`, `rescan`, `clear`), `posix-fd-support`
  (`host.rs:184-191`). Not offered: `state` (no `mark_dirty`), `latency`, `tail`, `audio-ports`, `log`,
  `thread-check`.
* `request_callback`, `request_restart`, `request_process` and `params.rescan` are recorded but never acted on
  (`host.rs:46-56,167-170`). Stargate's main-thread servicing therefore relies on `timer-support`, which rawDAWg
  services only while the editor is open — the only time Stargate needs it.
* Output events from `process` are discarded; rawDAWg polls `params.get_value`. Stargate's editor writes every edit
  to the shared parameter store immediately, so polling hosts see it.
* Editor: embedded X11/Win32 only; `set_scale(1.0)` always; `set_size` is not called at open; resize requests are
  applied on the next UI frame (`clap.rs:390-512`). Linux parent window requires a 24-bit TrueColor visual; the
  Windows host window is not user-resizable.
* Audio: separate input/output buffers (never in place), output zeroed before `process`; live blocks up to 8192;
  rates 44.1–192 kHz; process status/SLEEP ignored.

## VST3 hosting

* `X11EmbedWindowID` / `HWND`; `IRunLoop` with timers and fds on Linux; `resizeView` honoured next frame; no
  `setContentScaleFactor`; `beginEdit`/`endEdit` are no-ops, `performEdit` forwarded to the processor;
  `restartComponent` flags ignored (`vst3.rs:789-1156`).
* Activation: all buses `kStereo`, `kSample32` required, `setupProcessing(kRealtime, f32, max block, rate)`,
  `setActive(1)`, `setProcessing(1)` on the main thread (`vst3.rs:1189-1248`).

## Consequences for Stargate (no host-specific code; documented behaviour only)

| rawDAWg behaviour | Effect on Stargate |
|---|---|
| Offline export runs no third-party plugin (`audio-engine/src/offline.rs:143`) | The exported audio is identical anyway (Stargate is a copy); visuals are never part of a host export — use `cargo xtask render` |
| No `state.mark_dirty`, state saved only on detected parameter changes or closing the editor | Route/preference edits alone may not reach the project until the next save trigger |
| Bypass parameter never driven; insert bypass skips `process` | Visual display decays to idle when the host stops calling `process` |
| `set_scale` always 1.0 | Editor uses the window's own scale factor where baseview reports one |
