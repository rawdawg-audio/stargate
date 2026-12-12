# Security Policy

## Supported versions

Only the latest commit on `main` and the latest published release are supported. There are no
maintained release branches.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Report them privately through
[GitHub private vulnerability reporting](https://github.com/rawdawg-audio/stargate/security/advisories/new).
Include the affected version or commit, the plugin format (CLAP or VST3), the host and operating
system, the GPU and driver if the editor is involved, the steps or file that reproduce it, and the
impact you expect. You should get an acknowledgement within a week.

## What counts as a security issue

Stargate is native code that runs inside a host's process. It reads state that hosts store in
sessions and preset files (`.stargatepreset`) that people exchange, processes audio it does not
control, and drives the GPU from its editor. These are treated as security issues:

- a crafted state or preset document that crashes the plugin, hangs it, makes it allocate without
  bound, or is partly applied instead of being rejected as a whole;
- reading or writing preset files outside the preset folder (path traversal, names that escape
  the folder);
- input audio, parameter values or automation (including non-finite and far out-of-range values)
  that change the output (Stargate's output must equal its input bit for bit), or that make the
  audio thread block, allocate or panic;
- memory-safety problems in the plugin's own `unsafe` code (the CLAP and VST3 adapters, the
  editor's window embedding and library pinning, FFI);
- a GPU or driver failure that takes the host down instead of being reported in the editor;
- release archives that do not match the published checksums or the tagged source.

Not security issues:

- a crash, hang or limitation **inside a host** that follows from the host's own behaviour while
  Stargate stays within the plugin standard (open a host-compatibility issue);
- slow rendering, visual glitches or other bugs without a security impact (open a bug report);
- the editor reporting that no usable GPU adapter exists (a documented limitation; audio still
  passes through unchanged).

Photosensitivity: the visuals move continuously. Comfort mode is on by default and the visuals
are tested against flashing, but photosensitivity safety is not guaranteed.

Releases are unsigned until the maintainer decides on signing; verify downloads with the
`SHA256SUMS.txt` attached to each release.
