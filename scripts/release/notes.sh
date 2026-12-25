#!/usr/bin/env bash
# Writes the header of the release notes to stdout.
#
#   scripts/release/notes.sh <version> <tag> <owner/repo>
set -euo pipefail
version="${1:?usage: notes.sh <version> <tag> <owner/repo>}"
tag="${2:?usage: notes.sh <version> <tag> <owner/repo>}"
repo="${3:?usage: notes.sh <version> <tag> <owner/repo>}"
cat <<NOTES
**Stargate ${version}**: a transparent stereo effect whose editor renders 15 audio-reactive geometry engines on the GPU, as CLAP and VST3.

> Packages are **unsigned**. Release gates that need real DAWs, native GPUs, validators or
> viewing by a person are tracked as open in
> [PROGRESS.md](https://github.com/${repo}/blob/${tag}/PROGRESS.md).

| Platform | File |
|---|---|
| Ubuntu (x86-64) | \`stargate-${version}-linux-x86_64.tar.gz\` |
| Windows (x64) | \`stargate-${version}-windows-x86_64.zip\` |

Each archive holds \`Stargate.clap\`, the \`Stargate.vst3\` bundle, the licence,
the third-party notices and \`INSTALL.txt\`. No administrator rights are needed:

| | CLAP | VST3 |
|---|---|---|
| Ubuntu | \`~/.clap/\` | \`~/.vst3/\` |
| Windows | \`%LOCALAPPDATA%\\Programs\\Common\\CLAP\\\` | \`%LOCALAPPDATA%\\Programs\\Common\\VST3\\\` |

Copy the two items there, rescan plugins in your host and insert Stargate as an effect.
To verify a download, put \`SHA256SUMS.txt\` next to it and run
\`sha256sum --ignore-missing -c SHA256SUMS.txt\` on Ubuntu. On Windows, compare the output of
\`Get-FileHash stargate-${version}-windows-x86_64.zip\` in PowerShell with the line in that file.
See the
[user guide](https://github.com/${repo}/blob/${tag}/docs/USER_GUIDE.md).
NOTES
