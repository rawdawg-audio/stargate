# Verification evidence

Everything here was produced by a command that was run; what could not run is `NOT RUN` or `BLOCKED`, with the command
that would run it. The gate-by-gate status is [acceptance.md](acceptance.md); the summary is [../../PROGRESS.md](../../PROGRESS.md).

| File | What |
|---|---|
| [acceptance.md](acceptance.md) | One row per gate of the contract (SG-01 … SG-16): evidence, command, environment, status |
| [chromatic-odyssey.md](chromatic-odyssey.md) | The 0.2 addendum's gates (CO-01 … CO-12), with the per-preset musical-response measurements |
| [mutation.md](mutation.md) | `scripts/mutation_check.py`: each critical behaviour broken in turn; its test must fail |
| [visual-manifest.md](visual-manifest.md) | `cargo xtask visual-smoke --all-scenes`: every scene, variant and preset rendered, with statistics |
| [bench.md](bench.md) | `cargo xtask bench` and `cargo xtask soak`: measured costs on the development machine |
| [hosts-and-validators.md](hosts-and-validators.md) | Hosts, validators and native GPUs: what was exercised and what was not |
| [rawdawg-host-findings.md](rawdawg-host-findings.md) | How the reference host rawDAWg drives plugins (read-only survey) |
| [screenshots/](screenshots/) | Frames from the production renderer (headless, software adapter) |
| [logs/](logs/) | Logs of runs cited elsewhere |

## Environments

* **L**: WSL2 Ubuntu 22.04 on Windows 11 (build 26300), WSLg (X11 via XWayland), wgpu on GL: Mesa llvmpipe
  (`LIBGL_ALWAYS_SOFTWARE=1`) or Mesa D3D12 (Intel UHD). No Vulkan loader, no sound card.
* **W**: the same machine's native Windows 11, test executables cross-built for `x86_64-pc-windows-gnu` and run
  through WSL interop: NVIDIA GeForce RTX 3050 Laptop (DX12/Vulkan), Intel UHD, WARP. Not an MSVC build.
* **CI** (`.github/workflows/ci.yml`): Ubuntu 22.04 with Xvfb and llvmpipe, Windows Server 2022 with WARP;
  `SG_REQUIRE_DISPLAY=1`, `SG_REQUIRE_GPU=1`. First run (48947510525, 2026-12-12): Ubuntu and the audit job
  passed; Windows failed on WARP (a shader's first-run compilation tripped the D3D12 watchdog, see SG-11) and was
  fixed.

## Reproducing

```bash
cargo test --workspace --locked
```

```bash
LIBGL_ALWAYS_SOFTWARE=1 SG_REQUIRE_DISPLAY=1 SG_REQUIRE_GPU=1 cargo test --workspace --locked
```

```bash
python3 scripts/mutation_check.py --out docs/verification/mutation.md
```

```bash
LIBGL_ALWAYS_SOFTWARE=1 cargo xtask visual-smoke --all-scenes --out artifacts/visual-smoke
```

```bash
cargo xtask package && cargo xtask abi-smoke --package dist/stargate-0.1.0-linux-x86_64
```
