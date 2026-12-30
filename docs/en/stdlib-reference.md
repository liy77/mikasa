# Standard library function reference

Choose the module first, then check its backend. Each signature links to its declaration; Rust bridge signatures are labeled Rust and are not Mikasa syntax.

Reserved Mikasa library imports use `@`: `@std`, `@quic`, `@mqtt`, `@tcp`, `@udp`, `@io`, `@http`, `@buffer`, `@data`, `@system`, `@tls`, `@net` and the other named modules (for example `@time`, `@sync`, `@atomic`). Spellings without `@`, such as `from fs` or `from mika`, are compile errors; `@http_legacy` and `@net_legacy` select the old `http` and `net` APIs. `@std` is the Mikasa library (`mika`/`cstd`), not Rust `std`. `dbg` and derives are language features and need no import; file modules still use explicit paths.

## Import and run

```mika
import { portable_scalar_count } from @portable_data

func main() {
    match portable_scalar_count("café") {
        Ok(count) => { println(count) },
        Err(code) => { println(code) },
    }
}
```

The example counts four Unicode scalars, not five UTF-8 bytes. Named imports such as portable_data differ from a quoted relative file import. Source declarations below retain their original spelling, including legacy return syntax.

## Pick the execution route

Rust transpilation can link host crates. The ordinary Astra VM can dispatch host functions; checked VM artifacts have narrower rules. Direct AOT emits a target program; a hosted AOT profile is not freestanding. Optional JIT compiles a checked subset. A declaration, parse success or artifact emission is not proof that a call runs on every route.

- [Shared native services: TCP/UDP, MQTT, QUIC, TLS, HTTP, I/O, binary data and system](native-services.md)

- [Data and hosted profile compatibility matrix](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)
- [Checked VM guarantees](https://github.com/liy77/mikasa/blob/main/docs/en/checked-programs.md)
- [Optional JIT and limits](https://github.com/liy77/mikasa/blob/main/docs/en/astra-jit.md)
- [HTTP with explicit grants](https://github.com/liy77/mikasa/blob/main/docs/en/astra-guarded-http.md)
- [Bounded file access and errors](https://github.com/liy77/mikasa/blob/main/docs/en/portable-files.md)

## Module index

- [dbg](#dbg)
- [atomic](#atomic)
- [sync](#sync)
- [cmp](#cmp)
- [num](#num)
- [asm](#asm)
- [bits](#bits)
- [collections](#collections)
- [generic_collections](#generic_collections)
- [iter](#iter)
- [convert](#convert)
- [slice](#slice)
- [mem](#mem)
- [alloc](#alloc)
- [ptr](#ptr)
- [ascii](#ascii)
- [char](#char)
- [str](#str)
- [hash](#hash)
- [array](#array)
- [vec](#vec)
- [option](#option)
- [result](#result)
- [default](#default)
- [ops](#ops)
- [fmt](#fmt)
- [primitive](#primitive)
- [error](#error)
- [panic](#panic)
- [derives](#derives)
- [mika](#mika)
- [fs](#fs)
- [time](#time)
- [net](#net)
- [http](#http)
- [url](#url)
- [ws](#ws)
- [json](#json)
- [csv_text](#csv_text)
- [kv](#kv)
- [text_data](#text_data)
- [crypto](#crypto)
- [pqc](#pqc)
- [reflect](#reflect)
- [zlib_bytes](#zlib_bytes)
- [portable_data](#portable_data)
- [grep](#grep)
- [awk](#awk)
- [fd](#fd)
- [du](#du)
- [jq](#jq)
- [csv](#csv)
- [native_base64](#native_base64)
- [zlib](#zlib)
- [std/utf8.mika](#stdutf8mika)
- [std/bounded_map.mika](#stdbounded_mapmika)
- [std/portable_csv_table.mika](#stdportable_csv_tablemika)
- [std/portable_json.mika](#stdportable_jsonmika)
- [std/portable_json_document.mika](#stdportable_json_documentmika)

## dbg

Value-preserving stderr diagnostic: dbg(value) or dbg!(value). Rust and ordinary Astra VM support ordered multiple operands; native AOT supports zero or one scalar (including f32/f64) or compatible record deriving Debug. The checked JIT retains its existing scalar model. Compiled paths reject unsupported handles/tuples. Requires io for checked capabilities.

[Debug diagnostics guide](https://github.com/liy77/mikasa/blob/main/docs/debugging-library.md)

## atomic

Real Rust-backed atomic types: `AtomicInt`, `AtomicUInt`, `AtomicBool`, `AtomicPtr<T>`, integer width variants, `Ordering`, `fence`, and `compiler_fence`. Use the Rust memory-ordering contract. Direct x86-64 AOT supports a separate checked 64-cell SeqCst bank: atomic_load/store/swap/fetch_add/fetch_sub/compare_exchange/fence. Native OS threads can share the AOT bank; generic Rust atomic types and JIT/VM bank imports are still rejected.

[Atomic declarations (Rust)](https://github.com/liy77/mikasa/blob/main/std/atomic.rs)

## sync

Direct x86-64 AOT supports real OS threads, up to 64 live workers with on-demand stacks, scalar sync primitives and noncopyable scoped Mutex/RwLock guards. Typed immutable Arc supports int, bool, string, Vec<int> and Vec<bool>, with checked move, clone/drop, and named worker transfer. Arbitrary generic Rust Send/Sync, guard transfer and unwind semantics are not implied. VM/JIT/checked ownership do not accept these native concurrency imports.

[Concurrency guide](https://github.com/liy77/mikasa/blob/main/docs/concurrency.md) · [Declarations (Rust)](https://github.com/liy77/mikasa/blob/main/std/sync.rs)

## cmp

Portable comparison of signed 64-bit integers.

- [`func int min(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L3)
- [`func int max(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L8)
- [`func int compare(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L14)
- [`func Result<int,int> clamp(value: int, lower: int, upper: int)`](https://github.com/liy77/mikasa/blob/main/std/cmp.mika#L21)


## num

Portable checked and saturating integer arithmetic. Err(1) is signed overflow, Err(2) zero divisor, Err(3) invalid exponent.

- [`func Result<int,int> checked_add(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L4)
- [`func Result<int,int> checked_sub(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L10)
- [`func Result<int,int> checked_mul(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L29)
- [`func Result<int,int> checked_div(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L34)
- [`func Result<int,int> checked_rem(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L40)
- [`func Result<int,int> checked_neg(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L46)
- [`func Result<int,int> checked_abs(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L51)
- [`func Result<int,int> checked_pow(base: int, exponent: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L56)
- [`func int saturating_add(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L75)
- [`func int saturating_sub(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L81)
- [`func int saturating_mul(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L87)
- [`func int saturating_neg(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L95)
- [`func int saturating_abs(value: int)`](https://github.com/liy77/mikasa/blob/main/std/num.mika#L100)

[Numeric library guide](https://github.com/liy77/mikasa/blob/main/docs/stdlib-numeric.md)

## asm

Use `assemble_target` for machine code and `assemble_wat` for WebAssembly. Both return bytes in emission order. Native, VM, JIT and generated Rust share the same assembler without @js. Assembly never executes the output.

- [`func Result<Vec<int>,int> assemble_target(target: &str, source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_wat.mika#L35)
- [`func Result<Vec<int>,int> assemble_wat(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_wat.mika#L27)
- [`func Result<Vec<int>,int> assemble_component(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_wat.mika#L31)

### Architectures

`assemble_target("arm64", "mov x0, #3; again: sub x0, x0, #1; cbnz x0, again; ret")` resolves a local label and emits 16 bytes. Separate instructions with newlines or semicolons. Snippets can omit a final return.

| Target | Selected features |
| --- | --- |
| x86, x64 | Stack, indexed memory and branches. SSE, AVX and AVX-512 on x64 |
| arm32, thumb | A32 and Thumb registers, stack and branches |
| arm64 | AArch64, floating point, NEON and SVE |
| rv32, rv64 | RISC-V integer, floating-point and vector instructions |

Instruction coverage follows [asm-kit 0.3](https://docs.rs/asm-kit/0.3.0/asm_kit/). The output is raw binary without linking. The target selects the byte encoding. To compile the Mikasa program itself, use `mikasa build`.

### Compact encoders

These functions remain available for standalone AOT. The 65,536-byte input limit and the operand and return rules below apply to these encoders.

- [`func Result<Vec<int>,int> assemble_x64(src: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm.mika#L287)
- [`func Result<Vec<int>,int> assemble_wasm_fn(src: &str, params: int, locals: int, bits: int)`](https://github.com/liy77/mikasa/blob/main/std/asm.mika#L641)
- [`func Result<Vec<int>,int> assemble_wasm(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm.mika#L821)
- [`func Result<Vec<int>,int> assemble_arm64(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_targets.mika#L219)
- [`func Result<Vec<int>,int> assemble_arm32(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_targets.mika#L222)
- [`func Result<Vec<int>,int> assemble_riscv64(source: &str)`](https://github.com/liy77/mikasa/blob/main/std/asm_targets.mika#L225)

### x86-64 · Intel

Use destination first. Try `mov r8, 7; mov rax, 6; imul rax, r8; ret`. All 16 general-purpose registers have 32-bit and 64-bit names. Match register sizes. Register-immediate instructions take signed i32, except `mov r64, imm64` (signed i64) and shift counts (0–255). Use a 64-bit base with optional signed disp32, as in `mov eax, [r12 + 8]` or `mov [rsp], rax`.

Supported mnemonics · `mov`, `add`, `or`, `adc`, `sbb`, `and`, `sub`, `xor`, `cmp`, `test`, `imul`, `lea`, `inc`, `dec`, `neg`, `not`, `push`, `pop`, `shl`, `shr`, `sar`, `rol`, `ror`, `ret`, `nop`, `cqo`, `cdq`, `idiv`, `div`, `mul`, `jmp`, `call`, `jo`, `jno`, `jb`, `jae`, `je`, `jne`, `jbe`, `ja`, `js`, `jns`, `jp`, `jnp`, `jl`, `jge`, `jle`, `jg`, `jz`, `jnz`, `sal`, `jc`, `jnc`.

Terminate with `ret`. Label names are case sensitive and end with a colon. Branches use rel32 with up to 256 labels, 64 bytes per name and 1,024 references. Output is raw machine code. Calling conventions, valid addresses, balanced pushes, and control flow are the caller’s responsibility. No object files, linking or automatic execution.

### SIMD · x86-64

Use two XMM registers (0–15) for SSE. The suffixes ps, pd, ss and sd select packed f32, packed f64, scalar f32 and scalar f64. Try `addps xmm0, xmm1` or `sqrtsd xmm0, xmm1`. AVX uses three registers of the same width, for example `vaddps ymm0, ymm1, ymm2`. No vector memory operands or AVX-512.

SSE · `add sub mul div min max sqrt` × `ps pd ss sd`, `and andn or xor` × `ps pd`, `movaps movups movapd movupd movss movsd movdqa movdqu paddb paddw paddd paddq psubb psubw psubd psubq pmullw pand por pxor pcmpeqd pcmpgtd`.

AVX · `vadd vsub vmul vdiv vmin vmax vand vandn vor vxor` × `ps pd`.

### ARM · RISC-V

The fixed-width encoders return little-endian instruction words. Use lowercase register names. Each supports nop and a final ret. They do not resolve symbols or link object files.

**ARM64 (AArch64)** uses x0–x30 or w0–w30. Use mov (register or unsigned 16-bit immediate), add/sub (register or unsigned 12-bit immediate), mul, and, orr and eor. Use fadd, fsub, fmul and fdiv on s0–s31, d0–d31 or NEON v0.4s–v31.4s. NEON also supports integer add and sub.

**ARM32 (A32)** uses r0–r14. Use mov, add, sub, and, orr or eor with a register or an unsigned 8-bit immediate, mul with registers, and bx lr or ret to finish.

**RISC-V (RV64IM subset)** uses x0–x31, zero, ra and a0–a7. Supports add, sub, mul, and, or, xor, sll, srl, sra, slt, sltu, and signed 12-bit immediates for addi, andi, ori, xori.

### WebAssembly Text and Component Model

`assemble_wat` accepts both `(module …)` and `(component …)`. Use `assemble_component` to require a component. Passing a core module to it returns Err(2). The wat parser and wasmparser validator check types, imports, exports, instances, nested modules and the canonical ABI. Validation errors return Err(4).

The `assembly_component.mika` example uses `canon lift` to expose an i32 result as s32. Edit the interface in the playground to see public counts. Download the validated component for use with a compatible runtime. The playground runs only eligible core modules.

Both WAT input and binary output can exceed 64 KiB. Available memory determines the size. Native, VM and JIT share up to 31 MiB of transfer storage with other buffers. The hex preview shows the first 4 KiB and downloads retain the entire binary.

```sh
mikasa run examples/native/assembly_component.mika
astra run examples/native/assembly_component.mika
mikasa jit examples/native/assembly_component.mika
astra jit examples/native/assembly_component.mika
```

[assembly_component.mika](https://github.com/liy77/mikasa/blob/main/examples/native/assembly_component.mika) · [assembly_wat.mika](https://github.com/liy77/mikasa/blob/main/examples/native/assembly_wat.mika) · [assembly_targets.mika](https://github.com/liy77/mikasa/blob/main/examples/native/assembly_targets.mika)

### WebAssembly · integer shorthand

`assemble_wasm` emits a module exporting `run() -> i32`. Use `assemble_wasm_fn` for 0–16 parameters and 0–64 extra zero-initialized locals. Parameters occupy the first local indices. All share the return width (32 or 64). For example, `assemble_wasm_fn("local.get 0 local.get 1 i64.add", 2, 0, 64)` exports a sum of two i64 values. Return exactly one value of the declared type.

Prefix the following operations with `i32.` or `i64.` · `const eqz eq ne lt_s lt_u gt_s gt_u le_s le_u ge_s ge_u clz ctz popcnt add sub mul div_s div_u rem_s rem_u and or xor shl shr_s shr_u rotl rotr load store`.

`local.get local.set local.tee select drop nop block loop if else end br br_if return i32.load8_u i32.store8 i32.wrap_i64 i64.extend_i32_s i64.extend_i32_u`

Blocks are void and require an empty stack at each boundary after consuming any i32 condition. Branch depth starts at 0. Use return only at the end of the function. Memory instructions create one private 64 KiB page, addressed by i32. Invalid addresses and division by zero trap at runtime. This is flat instruction syntax for a single function, without full WAT, floating point or imports.

### Errors

`Err(1)` empty or oversized input, `Err(2)` syntax or operand, `Err(3)` number, index or signature, `Err(4)` stack, control flow or return, `Err(5)` missing, duplicate or invalid label.

## bits

Read an unsigned 32-bit word at a byte offset. Err(1) indicates an invalid four-byte range, Err(2) a non-byte value inside that range.

- [`func Result<int,int> read_u32_le(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L148)
- [`func Result<int,int> read_u32_be(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L151)

- [`func int reverse_bits(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L117)

64-bit two's-complement bit operations with checked indices.

- [`func int count_ones(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L4)
- [`func int count_zeros(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L18)
- [`func bool is_power_of_two(value: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L22)
- [`func Result<bool,int> test_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L47)
- [`func Result<int,int> set_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L52)
- [`func Result<int,int> clear_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L59)
- [`func Result<int,int> toggle_bit(value: int, index: int)`](https://github.com/liy77/mikasa/blob/main/std/bits.mika#L66)

## collections

Owned integer vector algorithms, including in-place heapsort, lower bound, reverse and deduplication.

- [`func Vec<int> reverse_ints(values: Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L3)
- [`func Vec<int> sort_unstable_ints(values: Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L20)
- [`func usize lower_bound_ints(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L53)
- [`func bool contains_sorted_ints(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L64)
- [`func Vec<int> dedup_ints(values: Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/collections.mika#L71)

## generic_collections

Generic HashMap, HashSet, VecDeque and ScalarIterator for checked int/bool lanes. Open addressing, tombstones and resize are real source-backed algorithms; the queue is a circular buffer. Native PE/ELF, source VM, bytecode and checked-owned fixtures execute the same example. Generic Rust trait objects, arbitrary reference types and closure adapters are not implied. See [native collections](native-collections.md).

## iter

Read-only integer vector queries with explicit empty and not-found results.

- [`func int count(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L2)
- [`func Result<int,int> position(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L12)
- [`func bool any_equal(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L23)
- [`func bool all_equal(values: &Vec<int>, needle: int)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L32)
- [`func Result<int,int> min_value(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L41)
- [`func Result<int,int> max_value(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/iter.mika#L52)

## convert

Signed and unsigned range checks; conversion to and from bool.

- [`func Result<int,int> try_i8(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L4)
- [`func Result<int,int> try_i16(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L8)
- [`func Result<int,int> try_i32(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L12)
- [`func Result<int,int> try_u8(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L16)
- [`func Result<int,int> try_u16(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L20)
- [`func Result<int,int> try_u32(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L24)
- [`func int bool_to_int(value: bool)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L28)
- [`func Result<bool,int> try_bool(value: int)`](https://github.com/liy77/mikasa/blob/main/std/convert.mika#L32)

## slice

Borrowed vector comparisons and checked, owned range copies.

- [`func bool equal_ints(a: &Vec<int>, b: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L4)
- [`func bool starts_with_ints(values: &Vec<int>, prefix: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L8)
- [`func bool ends_with_ints(values: &Vec<int>, suffix: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L17)
- [`func Result<Vec<int>,int> copy_range_ints(values: &Vec<int>, start: usize, end: usize)`](https://github.com/liy77/mikasa/blob/main/std/slice.mika#L29)

[Native library guide](https://github.com/liy77/mikasa/blob/main/docs/en/native-library-expansion.md)

## derives

Explicit `#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]` on supported declarations. Rust checks the real trait bounds. Mikasa Native implements all nine named derives on non-generic records of int/bool or same-file derived scalar records: defaults, value copy, fieldwise comparison, stable hash and structural debug output. Generic Rust trait interfaces remain separate; ordinary VM rejects explicit derives.

[Derives guide](https://github.com/liy77/mikasa/blob/main/docs/derives.md)

## mika

Console, environment, time, string conversions and processes. Import it from @std; the bare names mika and cstd are rejected. The ordinary VM mixes interpreted definitions with host operations.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-safety.md)

- [`func String input(prompt: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L9)
- [`func String readln()`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L17)
- [`func void exit(code: i32)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L23)
- [`func void die(msg: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L27)
- [`func void sleep_ms(ms: u64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L32)
- [`func String env(name: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L36)
- [`func bool exists(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L40)
- [`func bool is_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L44)
- [`func bool is_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L48)
- [`func String read_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L52)
- [`func void write_file(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L56)
- [`func String trim(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L60)
- [`func void panic_if(cond: bool, msg: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L64)
- [`func i64 read_int(prompt: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L72)
- [`func f64 read_float(prompt: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L85)
- [`func i64 now_ms()`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L98)
- [`func Vec<String> args()`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L102)
- [`func void append_file(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L106)
- [`func Vec<String> list_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L110)
- [`func String run(cmd: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L117)
- [`func i64 proc_spawn(program: &str, args: Vec<String>, cwd: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L137)
- [`func bool proc_write_line(handle: i64, line: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L148)
- [`func String proc_try_stdout(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L153)
- [`func String proc_try_stderr(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L158)
- [`func bool proc_alive(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L163)
- [`func i64 proc_kill(handle: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L168)
- [`func String which(name: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L175)
- [`func Vec<String> split(s: &str, sep: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L179)
- [`func String join(parts: Vec<String>, sep: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L184)
- [`func Option<(String, String)> split_once(s: &str, sep: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L190)
- [`func Vec<String> split_words(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L196)
- [`func Option<String> strip_prefix(s: &str, prefix: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L201)
- [`func Option<String> strip_suffix(s: &str, suffix: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L205)
- [`func Option<i64> to_int(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L209)
- [`func Option<f64> to_float(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L213)
- [`func i64 rand_int(min: i64, max: i64)`](https://github.com/liy77/mikasa/blob/main/std/cstd.mika#L217)

## fs

File and directory operations. The bounded functions report errors in Result; read does not distinguish failure from an empty file. Legacy general helpers use Rust or ordinary VM host paths. The four named bounded functions below (join_path, read_text_bounded, list_sorted, write_text_atomic) also support direct x86-64 AOT on Windows/Linux and feature-enabled JIT; other fs helpers are not implied. Native programs that spawn workers currently reject shared filesystem state.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/portable-files.md)

- [`func String read(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L20)
- [`func bool write(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L24)
- [`func bool append(path: &str, content: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L28)
- [`func bool exists(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L32)
- [`func bool is_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L36)
- [`func bool is_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L40)
- [`func bool mkdir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L44)
- [`func bool remove_file(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L48)
- [`func bool remove_dir(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L52)
- [`func bool copy(src: &str, dst: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L56)
- [`func bool rename(src: &str, dst: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L60)
- [`func i64 size(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L64)
- [`func String list(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L68)
- [`func String read_lines(path: &str)`](https://github.com/liy77/mikasa/blob/main/std/fs.mika#L75)
- Rust: [`pub fn join_path(base: &str, relative: &str, style: &str) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L15)
- Rust: [`pub fn read_text_bounded(path: &str, max_bytes: i64) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L139)
- Rust: [`pub fn list_sorted(path: &str, max_entries: i64) -> Result<Vec<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L165)
- Rust: [`pub fn write_text_atomic(path: &str, text: &str) -> Result<(), String>`](https://github.com/liy77/mikasa/blob/main/std/fs_portable.rs#L187)

## time

Direct AOT Windows x86-64 and Linux x86-64 now support real wall/monotonic clocks, checked sleep and concrete Duration, Instant and SystemTime records with named and associated methods. [Native time guide](native-time.md) lists 26 functions and limits. Ordinary VM may use a virtual clock; typed native helpers remain separate.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-safety.md)

- [`func i64 now_ms()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L15)
- [`func i64 now_secs()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L19)
- [`func i64 now_nanos()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L23)
- [`func void sleep_ms(ms: i64)`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L27)
- [`func void sleep_secs(s: i64)`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L33)
- [`func i64 mono_ms()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L39)
- [`func string iso8601(secs: i64)`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L47)
- [`func string now_iso()`](https://github.com/liy77/mikasa/blob/main/std/time.mika#L78)

## net

The legacy net module uses host networking; addr is host:port. Direct native x86-64 also has a separate bounded numeric IPv4 TCP/UDP client API in [native streams](astra-native-streams.md). It does not imply DNS, TLS or listeners.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-safety.md)

- [`func String resolve(host: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L20)
- [`func bool is_port_open(host: &str, port: u16)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L29)
- [`func String tcp_request(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L41)
- [`func bool tcp_send(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L62)
- [`func bool udp_send(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L72)
- [`func String udp_request(addr: &str, payload: &str)`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L80)
- [`func String local_ip()`](https://github.com/liy77/mikasa/blob/main/std/net.mika#L97)

## http

Blocking HTTP client in generated Rust. Inspect Response.status and Response.ok before consuming the body. An http import is not the restricted http_guarded API.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-guarded-http.md)

- `Response`: [`func bool is_ok(&self)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L44)
- `Response`: [`func String text(&self)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L49)
- `Response`: [`func serde_json::Value json(&self)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L57)
- [`func Response fetch(method: &str, url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L65)
- [`func Response get(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L107)
- [`func Response post(url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L112)
- [`func Response post_json(url: &str, json_body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L117)
- [`func Response put(url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L122)
- [`func Response delete(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L127)
- [`func Response request(method: &str, url: &str, content_type: &str, body: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L132)
- [`func i64 get_status(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L138)
- [`func bool ok(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L143)
- [`func String get_header(url: &str, name: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L148)
- [`func bool download(url: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/http.mika#L157)

## url

URL parsing and encoding helpers. Encoding a string does not send a request.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- [`func char hex_digit_char(n: u8)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L15)
- [`func Option<u8> hex_val(b: u8)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L23)
- [`func bool is_unreserved(b: u8)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L38)
- [`func String encode_with(s: &str, space_as_plus: bool)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L45)
- [`func String encode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L64)
- [`func String encode_component(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L71)
- [`func String decode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L78)
- [`func String query2(k1: &str, v1: &str, k2: &str, v2: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L115)
- [`func String join(base: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/url.mika#L128)


**Strict Native AOT percent codec** (named imports, existing legacy functions unchanged):
`url_percent_encode(text, form)`, `url_percent_decode(text, form)`,
`url_percent_encode_bytes(&bytes, form)`, `url_percent_decode_bytes(&bytes, form)`.
They return `Result<Vec<int>,int>`; use `form = true` only for form-style space/plus
conversion. Decode never replaces invalid UTF-8; it returns exact raw bytes, including
NUL and 255. Malformed escapes are errors, lowercase hex is accepted, encoding uses
uppercase. Status 1 means input/output bound (65,536 raw bytes, up to 196,608 encoded
bytes), 2 invalid raw byte, 3 malformed percent escape. Convert validated UTF-8 separately
using `utf8_from_bytes`. See [standalone native example](../../examples/native/url_checked.mika).

## ws

Plaintext ws:// client. request returns the first text reply; send sends one frame and closes. This module does not support wss://.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-safety.md)

- [`func (bool, String, String) parse_ws_url(url: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L18)
- [`func String b64(bytes: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L39)
- [`func Vec<u8> sha1(data: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L76)
- [`func String ws_guid()`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L157)
- [`func String accept_key(key: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L163)
- [`func Vec<u8> nonce16()`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L171)
- [`func Vec<u8> encode_text_frame(payload: &[u8], mask: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L194)
- [`func String parse_text_frame(buf: &[u8])`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L220)
- [`func String request(url: &str, message: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L277)
- [`func bool send(url: &str, message: &str)`](https://github.com/liy77/mikasa/blob/main/std/ws.mika#L376)

## json

Use decode + lookup for typed JSON Pointer access. Ok(None) is a missing path, not JSON null. Older string/dotted-path helpers have different error behavior. The checked and JIT subsets do not inherit all ordinary VM operations.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- [`func JsonValue parse(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L12)
- [`func String stringify(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L16)
- [`func String stringify_pretty(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L20)
- [`func JsonValue object()`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L24)
- [`func JsonValue array()`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L28)
- [`func JsonValue null()`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L32)
- [`func JsonValue from_int(n: int)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L36)
- [`func JsonValue from_float(n: f64)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L40)
- [`func JsonValue from_bool(b: bool)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L44)
- [`func JsonValue from_str(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L48)
- [`func JsonValue at(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L53)
- [`func String at_str(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L64)
- [`func i64 at_int(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L72)
- [`func f64 at_float(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L80)
- [`func bool at_bool(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L88)
- [`func bool has_path(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L97)
- [`func i64 len_at(v: &json, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L109)
- [`func Vec<String> keys_of(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L117)
- [`func bool is_object(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L124)
- [`func bool is_array(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L128)
- [`func bool is_null(v: &json)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L132)
- [`func Option<String> locate(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L138)
- [`func bool is_valid(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L148)
- [`func String get(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L152)
- [`func i64 get_int(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L156)
- [`func f64 get_float(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L160)
- [`func bool get_bool(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L164)
- [`func bool has(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L168)
- [`func i64 len(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L172)
- [`func String pretty(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L176)
- [`func String minify(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L183)
- [`func Vec<String> keys(s: &str, path: &str)`](https://github.com/liy77/mikasa/blob/main/std/json.mika#L190)
- Rust: [`pub fn decode(text: &str) -> Result<JsonDocument, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L19)
- Rust: [`pub fn lookup(doc: &JsonDocument, pointer: &str) -> Result<Option<JsonDocument>, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L31)
- Rust: [`pub fn kind(doc: &JsonDocument) -> String`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L72)
- Rust: [`pub fn as_int(doc: &JsonDocument) -> Result<i64, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L85)
- Rust: [`pub fn as_float(doc: &JsonDocument) -> Result<f64, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L94)
- Rust: [`pub fn as_bool(doc: &JsonDocument) -> Result<bool, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L103)
- Rust: [`pub fn as_string(doc: &JsonDocument) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L107)
- Rust: [`pub fn object_keys(doc: &JsonDocument) -> Result<Vec<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L114)
- Rust: [`pub fn array_len(doc: &JsonDocument) -> Result<i64, String>`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L121)
- Rust: [`pub fn encode(doc: &JsonDocument) -> String`](https://github.com/liy77/mikasa/blob/main/std/json_checked.rs#L126)

## csv_text

Parse CSV in memory into rows and fields, stringify a table or normalize text. Quoted fields are not a plain split on commas. Hosted and direct streaming interfaces have different contracts.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- Rust: [`pub fn parse(text: &str) -> Result<Vec<Vec<String>>, String>`](https://github.com/liy77/mikasa/blob/main/std/csv_text.rs#L41)
- Rust: [`pub fn stringify(records: &[Vec<String>]) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/csv_text.rs#L104)
- Rust: [`pub fn normalize(text: &str) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/csv_text.rs#L148)

## db

Hosted Native AOT connectors for SQLite and Postgres. Open a handle, bind JSON parameters, run one statement and read query rows as JSON. The editor highlights SQL inside strings.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/mikasa-db.md)

- Mikasa: [`Db::open_sqlite`, `Db::open_postgres`, `Db::exec`, `Db::query_into`](https://github.com/liy77/mikasa/blob/main/std/native_db.mika)

## kv

Persistent local UTF-8 key/value storage, not SQL. get returns None for a missing key. put_many batches changes to one snapshot. Legacy functions: generated Rust and ordinary VM. Hosted Native AOT: separately imported `KvStore` class.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/mikasa-kv.md)

- Rust: [`pub fn get(path: &str, key: &str) -> Result<Option<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L244)
- Rust: [`pub fn put(path: &str, key: &str, value: &str) -> Result<Option<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L250)
- Rust: [`pub fn delete(path: &str, key: &str) -> Result<Option<String>, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L265)
- Rust: [`pub fn compare_exchange( path: &str, key: &str, expected: &str, value: &str) -> Result<bool, String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L277)
- Rust: [`pub fn put_many(path: &str, entries: Vec<(String, String)>) -> Result<(), String>`](https://github.com/liy77/mikasa/blob/main/std/kv_store.rs#L300)

## text_data

Unicode scalar slicing, UTF-8 byte conversion and stable deduplication. Scalar indices and byte offsets are not interchangeable. Consult the profile restrictions before calling from JIT or AOT.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/text-data.md)

- Rust: [`pub fn scalar_count(input: &str) -> Result<i64, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L18)
- Rust: [`pub fn scalar_slice(input: &str, start: i64, end: i64) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L24)
- Rust: [`pub fn utf8_to_bytes(input: &str) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L45)
- Rust: [`pub fn utf8_from_bytes(input: Vec<i64>) -> Result<String, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L50)
- Rust: [`pub fn stable_unique_ints(mut input: Vec<i64>) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/text_data.rs#L67)

## crypto

Encoding, digests and message authentication. These are source declarations, not a cross-backend provider guarantee.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- [`func String base64_encode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L16)
- [`func u32 b64_value(c: u8)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L53)
- [`func String base64_decode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L73)
- [`func String hex_encode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L113)
- [`func String hex_decode(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L126)
- [`func String sha256(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L150)
- [`func String sha512(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L160)
- [`func String hmac_sha256(key: &str, msg: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L171)
- [`func i64 crc32(s: &str)`](https://github.com/liy77/mikasa/blob/main/std/crypto.mika#L188)

## pqc

Provider interfaces; use the guide for typed handles and allowed execution profiles. Ordinary source VM and generated Rust are distinct from explicitly authorized hosted profiles.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/pqc-quickstart.md)

- Rust: [`pub fn keygen() -> Result<PrivateKey, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L52)
- Rust: [`pub fn public_key(key: &PrivateKey) -> Result<PublicKey, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L58)
- Rust: [`pub fn export_public_key(key: &PublicKey) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L65)
- Rust: [`pub fn import_public_key(wire: Vec<i64>) -> Result<PublicKey, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L72)
- Rust: [`pub fn encapsulate(key: &PublicKey) -> Result<(Vec<i64>, SharedSecret), String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L81)
- Rust: [`pub fn decapsulate(key: &PrivateKey, wire: Vec<i64>) -> Result<SharedSecret, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L90)
- Rust: [`pub fn derive_key_bytes(secret: &SharedSecret, context: &str) -> Result<Vec<i64>, String>`](https://github.com/liy77/mikasa/blob/main/std/pqc.rs#L100)

## reflect

Inspect structured values and named fields. Methods are grouped by receiver or trait. Repeated implementations of the same trait contract are not separate public methods.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-safety.md)

- `Value`: [`func String show(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L50)
- `Reflected`: [`func Reflected new(type_name: &str, fields: Vec<(String, Value)>)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L71)
- `Reflected`: [`func String type_name(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L74)
- `Reflected`: [`func Vec<String> keys(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L77)
- `Reflected`: [`func Vec<Value> values(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L80)
- `Reflected`: [`func Vec<(String, Value)> fields(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L83)
- `Reflected`: [`func Option<Value> get(&self, name: &str)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L86)
- `Reflected`: [`func bool has(&self, name: &str)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L89)
- `Reflected`: [`func i64 len(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L92)
- `Reflected`: [`func bool is_empty(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L95)
- `Reflected`: [`func String show(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L99)
- `Reflect`: [`func Reflected reflect(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L109)
- `Reflect`: [`func Value to_value(&self)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L110)
- [`func Reflected of<T: Reflect>(value: &T)`](https://github.com/liy77/mikasa/blob/main/std/reflect.mika#L156)

## zlib_bytes

VM and generated Rust byte-vector API. Set a decompression limit; gzip and raw DEFLATE are not accepted. Linux native zlib uses buffer offsets instead of vectors.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-portable-zlib.md)

- Rust: [`pub fn zlib_compress_bytes(input: Vec<u8>) -> Result<Vec<u8>, String>`](https://github.com/liy77/mikasa/blob/main/std/zlib_bytes.rs#L27)
- Rust: [`pub fn zlib_decompress_bytes(input: Vec<u8>, max_output: i64) -> Result<Vec<u8>, String>`](https://github.com/liy77/mikasa/blob/main/std/zlib_bytes.rs#L34)

## portable_data

Named imports shared by Rust, VM, AOT and feature-enabled JIT. Text, CSV and relative-path checks are bounded and independent of a filesystem.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- [`func Result<int,int> portable_scalar_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L7)
- [`func Result<int,int> portable_csv_row_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L25)
- [`func Result<int,int> portable_relative_segments(path: &str, windows: bool)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L80)
- [`func Result<Vec<int>,int> portable_utf8_to_bytes(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L109)
- [`func Result<Vec<int>,int> portable_scalar_slice_bytes(text: &str, start: int, end: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L123)

- [`func Result<Vec<int>,int> portable_utf8_to_scalars(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L153)
- [`func Result<Vec<int>,int> portable_scalars_to_utf8(scalars: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L176)
- [`func Result<Vec<int>,int> portable_utf8_to_utf16(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L211)
- [`func Result<Vec<int>,int> portable_utf16_to_scalars(units: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L232)
- [`func Result<Vec<int>,int> portable_utf16_to_utf8(units: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L255)
- [`func Result<Vec<int>,int> portable_csv_column_counts(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L265)
- [`func Result<bool,int> portable_csv_is_rectangular(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_data.mika#L299)

## grep

Ordinary VM source/artifact. Literal line selection; optionally ignore case or invert. Not regular expressions.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-utilities.md)

- [`func Vec<String> grep(text: string, pattern: string)`](https://github.com/liy77/mikasa/blob/main/std/grep.mika#L20)
- [`func Vec<String> grep_select(text: string, pattern: string, ignore_case: bool, invert: bool)`](https://github.com/liy77/mikasa/blob/main/std/grep.mika#L24)

## awk

Ordinary VM source/artifact. Select one column per record. Column zero is the full line; missing fields yield empty strings. Not an awk interpreter.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-utilities.md)

- [`func string awk_field(record: string, field: int, separator: string)`](https://github.com/liy77/mikasa/blob/main/std/awk.mika#L25)
- [`func Vec<String> awk(text: string, field: int, separator: string)`](https://github.com/liy77/mikasa/blob/main/std/awk.mika#L29)

## fd

Ordinary VM source/artifact. Search regular filenames by literal substring; fd_all includes dot-prefixed names.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-utilities.md)

- [`func Vec<String> fd(root: string, pattern: string)`](https://github.com/liy77/mikasa/blob/main/std/fd.mika#L2)
- [`func Vec<String> fd_all(root: string, pattern: string)`](https://github.com/liy77/mikasa/blob/main/std/fd.mika#L6)

## du

Ordinary VM source/artifact. Sum logical regular-file bytes, not allocated disk blocks.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-utilities.md)

- [`func int du(root: string)`](https://github.com/liy77/mikasa/blob/main/std/du.mika#L3)

## jq

Ordinary VM source/artifact. Return compact fragments for the supported selectors. jq_raw unquotes strings. The standalone astra jq command has its own contract.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-utilities.md)

- [`func Vec<String> jq(doc: string, query: string)`](https://github.com/liy77/mikasa/blob/main/std/jq.mika#L92)
- [`func Vec<String> jq_raw(doc: string, query: string)`](https://github.com/liy77/mikasa/blob/main/std/jq.mika#L96)

## csv

Direct native Linux x86-64 only. Rewrite a CSV stream with an explicit size ceiling.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-csv.md)

- [`func IO<IntRange<0,2>> csv_rewrite(maximum: IntRange<4,786432>, report: bool)`](https://github.com/liy77/mikasa/blob/main/std/native/csv.mika#L29)

## native_base64

Direct native Linux x86-64 only. Encode/decode stdin to stdout.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/mikasa-native-base64.md)

- [`func base64_encode_stream()`](https://github.com/liy77/mikasa/blob/main/std/native/base64.mika#L6)
- [`func bool base64_decode_stream()`](https://github.com/liy77/mikasa/blob/main/std/native/base64.mika#L50)

## zlib

Direct native Linux x86-64 only. Pass byte-bank offsets and output capacity, not pointers or vectors.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/astra-native-zlib.md)

- [`func int zlib_buffer_limit()`](https://github.com/liy77/mikasa/blob/main/std/native/zlib.mika#L18)
- [`func int zlib_decompress(src: int, len: int, dst: int, capacity: int)`](https://github.com/liy77/mikasa/blob/main/std/native/zlib.mika#L285)
- [`func int zlib_compress(src: int, len: int, dst: int, capacity: int)`](https://github.com/liy77/mikasa/blob/main/std/native/zlib.mika#L491)

## std/utf8.mika

File import. Validate byte boundaries before slicing or interpreting UTF-8. Mutable buffer support depends on the backend.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/portable-utf8-map.md)

- [`func bool utf8_boundary(s: &str, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L3)
- [`func int utf8_scalar_at(s: &str, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L12)
- [`func int utf8_find_from(s: &str, needle: &str, start: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L25)
- [`func Vec<int> utf8_copy_span(s: &str, start: int, end: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L41)
- [`func usize utf8_scalar_width(scalar: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L50)
- [`func bool utf8_can_push_scalar(bytes: &Vec<int>, scalar: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L59)
- [`func utf8_push_scalar(bytes: &mut Vec<int>, scalar: int)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L66)
- [`func int utf8_bytes_scalar_at(bytes: &Vec<int>, offset: usize)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L87)
- [`func int utf8_bytes_scalar_count(bytes: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L117)
- [`func int utf8_bytes_first_invalid(bytes: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L132)
- [`func bool utf8_can_append_bytes(bytes: &Vec<int>, incoming: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L149)
- [`func utf8_append_bytes(bytes: &mut Vec<int>, incoming: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/utf8.mika#L155)

## std/bounded_map.mika

File import: an insertion-ordered association list. Compiler-provided map operations are documented in the guide, not declared in this file.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/portable-utf8-map.md)

- [`type Map<K, V> = Vec<(K, V)>`](https://github.com/liy77/mikasa/blob/main/std/bounded_map.mika#L3)

## std/portable_csv_table.mika

File import. Tables and cells are byte-oriented vectors. Use the status-bearing parse, edit and stringify operations. The listing includes top-level helpers, not a named-module allowlist.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- [`func Result<Vec<int>,int> portable_csv_parse_table(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L7)
- [`func int portable_csv_validate_table(table: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L64)
- [`func int portable_csv_find_mark(table: &Vec<int>, row: int, column: int, start: bool)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L118)
- [`func Result<Vec<int>,int> portable_csv_table_cell(table: &Vec<int>, row: int, column: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L144)
- [`func int portable_csv_frame_len(table: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L160)
- [`func Result<Vec<int>,int> portable_csv_set_table_cell(table: &Vec<int>, row: int, column: int, replacement: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L166)
- [`func Result<Vec<int>,int> portable_csv_stringify_table(table: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L196)
- [`func Result<Vec<int>,int> portable_csv_single_cell_row(cell: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L238)
- [`func Result<Vec<int>,int> portable_csv_append_table_row(table: &Vec<int>, row: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L256)
- [`func Result<Vec<int>,int> portable_csv_remove_table_row(table: &Vec<int>, row: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_csv_table.mika#L273)

## std/portable_json.mika

File import. Parse bounded JSON atoms, not arbitrary nested documents. The listing includes file helpers.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- [`func bool portable_json_space(byte: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L8)
- [`func int portable_json_start(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L12)
- [`func int portable_json_end(text: &str, start: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L19)
- [`func bool portable_json_keyword(text: &str, start: int, end: int, value: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L25)
- [`func Result<int,int> portable_json_integer_at(text: &str, start: int, end: int)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L37)
- [`func Result<int,int> portable_json_atom_kind(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L69)
- [`func Result<int,int> portable_json_integer(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L84)
- [`func Result<bool,int> portable_json_bool(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json.mika#L92)

## std/portable_json_document.mika

File import. Use portable_json_locate for a bounded JSON Pointer query. Internal pj_doc_ parser steps are not recommended entry points.

[Guide and limitations](https://github.com/liy77/mikasa/blob/main/docs/en/stdlib-data-io.md)

- [`func Result<Vec<int>,int> portable_json_locate(text: &str, pointer: &str)`](https://github.com/liy77/mikasa/blob/main/std/portable_json_document.mika#L306)

## array

Fixed-length checked operations over portable vectors, not Rust const-generic arrays. Bool repeat requires length 0–65,536.

Short class constructors: Array::repeat(value, length) and Array::repeat_bool(value, length) return vectors directly and require length 0–65,536. Invalid length fails the checked execution; use array_repeat_int if you need a recoverable Result.

- [`func Result<Vec<int>,int> array_repeat_int(value: int, length: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L4)
- [`func Result<Vec<int>,int> array_copy_exact_ints(values: &Vec<int>, length: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L12)
- [`func Result<Vec<int>,int> array_swap_ints(values: Vec<int>, a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L20)
- [`func Result<Vec<int>,int> array_replace_int(values: Vec<int>, index: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L29)
- [`func Vec<bool> array_repeat_bool(value: bool, length: int) requires { length >= 0 && length <= 65536 }`](https://github.com/liy77/mikasa/blob/main/std/array.mika#L39)

## vec

Checked owned vector transformations and borrowed bool/int queries. Output cap 65,536 elements.

Use IntVec::get_or(&values,index,fallback), first_or, last_or for explicit fallback reads. BoolVec::get_or, any, all, count_true cover boolean queries. These are checked, read-only methods; fallback is deliberately chosen by the caller.

- [`func Result<int,int> vec_get_int(values: &Vec<int>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L3)
- [`func Result<bool,int> vec_get_bool(values: &Vec<bool>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L7)
- [`func Result<Vec<int>,int> vec_concat_ints(left: &Vec<int>, right: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L11)
- [`func Result<Vec<int>,int> vec_insert_int(values: &Vec<int>, index: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L21)
- [`func Result<Vec<int>,int> vec_remove_int(values: &Vec<int>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L31)
- [`func Result<Vec<int>,int> vec_resize_ints(values: &Vec<int>, length: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L42)
- [`func Result<Vec<int>,int> vec_take_ints(values: &Vec<int>, length: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L54)
- [`func Result<Vec<int>,int> vec_drop_ints(values: &Vec<int>, length: int)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L62)
- [`func int vec_count_true(values: &Vec<bool>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L71)
- [`func bool vec_any_true(values: &Vec<bool>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L80)
- [`func bool vec_all_true(values: &Vec<bool>)`](https://github.com/liy77/mikasa/blob/main/std/vec.mika#L88)

## option

Real typed Option<int> results. Use immediate exhaustive matches; arbitrary generic input ADTs/closures are unsupported in checked AOT.

- [`func Option<int> option_int_if(condition: bool, value: int)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L4)
- [`func Option<int> option_nonzero_int(value: int)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L8)
- [`func Option<int> option_get_int(values: &Vec<int>, index: int)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L12)
- [`func Option<int> option_first_int(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L16)
- [`func Option<int> option_last_int(values: &Vec<int>)`](https://github.com/liy77/mikasa/blob/main/std/option.mika#L20)

## result

Real typed Result<int,int> and Result<bool,int> constructors preserving caller error codes.

- [`func Result<int,int> result_int_if(condition: bool, value: int, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L4)
- [`func Result<bool,int> result_bool_if(condition: bool, value: bool, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L8)
- [`func Result<int,int> result_require_nonzero(value: int, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L12)
- [`func Result<int,int> result_require_range(value: int, lower: int, upper: int, error: int)`](https://github.com/liy77/mikasa/blob/main/std/result.mika#L16)

## default

Explicit scalar and empty vector defaults; not the generic Rust Default trait.

- [`func int default_int()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L2)
- [`func bool default_bool()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L3)
- [`func Vec<int> default_vec_int()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L4)
- [`func Vec<bool> default_vec_bool()`](https://github.com/liy77/mikasa/blob/main/std/default.mika#L8)

## ops

Floor division, Euclidean remainder, overflow-checked left shift and arithmetic right shift.

- [`func Result<int,int> ops_floor_div(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L3)
- [`func Result<int,int> ops_euclidean_rem(a: int, b: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L11)
- [`func Result<int,int> ops_checked_shift_left(value: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L21)
- [`func Result<int,int> ops_arithmetic_shift_right(value: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ops.mika#L32)

## fmt

Native integer, binary64 floating-point, Unicode scalar alignment/truncation, data rows, and escaped diagnostics as bounded UTF-8 byte vectors. Advanced options return explicit errors.

- [`func Result<Vec<int>,int> fmt_int_radix_bytes(value: int, radix: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L25)
- [`func Vec<int> fmt_int_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L29)
- [`func bool fmt_radix_valid(radix: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L30)
- [`func Vec<int> fmt_bool_bytes(value: bool)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L31)
- [`func Result<Vec<int>,int> fmt_int_options_bytes(value: int, radix: int, upper: bool, prefix: bool, sign: int, group: int, separator: int, min_digits: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L51)
- [`func Vec<int> fmt_hex_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L94)
- [`func Vec<int> fmt_binary_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L95)
- [`func Vec<int> fmt_octal_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L96)
- [`func Vec<int> fmt_grouped_bytes(value: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L97)
- [`func Result<Vec<int>,int> fmt_align_bytes(text: &str, width: int, fill: int, direction: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L126)
- [`func Result<Vec<int>,int> fmt_pad_left_bytes(text: &str, width: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L152)
- [`func Result<Vec<int>,int> fmt_pad_right_bytes(text: &str, width: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L153)
- [`func Result<Vec<int>,int> fmt_center_bytes(text: &str, width: int, fill: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L154)
- [`func Result<Vec<int>,int> fmt_truncate_bytes(text: &str, maximum: int, ellipsis: bool)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L158)
- [`func Result<Vec<int>,int> fmt_repeat_text_bytes(text: &str, count: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L187)
- [`func Result<Vec<int>,int> fmt_join_ints_bytes(values: Vec<int>, separator: &str)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L199)
- [`func Result<Vec<int>,int> fmt_table_row_bytes(values: &Vec<int>, widths: &Vec<int>, separator: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L220)
- [`func Result<Vec<int>,int> fmt_quote_bytes(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L246)
- [`func Result<Vec<int>,int> fmt_float_fixed_bytes(value: f64, precision: int)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L384)
- [`func Result<Vec<int>,int> fmt_float_scientific_bytes(value: f64, precision: int, upper: bool)`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L388)
- [`class Fmt`](https://github.com/liy77/mikasa/blob/main/std/fmt.mika#L423): `integer`, `boolean`, `hex`, `binary`, `octal`, `grouped`, `decimal`.

## primitive

Portable i64 bounds, sign and bool helpers; no Rust primitive type imports.

- [`func int int_min()`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L2)
- [`func int int_max()`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L3)
- [`func int int_bits()`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L4)
- [`func bool int_is_negative(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L5)
- [`func bool int_is_positive(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L6)
- [`func int int_signum(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L7)
- [`func bool int_is_even(value: int)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L12)
- [`func bool bool_not(value: bool)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L13)
- [`func bool bool_xor(a: bool, b: bool)`](https://github.com/liy77/mikasa/blob/main/std/primitive.mika#L14)

## error

Explicit status classification and typed Result construction; no generic Error trait objects.

- [`func bool error_is_status(status: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L3)
- [`func Result<int,int> error_from_status(status: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L4)
- [`func Result<bool,int> error_require(condition: bool, code: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L8)
- [`func int error_status_kind(status: int)`](https://github.com/liy77/mikasa/blob/main/std/error.mika#L12)

## panic

Checked fatal precondition termination, not Rust unwind/catch.

- [`func void panic_assert(condition: bool) requires { condition }`](https://github.com/liy77/mikasa/blob/main/std/panic.mika#L2)
- [`func void panic_now() requires { false }`](https://github.com/liy77/mikasa/blob/main/std/panic.mika#L5)

## mem

Checked logical offset/alignment arithmetic; not an address or ABI size guarantee.

- [`func bool is_aligned_offset(offset: int, alignment: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L12)
- [`func Result<int,int> padding_needed_for(offset: int, alignment: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L18)
- [`func Result<int,int> align_up(offset: int, alignment: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L26)
- [`func Result<int,int> array_layout_size(element_size: int, alignment: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L38)
- [`func bool checked_range(length: int, offset: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/mem.mika#L53)

## alloc

Owned byte vectors; no raw allocator handles. Limits and status in the memory guide.

- [`func int alloc_byte_limit()`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L3)
- [`func Result<Vec<int>,int> alloc_filled_bytes(size: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L5)
- [`func Result<Vec<int>,int> alloc_zeroed_bytes(size: int)`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L17)
- [`func Result<Vec<int>,int> resize_bytes(data: &Vec<int>, size: int)`](https://github.com/liy77/mikasa/blob/main/std/alloc.mika#L30)

## ptr

Bounded byte-vector offsets and checked reads/writes returning copies, not raw pointers.

- [`func Result<int,int> read_byte(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L17)
- [`func Result<int,int> read_i64_le(data: &Vec<int>, offset: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L23)
- [`func Result<Vec<int>,int> write_byte(data: &Vec<int>, offset: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L36)
- [`func Result<Vec<int>,int> write_i64_le(data: &Vec<int>, offset: int, value: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L50)
- [`func Result<Vec<int>,int> copy_within_bytes(data: &Vec<int>, source: int, target: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L71)
- [`func Result<Vec<int>,int> zero_range_bytes(data: &Vec<int>, offset: int, count: int)`](https://github.com/liy77/mikasa/blob/main/std/ptr.mika#L85)

## ascii

Integer ASCII classification and case conversion.

- [`func bool is_ascii(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L2)
- [`func bool is_ascii_digit(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L3)
- [`func bool is_ascii_uppercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L4)
- [`func bool is_ascii_lowercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L5)
- [`func bool is_ascii_alphabetic(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L6)
- [`func bool is_ascii_alphanumeric(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L9)
- [`func bool is_ascii_hexdigit(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L12)
- [`func bool is_ascii_whitespace(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L15)
- [`func bool is_ascii_control(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L18)
- [`func bool is_ascii_graphic(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L21)
- [`func bool is_ascii_punctuation(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L22)
- [`func int to_ascii_uppercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L27)
- [`func int to_ascii_lowercase(value: int)`](https://github.com/liy77/mikasa/blob/main/std/ascii.mika#L31)

## char

Unicode scalar validation, UTF-8/UTF-16 lengths and radix digit conversion.

- [`func bool is_scalar(value: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L2)
- [`func Result<int,int> len_utf8(value: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L5)
- [`func Result<int,int> len_utf16(value: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L12)
- [`func Result<int,int> to_digit(value: int, radix: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L18)
- [`func Result<int,int> from_digit(digit: int, radix: int)`](https://github.com/liy77/mikasa/blob/main/std/char.mika#L27)

## str

Find the last occurrence, including overlaps. Returns the UTF-8 byte offset, -1 on a miss, or the byte length for an empty pattern.

- [`func Result<int,int> find_last_text(text: &str, pattern: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L235)

Search starts at a UTF-8 byte offset and returns the absolute position or -1. An empty pattern returns the supplied start. `Err(2)` indicates a start outside zero through the byte length inclusive.

- [`func Result<int,int> find_text(text: &str, pattern: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L119)
- [`func Result<int,int> find_text_from(text: &str, pattern: &str, start: int)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L124)

Bounded UTF-8 byte/scalar operations and decimal parsing. @string is an alias of @str, not a mutable Rust String.

- [`func Result<int,int> byte_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L3)
- [`func Result<int,int> char_count(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L8)
- [`func Result<bool,int> is_ascii_text(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L18)
- [`func Result<bool,int> starts_with(text: &str, prefix: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L26)
- [`func Result<bool,int> ends_with(text: &str, suffix: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L36)
- [`func Result<int,int> find_byte(text: &str, byte: int)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L47)
- [`func Result<int,int> compare_bytes(left: &str, right: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L56)
- [`func Result<int,int> parse_int(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/str.mika#L74)

## hash

Bounded Adler-32 and DJB2 checksums, not cryptographic hashes.

- [`func Result<int,int> adler32(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/hash.mika#L3)
- [`func Result<int,int> djb2_32(text: &str)`](https://github.com/liy77/mikasa/blob/main/std/hash.mika#L14)

## Scope and validation

This index covers the public functions and methods declared by the bundled source modules listed above plus the identified file-import APIs. It is not an inventory of compiler intrinsics, VM dispatcher-only primitives, Rust dependencies, GUI toolkit methods or every hosted profile. Internal adapters, test functions and private loader helpers are not public imports.

```sh
node scripts/stdlib-reference.mjs --check
```
