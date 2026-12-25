# Installing Mikasa

[Português (Brasil)](../pt-br/INSTALL.md)

The SDK provides `mikasa` (the Rust transpiler and project CLI), `astra` (the
VM and native compiler), and `mikasa-lsp` (the language server). The main source
extension is `.mika`. The SDK can be installed without Python.

## Install from the terminal with curl

Use Bash on Linux or macOS, or Git Bash on Windows. Have Git, curl, stable Rust/Cargo, a C compiler, linker and CMake. On Windows use the MSVC Rust toolchain with the C++ Build Tools and Windows SDK. This builds the official source instead of downloading an old release. The installer puts `mikasa` and `astra` in `$HOME/.local/bin`; it does not edit PATH, use sudo, or require Python.

```sh
curl -fLSs --proto '=https' https://raw.githubusercontent.com/liy77/mikasa/main/scripts/install-sdk.sh -o install-mikasa.sh &&
  bash install-mikasa.sh
```

You can inspect the downloaded script before running it. Use `--with-lsp` to include the language server, `--bin-dir DIR` for a different destination, or `--version REF` to pin a full commit or a tag.

## Install with a coding agent

> Install the Mikasa SDK using the [official INSTALL.md](https://github.com/liy77/mikasa/blob/main/INSTALL.md). Check the platform and prerequisites, install to my user directory without sudo or Python, and verify with `mikasa --version` and `astra --version`.

## Manually install a published release

Choose the version based on the features you need. The stable `v0.26.6` comes from the Copper era and is not equivalent to current `main`. The [November 23 nightly](https://github.com/liy77/mikasa/releases/tag/nightly-2026-11-23) provides prebuilt binaries but does not cover all new features.


Download the asset for your OS and CPU from [GitHub Releases](https://github.com/liy77/mikasa/releases).
Rename it to the command you want to run: for example,
`mikasa-linux-x86_64` to `mikasa`, or `mikasa-windows-x86_64.exe` to
`mikasa.exe`. Do the same for `astra` and `mikasa-lsp` if needed.

On Linux or macOS, put the renamed binaries on your `PATH` and make them
executable (`chmod +x mikasa astra mikasa-lsp` if you downloaded all three).
On Windows, put the `.exe` files in a directory in your user `PATH`, then
open a new terminal.

Using the Mikasa Rust backend or building the SDK from source requires Rust
and Cargo. Astra can execute supported pure Mikasa programs and compile its
native subset without invoking either tool. Astra's Rust interoperability is
a separate path and may need Cargo or rustc.

## Build from source

Install Rust with [rustup](https://rustup.rs/), then use the toolchain pinned
by the repository:

```sh
git clone --recurse-submodules https://github.com/liy77/mikasa.git
cd mikasa

# If you cloned earlier without --recurse-submodules:
git submodule update --init --recursive

cargo build --locked --release -p mikasa -p astra-vm -p mikasa-lsp
```

The binaries are in `target/release/` (with `.exe` on Windows). Run them there
or install them to Cargo's bin directory:

```sh
cargo install --locked --path . --bin mikasa
cargo install --locked --path crates/astra-vm --bin astra
cargo install --locked --path crates/mikasa-lsp --bin mikasa-lsp
```

## Verify and run

```sh
mikasa --version
mikasa --help
astra --help
mikasa run --backend rust examples/mikasa/loops.mika
astra run examples/mikasa/loops.mika
```

The Rust backend and native backend accept different subsets. See
[Astra's developer tools](astra-dev-tools.md) for `watch`, `test`, and
`comptime`, and [the MUI guide](mui.md) for MocidaUI dependencies.

## Troubleshooting

- **Command not found:** put the binary directory on `PATH`, open a new
  terminal, and try again. PowerShell users can check with
  `Get-Command mikasa -All`.
- **Missing `lson-src/Cargo.toml`:** run
  `git submodule update --init --recursive` inside the checkout.
- **Missing Rust tools:** verify `rustc --version` and `cargo --version`.
- **Uninstall:** remove any manually copied binaries, or run
  `cargo uninstall mikasa astra-vm mikasa-lsp` for the packages you
  installed with Cargo.
