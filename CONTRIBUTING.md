# Contributing to Stargate

Thank you for helping. Stargate is a transparent CLAP/VST3 stereo effect whose editor renders
audio-reactive geometry on the GPU. Two things are not negotiable:

* **Audio is sacred.** The output equals the input bit for bit, with zero latency and zero tail.
  The audio callback never allocates, locks, waits, logs, formats, touches the GPU or the UI, or
  panics. Analysis works on a copy.
* **Mathematics is sacred.** A scene named after a geometry renders that geometry (hyperbolic
  geodesics, S³ great circles, real 4D polytopes, real substitution tilings…). Approximations are
  documented in [docs/GEOMETRY.md](docs/GEOMETRY.md) and labelled in the editor. A control that
  does nothing in a scene is disabled there, with the reason.

The contract is [Stargate-TDD.md](Stargate-TDD.md); the state of each gate is in
[PROGRESS.md](PROGRESS.md) and [docs/verification/acceptance.md](docs/verification/acceptance.md).

## Building and checking

Rust 1.99.0 is pinned in `rust-toolchain.toml`. On Ubuntu:

```bash
sudo apt install build-essential pkg-config libx11-dev libx11-xcb-dev libxcb1-dev libxcursor-dev libxkbcommon-dev libgl1-mesa-dev libegl1-mesa-dev
```

Before every commit:

```bash
cargo fmt --all -- --check
```

```bash
cargo clippy --workspace --all-targets --locked -- -D warnings
```

```bash
cargo test --workspace --locked
```

```bash
cargo build --workspace --release --locked
```

The editor and GPU tests need a display and an adapter. Without them they print `NOT RUN`; with
`SG_REQUIRE_DISPLAY=1` / `SG_REQUIRE_GPU=1` (as in CI) a missing display or adapter is a failure.
On machines without a GPU driver, Mesa's software rasterizer works: `LIBGL_ALWAYS_SOFTWARE=1`.

## Tests

* Test the real thing: the built plugin libraries through `clap_entry` / `GetPluginFactory`, real
  native windows, the production WGSL on a real adapter, compared with CPU references.
* A new test of a behaviour gets a mutation in `scripts/mutation_check.py`: break the behaviour,
  see the test fail for the right reason, restore.
* Never lower a threshold to make a test pass without understanding why it failed. Several
  tests in this repository exist because a "failing" test turned out to be right.
* Evidence goes into [docs/verification/](docs/verification/README.md). What cannot run on your
  machine is `NOT RUN` or `BLOCKED`, with the command that would run it.

## Pull requests

One topic per pull request; the summary line says what changed, the body why. List what users will
notice under *Unreleased* in [CHANGELOG.md](CHANGELOG.md); before a release that section gets the new version, and the
status note in the README is updated. CI runs the whole
gate on Ubuntu and Windows (software GPU on both). Shader changes need the GPU probe tests of
the affected engine; new controls need their meaning in `crates/core/src/scenes.rs`.

Stable identities (CLAP ID, VST3 class IDs, parameter IDs and keys, engine IDs, the state format)
never change; see [ADR 0001](docs/adr/0001-scope-identities.md).

By contributing you agree that your contribution is licensed under the project's licence
(GNU AGPL v3 or later, see [LICENSE](LICENSE)). Please follow the
[code of conduct](CODE_OF_CONDUCT.md).
