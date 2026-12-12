# Hosts, validators and native GPUs

What has been exercised with real plugin hosts, validators and GPUs, and what has not. Nothing here is claimed
beyond the command that ran.

## Exercised

| What | How | Result |
|---|---|---|
| CLAP ABI, built library | `crates/clap/tests/sg01_clap_abi.rs`: `clap_entry` via `dlopen`, a clack host | PASS (L, W) |
| VST3 ABI, built library | `crates/vst3/tests/sg01_vst3_abi.rs`: `GetPluginFactory`, COM interfaces | PASS (L, W) |
| Packaged binaries | `cargo xtask abi-smoke --package dist/stargate-0.1.0-<os>-x86_64`: the files a user installs, loaded like a host; identity, version, class IDs, latency/tail 0, arbitrary bit patterns pass bit for bit | PASS (Linux package on L; Windows package, gnu cross-build, on native W) |
| Editor embedding, CLAP and VST3 | `sg13_clap_gui`, `sg13_vst3_gui`: real X11 / HWND parent windows, child-window pixels show the panels and the GPU viewport, resize, hide/show, open/close rounds, thread count back to baseline | PASS (L: llvmpipe, Mesa D3D12; W: DX12 on RTX 3050, WARP) |
| rawDAWg's scan behaviour | VST3 view created and released without `attached` creates no window or thread (`sg13_vst3_gui`) | PASS (L) |

## Not run

| What | Why | Command / procedure |
|---|---|---|
| rawDAWg journey (scan, insert, open the editor, automate, save and reopen the session) | needs the host built and run by hand with `HOME`/`XDG_CONFIG_HOME` in a scratch directory; not done in this session | build rawDAWg at the recorded commit, install the package with `cargo xtask install --from dist/stargate-0.1.0-linux-x86_64 --clap-dir <scratch>/.clap --vst3-dir <scratch>/.vst3`, run with `HOME=<scratch> XDG_CONFIG_HOME=<scratch>/.config` |
| Other DAWs (Reaper, Bitwig, Ardour, Ableton Live, FL Studio, Cubase) | not available on this machine | per host: insert Stargate on a stereo track, open and close the editor while playing, automate scene and travel, save, reopen, compare the output with the input (null test) |
| `clap-validator` | not installed (no network installation was made) | `clap-validator validate dist/stargate-0.1.0-linux-x86_64/Stargate.clap` |
| `pluginval` | not installed | `pluginval --strictness-level 10 --validate dist/stargate-0.1.0-linux-x86_64/Stargate.vst3` |
| Steinberg VST3 validator | not built | `validator dist/stargate-0.1.0-linux-x86_64/Stargate.vst3` from the VST3 SDK |
| Native Ubuntu with a hardware GPU (Vulkan) | development machine is WSL (no Vulkan loader) | `SG_REQUIRE_GPU=1 SG_BACKEND=vulkan cargo test --workspace --locked` and `cargo xtask bench` on a Linux machine with a GPU |
| MSVC Windows build | only the gnu cross-build was made | `cargo build --workspace --release --locked` on Windows with the MSVC toolchain, then the test suite |
| Frame-rate targets (30 fps at 1280×720 Medium, 60 fps at 1920×1080 on a benchmarked discrete GPU) | needs a measured discrete GPU; the bench here ran on a software adapter | `cargo xtask bench --width 1920 --height 1080 --tier high` on the target GPU |
| Viewing by a person (coherent drift, depth, no inappropriate strobe, no stock effects) | needs a person | watch each preset for a minute with sine, chord, drone and noise fixtures (`cargo xtask fixture`) |
