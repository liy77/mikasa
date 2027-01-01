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

Experimental. · Experimental.

| System · Sistema | State · Estado |
| --- | --- |
| Windows x86-64 | Supported · Suportado |
| Linux x86-64 | Supported · Suportado |
| macOS arm64 | Supported · Suportado |
| macOS x86-64 | Supported · Suportado |

The [LLVM AOT workflow](.github/workflows/llvm-aot.yml) builds and runs the examples on these four systems. · O workflow compila e roda os exemplos nos quatro sistemas.

Windows:

- LLVM 18 or newer with `clang` and `lld-link`, found at
  `C:\Program Files\LLVM\bin\clang.exe`, on `PATH`, or named by `MIKASA_CLANG`
- MSVC C++ Build Tools and the Windows SDK, for the system libraries

Linux (tested on Ubuntu with clang 21):

- `clang` on `PATH` or named by `MIKASA_CLANG`
- GCC's linker and the C development files (`build-essential`)

macOS:

- `clang` from the Xcode command line tools, or named by `MIKASA_CLANG`

Programs that import Rust also need `cargo`, and `MIKASA_TRUST_RUST=1` after
you review that code. · Programas que importam Rust também precisam de `cargo`
e de `MIKASA_TRUST_RUST=1` depois da revisão.

The runtime static library (`mikasa_managed.lib` on Windows,
`libmikasa_managed.a` elsewhere), built once from the same sources as
`mikasa-managed`:

```sh
cargo rustc --profile compact-sdk-cgu1 -p mikasa-managed --lib \
  --no-default-features --features services --crate-type staticlib
```

## Running built programs / Rodar os programas gerados

- Native AOT and managed AOT executables need no Rust, Cargo or LLVM.
- The VM and the optional JIT need the `astra` executable.
