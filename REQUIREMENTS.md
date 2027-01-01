# Requirements / Requisitos

What each part of Mikasa needs. · O que cada parte do Mikasa exige.

## Build the toolchain / Compilar o toolchain

- Rust stable (pinned by `rust-toolchain.toml`, with `rustfmt` and `clippy`)
- Git, including the `lson-src` submodule (`git submodule update --init`)
- A C toolchain and CMake
  - Windows: MSVC C++ Build Tools and the Windows SDK
  - Linux / macOS: `cc` (GCC or Clang) and `make`
- Node.js 20+ only for the site and the agent-skill tests

## Managed AOT through LLVM (`build-llvm`)

Experimental. Windows x86-64 only. · Experimental, somente Windows x86-64.

- LLVM 18 or newer with `clang` and `lld-link`, found at
  `C:\Program Files\LLVM\bin\clang.exe`, on `PATH`, or named by `MIKASA_CLANG`
- MSVC C++ Build Tools and the Windows SDK, for the system libraries
- The runtime static library (`mikasa_managed.lib`), built once:

```sh
cargo rustc --profile compact-sdk-cgu1 -p mikasa-managed --lib \
  --no-default-features --features services --crate-type staticlib
```

## Running built programs / Rodar os programas gerados

- Native AOT and managed AOT executables need no Rust, Cargo or LLVM.
- The VM and the optional JIT need the `astra` executable.
