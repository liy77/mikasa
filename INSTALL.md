# Install Mikasa / Instale o Mikasa

[Português (Brasil)](docs/pt-br/INSTALL.md) · [English](docs/en/INSTALL.md) · [Guia no site](https://liy77.github.io/mikasa/docs/pt-br/install/)

## 1. Terminal: curl + Bash

Use Bash on Linux or macOS, or Git Bash on Windows. Have Git, curl and
stable Rust/Cargo with the host build tools (C compiler, linker and CMake).
On Windows, use the MSVC Rust toolchain with the C++ Build Tools and
Windows SDK. The script builds the current CLI from source and puts
`mikasa` and `astra` in your user directory. It does not install Python,
request administrator privileges, or edit your shell settings.

```sh
curl -fLSs --proto '=https' https://raw.githubusercontent.com/liy77/mikasa/main/scripts/install-sdk.sh -o install-mikasa.sh &&
  bash install-mikasa.sh
```

You can read the downloaded script before running it. The default bin directory
is `$HOME/.local/bin`. Add it to your current Bash session if it is not on
`PATH`, then confirm both commands:

```sh
export PATH="$HOME/.local/bin:$PATH"
mikasa --version
astra --version
```

Use `--with-lsp` for the language server, `--bin-dir DIR` for a different
destination, or `--version REF` to build a full commit SHA or tag. Editor
extensions, agent skills, and JIT are not installed by this script. See the
localized guides for manual installation, requirements and troubleshooting.

## 2. Agent / Agente

Send your coding agent this request:

> Install the Mikasa SDK for my user account. Follow https://github.com/liy77/mikasa/blob/main/INSTALL.md. Detect my OS and CPU architecture and check which prerequisites are installed. Use the official source to build current `main`; do not substitute older release binaries without telling me. Install in a user-owned directory without sudo, Python, or system-wide changes. If a prerequisite is missing, identify it before changing the machine. Run `mikasa --version` and `astra --version` and report the executable paths.

This installs the current source, not a binary from an old release.
The installed Astra can run supported Mikasa programs without invoking
Rust or Cargo; compiling the SDK and using the Rust backend still require
them. If you need a prebuilt CLI, the older
[nightly-2026-11-23](https://github.com/liy77/mikasa/releases/tag/nightly-2026-11-23)
has platform binaries; it does not include all features documented for current
`main`.
