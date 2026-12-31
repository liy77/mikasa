# Mikasa Installer — native AOT + MocidaUI

The installer's interface, input decisions, verification, SDK copying and
uninstall decisions are written in ordinary **Mikasa** (`.mika`). It uses
`@uikit` to build real native MocidaUI controls and `@fs`, `@io`, `@data`,
`@process` and `@system` for checked host operations. There is no custom Rust
installer host, embedded foreign source import or Cargo/Rust compilation
during installation. There is no automatic VM/Rust fallback.

This is the **hosted native AOT** profile: the bundled Astra SDK executable
compiles the source into actual x86-64 PE (Windows) or ELF (Linux) machine
code, and brokers its OS services. The GUI uses the separate native Mocida
`mui-dev` renderer. It is not a single freestanding executable, nor a
claim that the compiler or graphics toolkit itself is written in Mikasa.
macOS/ARM do not currently support this AOT route.

## Run the packaged installer (Windows x64 / Linux x64)

Extract the official package to an ordinary local directory. The platform
package contains the five built SDK binaries, `std/`, metadata, the installer
source, an exact generated SHA-256 payload manifest, and a small launcher.
Keep the package intact and trust its source (e.g. the matching official
GitHub Release/Actions artifact); the manifest detects corruption but is
not a replacement for an authentic release or signature. A modified
installer source/manifest or untrusted renderer is executable code.

- Windows: open `install.cmd` (or run it from PowerShell).
- Linux: run `./install.sh` from a terminal.
- A package staged with `--renderer-dir` includes an explicitly provided
  compatible Mocida renderer distribution. Other packages require you to
  have the compatible native `mui-dev` and its native dependencies installed:
  set `MUI_DEV_BIN` to its absolute path. The renderer must implement the
  `@uikit` native window/event protocol (see
  [MocidaUI](https://liy77.github.io/mikasa/docs/native-uikit/)). Missing renderer is an error, never a
  silent headless install or VM fallback.

The GUI shows the SDK version, the included tools with their sizes, the
source and the destination. Nothing is written before the real **Install**
button's event. Cancel, closing the window, or renderer failure before
installation leave the destination untouched.

- If the destination already exists, it is marked as unavailable and a free
  sibling such as `.mikasa-0.26.12` is selected. Without
  `MIKASA_INSTALL_DIR`, a per-user install also offers
  `%LOCALAPPDATA%\Programs\Mikasa` or `$HOME/mikasa-sdk`.
- Verification and copying run in the same window, with a progress bar and
  the current file. Closing the window during this step does not stop the
  installation. A renderer without hot reload gets a separate window per
  screen and an indeterminate progress bar.
- The last screen opens the installed folder and copies the commands that
  set up a terminal session. On failure it shows the error and lets you
  choose another destination. The terminal also reports every error.
- The interface follows the system language (English or Brazilian
  Portuguese). `MIKASA_INSTALL_LANG=en` or `pt` overrides it, and the button
  in the sidebar switches it.

The default is a per-user SDK at `%USERPROFILE%/.mikasa` (Windows) or
`$HOME/.mikasa` (Linux). The target directory must not exist; its parent
must already exist. Explicitly choose a different absolute directory or
a system-wide default before launching:

```powershell
$env:MIKASA_INSTALL_DIR = 'D:\SDKs\Mikasa'
.\install.cmd
# Or, from an elevated terminal, set MIKASA_INSTALL_SCOPE=global and leave
# MIKASA_INSTALL_DIR unset for the Program Files/Mikasa default.
```

```sh
MIKASA_INSTALL_DIR="$HOME/mikasa-sdk" ./install.sh
# MIKASA_INSTALL_SCOPE=global selects /usr/local/lib/mikasa; requires rights.
```

Unlike the legacy source-build installer, this package never overwrites
an existing SDK. A copy failure can leave the new directory partially
populated; inspect that exact directory and retry to a new destination.
Use the existing documented SDK updater for in-place updates of an installed
SDK, not this fresh-install operation.

### PATH registration

The new GUI installer does **not** modify the registry, global PATH or shell
startup files. Do not use `setx PATH`: it can truncate or expand entries.
On Windows, open the Environment Variables dialog, add `MIKASA_PATH` pointing
to the installed root, and append `%MIKASA_PATH%\bin` to the appropriate
User or System Path without replacing its existing entries. Start a new
terminal. On Linux, add these exports to the profile you actually use:

```sh
export MIKASA_PATH="$HOME/.mikasa"
export PATH="$MIKASA_PATH/bin:$PATH"
```

Adjust the directory if you selected a different root. Running the installed
`bin/mikasa` or `bin/astra` by its full path also works.

### Explicit headless operations and uninstall

Set these variables only for an intentional command in a terminal. The
headless path uses the same AOT installation code, not a separate script.

```powershell
$env:MIKASA_INSTALL_MODE = 'verify'
.\install.cmd
$env:MIKASA_INSTALL_MODE = 'install'
$env:MIKASA_INSTALL_DIR = 'D:\SDKs\Mikasa'
.\install.cmd
$env:MIKASA_INSTALL_MODE = 'uninstall'
.\install.cmd
Remove-Item Env:MIKASA_INSTALL_MODE
```

```sh
MIKASA_INSTALL_MODE=verify ./install.sh
MIKASA_INSTALL_MODE=install MIKASA_INSTALL_DIR="$HOME/mikasa-sdk" ./install.sh
MIKASA_INSTALL_MODE=uninstall MIKASA_INSTALL_DIR="$HOME/mikasa-sdk" ./install.sh
```

Keep the original package if you want its native uninstall operation.
It requires an explicit destination, the matching install receipt, every
manifest file unchanged, and exactly the expected directory entries.
It refuses unexpected or changed files and redirected directories, never
recursively deletes, and cannot uninstall its unpacked source payload.
If you have updated your SDK or edited its files, this version-specific
uninstaller will intentionally refuse; review the installed files manually.
If you registered PATH yourself, remove only the entry/variable you added.
The small launcher and the separate Astra process are retained in the
original package so Windows does not have to delete a running executable.

## Build / reproduce (developer or CI only)

From the Mikasa repository root, with submodules and SDK toolchain installed:

```sh
cargo build --locked --release -p mikasa --bin mikasa -p astra-vm --bin astra \
  -p mikasa-lsp --bin mikasa-lsp -p mui-lsp --bin mui-lsp -p lson --bin lson
python3 installer-gui/stage.py --target linux-x86_64 --bin-dir target/release \
  --out installer-gui/dist
python3 installer-gui/smoke.py installer-gui/dist
```

On Windows use `--target windows-x86_64` with the corresponding release
directory and `python`. To create a package with a verified compatible
renderer distribution, also provide `--renderer-dir /absolute/path/to/dist`.
That distribution must contain `mui-dev` (or `mui-dev.exe` and `mocida.dll`)
and the libraries required by that renderer. No machine-specific paths
are encoded into the application. The staging script refuses an existing
output directory or architecture mismatch. The smoke test builds/runs
actual hosted AOT, installs only into a disposable directory and checks
byte integrity, collision protection, explicit uninstall, rejection of
mutated/extra files, symlink refusal on Linux and no-install on renderer
failure. A Linux fake-renderer fixture tests only event protocol, not real UI.

The runtime uses normal host filesystem permissions. The directory/type
checks and exclusive creates protect against ordinary mistakes and static
redirections, not an adversarial process swapping filesystem entries
concurrently. Do not install from or into a directory concurrently modified
by an untrusted process. Package staging should only use a trusted source
checkout and verified build artifacts. Large-file SHA-256 uses the OS's
`certutil.exe` (Windows) or `/usr/bin/sha256sum` (Linux), and Linux SDK
executables receive their mode with the explicit OS `chmod` utility; none
of those calls uses a shell or interpolates commands.

The interface itself lives in `installer_ui.mika`. On Windows it reads the
display language with `reg.exe`, opens the folder with `explorer.exe` and
copies text through a fixed PowerShell command that receives the text in an
environment variable. On Linux it uses `/usr/bin/xdg-open` and
`/usr/bin/wl-copy` or `/usr/bin/xclip` when they exist.
