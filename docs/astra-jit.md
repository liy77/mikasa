# JIT in Mikasa and Astra VM

[Portuguese edition](pt-br/astra-jit.md)

Mikasa uses Native by default. Both commands below use the same JIT and libraries.

```sh
mikasa jit main.mika
astra jit main.mika
```

The JIT explicitly runs a checked subset of Mikasa. The JIT generates WebAssembly from source; Wasmtime/Cranelift compiles that module to machine code in-process. It does not invoke rustc, Cargo, or a linker, or silently fall back to the VM. It is separate from both astra run and the executable produced by mikasa build. JIT and AOT share function resolution, scalar types, and contract, effect, and borrow checks. A typed JIT intermediate representation also resolves variables, calls, and control flow before emitting Wasm; validation does not require generating ELF or PE. JIT compilation uses the OS and CPU architecture of the running process with `backend = "native"`. It requires a native Cranelift backend. On macOS it can run checked code without a standalone Mach-O emitter. The standalone AOT targets remain x86-64 Linux and Windows. Wasmtime enforces its stack limit rather than AOT physical slots. It does not run .ast artifacts, Cargo libraries, or third-party Wasm modules. Text output is the host import; guests have no WASI, filesystem, or network access. AOT-only byte-stream primitives are rejected.

<a id="instalar-e-usar"></a>

## Install and run

JIT support is optional. From the repository root, install Astra with JIT:

```sh
cargo install --locked --path crates/astra-vm --bin astra --features jit
astra jit main.mika
```

With main.mika in the project, just run astra jit. To repeat the program using the prepared instance:

```sh
astra jit main.mika --repeat 8 --timings
```

mikasa jit accepts the same code and options. Enable it in the mikasa binary with `cargo install --locked --path . --bin mikasa --features jit`.

Each call reruns the program with freshly initialized function locals. Preparation happens once per command and is not cached on disk. --fuel limits guest instructions per call, not wall time. Normal output goes to stdout; --timings reports preparation and execution on stderr.

<a id="desempenho"></a>

## Performance

On Linux x86-64, compare preparation with repeated execution:

```sh
cargo build --locked --release -p astra-vm --bin astra --features jit
taskset -c 2 bash scripts/bench_astra_jit.sh target/release/astra
```

Replace 2 with a CPU allowed in your environment. The script measures the same verified 12-million-iteration recurrence three ways: JIT preparation, time spent in JIT calls, and total time observed outside the process. The AOT executable is built before timing and starts a process per repetition. The JIT prepares one module and repeats calls in-process. This compares these usage patterns, not a universal JIT advantage. See the [Astra, Rust, and C comparison](astra-rust-c-benchmark.md).

<a id="medição-local"></a>

### Local measurement

Linux x86-64, AMD EPYC 9V74, release Astra, Wasmtime 51.0.1, logical CPU 8. Every call returned 1766709249 on both backends. Medians of 11 samples after two warm-ups:

| Calls | JIT preparation | JIT calls (sum) | Total JIT | Total AOT |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 1.84 ms | 66.03 ms | 71.17 ms | 50.07 ms |
| 8 | 1.80 ms | 523.85 ms | 528.06 ms | 375.36 ms |

The JIT reused compilation across eight calls. On this workload the prebuilt AOT executable had lower total time in both configurations. AOT time excludes compilation; JIT fuel metering remained enabled.
