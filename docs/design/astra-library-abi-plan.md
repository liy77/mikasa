# Astra native library compatibility plan

Status: proposed architecture, not a released API. For current support,
see the matrix and tests for each operation. Acceptance by `mikasa run` or
`astra run` does not establish that the same call works in `astra native`
or `astra jit`.

## Backend behavior at the time of this proposal

- **Direct AOT** emits x64 instructions and writes PE32+ or ELF64. PE imports
  only selected `KERNEL32` operations; ELF is static PIE and has no dynamic
  loader. No Rust compiler, linker, or VM is available to load program
  libraries later.
- **JIT** compiles checked IR to Wasm in memory and uses Cranelift to generate
  machine code. The host exposes explicit calls for output, literal strings,
  and vector storage. It does not run the ordinary interpreter or expose
  unrestricted FFI.
- The IR does not yet describe JSON documents, strings created by the program,
  `Vec<Vec<String>>`, or opaque provider keys. A checked `Result` uses a
  discriminant and a scalar `int` or `bool` payload. Renaming a backend does not
  resolve differences in representation.

A pure Mikasa function that only uses accepted types can run across backends
without new host features. Counting Unicode scalars or CSV rows is **not**
the same as materializing a string, a typed JSON document, or every cell in
a table.

## Implementation order

1. **Effect-free data.** Start with shared, checked IR for owned UTF-8 strings,
   text vectors and rows, and results with non-scalar payloads. Distinguish
   missing JSON values, null, and type errors. Test invalid Unicode, CSV with
   quotation marks or line breaks, limits, and consistent results across
   backends. Do not replace a complex value with formatted text or an
   untyped integer.
2. **Explicitly admitted host operations.** The JIT can expose fixed calls
   through `Linker`; this does not automatically add them to AOT. The proposal
   uses fixed function IDs and types in IR, not program-generated names or
   pointers. Host resources live in a typed arena valid for one execution.
   Validate input sizes and types, bound operations, and dispose of the
   arena even on traps, fuel exhaustion, or errors.
3. **Explicit opt-in AOT with a provider.** Keep freestanding AOT unchanged.
   Libraries needing host code outside the current runtime should use a
   separate link path with an approved, versioned runtime for each target.
   Astra still generates machine code for the program and links only the
   library runtime. Do not choose a DLL from a project or environment path,
   download a dependency named by a program, or fall back to a VM. The initial
   version should not admit arbitrary native implementations of the interface.
4. **Effects and providers.** Bounded files preserve path, read, and write
   rules; filesystem access is not a sandbox. HTTP requires a host grant and
   the same origin, size, deadline, cancellation, and count limits, without
   redirects or fallback to the ungranted HTTP API. JIT fuel does not bound
   the time spent waiting for a host call. ML-KEM uses only the existing
   provider, with opaque private keys and secrets, cleanup on disposal, and
   errors that do not disclose secret material. No cryptographic arithmetic
   implementation is required.

The host-backed path changes the trust model; it does not sandbox arbitrary
PE or ELF binaries. AOT and JIT must reject unadmitted modules before running
or emitting a file, including when a local function name matches a reserved
import.

## What counts as a supported matrix entry

Exercise the complete contract through the relevant CLI: valid and invalid
input, execution results (not just successful builds), explicit failures
without fallback, and no dependencies or side effects outside the grant
where applicable. Run the PE or ELF on the declared target and the JIT with
the feature enabled. A test counts for two platforms only if it ran on both.
