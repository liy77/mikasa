# Managed AOT backend

[English](en/managed-aot.md) · [Português (Brasil)](pt-br/managed-aot.md).

`--backend managed` compiles a Mikasa program to x86-64 machine code with a garbage-collected runtime. It supports classes, closures, collections, `json`, threads and the standard library modules. It currently targets Windows x64.

```sh
mikasa run --backend managed app.mika -- first second
mikasa build --backend managed app.mika -o app.exe
mikasa build --backend managed --gui app.mika -o app.exe
mikasa test --backend managed app.mika
```

Set `backend` to `managed` in the `$runtime` section of `properties.kson` to use it for `run` and `build`. `--gui` builds an executable that opens no console. The standalone `mikasa-managed` tool offers the same commands: `run`, `test`, `build`, `build-gui` and `build-tests`.

## Values

- Class instances and `Vec`s are shared references. Mutating a copy taken from a field or a `Vec` changes the original. `clone()` makes a shallow copy.
- A `struct` behaves as a class, as it does in the VM: assigning it shares the value. `impl` blocks of structs and classes add methods; traits are not available.
- Strings are immutable. `find` and `slice` use byte offsets, and `find` returns -1 when nothing matches.
- Closures such as `|n| n * 2` capture their surroundings and can be passed to `map`, `filter` and `sort_by`.
- `json` values are read with `value["key"]`.
- Unknown free functions are compile errors. Class methods are resolved when they run, so a misspelled method fails at run time.
- `requires` and `ensures` contracts are checked at run time.

## Built-in methods

| Type | Methods |
| --- | --- |
| string | `trim`, `trim_start`, `trim_end`, `find`, `slice`, `replace`, `lines`, `chars`, `contains`, `starts_with`, `ends_with`, `to_lowercase`, `to_uppercase`, `byte_at`, `byte_len` |
| Vec | `push`, `pop`, `insert`, `remove`, `clear`, `map`, `filter`, `sort_by`, `sorted`, `join` |
| Option, Result | `is_some`, `is_none`, `is_ok`, `is_err`, `unwrap`, `unwrap_or` |
| float | `abs`, `sqrt`, `round`, `floor`, `ceil`, `sin`, `cos`, `atan2` |

## Threads and callbacks

`spawn(worker)` and `spawn_with(input, worker)` from `@sync` start a thread, and `join(handle)` returns its result. Calls into C through `@c` release the runtime, so other threads keep running during long native calls.

`callback(handler)` returns the address of a C function that calls `handler` with the first six integer arguments and returns its `int` result. A program can create at most 32 callbacks.

```mika
import { callback } from @sync

func int on_window(window: int, _b: int, _c: int, _d: int, _e: int, _f: int) { return 1 }

func main() {
    address = callback(on_window)
    println(address != 0)
}
```

## Buffers and native memory

`buffer.copy_to_address(address, index, count)` copies `count` bytes from `index` in the `Buffer` to a native address. `copy_from_address(address, index, count)` copies the other way. The address must point to at least `count` valid bytes.

`@c` also reads and writes single values in native memory: `load_u8`, `load_i8`, `load_u16`, `load_i16`, `load_u32`, `load_i32`, `load_i64`, `load_f32` and `load_f64`, with matching `store_*` functions. `load_f32(address)` reads at `address` and `load_f32(address, index)` reads element `index`. `store_f32(address, value)` and `store_f32(address, index, value)` write the same way.

## Kernels

A `#[kernel]` function compiles to unboxed x86-64 code for numeric work such as pixels and audio. Its parameters, locals and result are `int`, `float` or `bool`. It can use arithmetic, bitwise operators, comparisons, `if`, `while`, `loop`, `for` over ranges, the ternary operator, `requires`, module constants, other kernels and the `@c` `load_*` and `store_*` functions. Ordinary functions call kernels directly.

```mika
import { load_u8, store_u8 } from @c

#[kernel]
func void brighten(pixels: int, count: int, gain: float) {
    for i in 0..count {
        v = ((load_u8(pixels, i) as f64) * gain).round().clamp(0.0, 255.0) as int
        store_u8(pixels, i, v)
    }
}
```

Kernels support `abs`, `sqrt`, `min`, `max`, `clamp`, `signum` on integers, and `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `ln`, `log2`, `log10`, `pow`, `hypot`, `floor`, `ceil`, `round`, `trunc` and `rem` on floats. See the [kernel example](../examples/native/managed_kernel.mika).

## In-process windows

`UiHost` from `@uikit` drives a MocidaUI document inside the same process. It comes from a host linked into the executable: a program that embeds `mikasa-managed` calls `register_ui_host` with a `UiHostTable` before `mikasa_managed::cli()`. `UiHost::available()` tells whether such a host is present.

```mika
import { UiHost } from @uikit

func main() {
    window = UiHost::open("app.mui", false)
    if !window.valid() { println(window.error()); return }
    while window.next() {
        window.set_i32("count", window.get_i32("count") + 1)
    }
}
```

`next()` waits for the next tick and returns false once the window closes. `get` and `set` handle text signals, `get_i32` and `set_i32` integer signals, and `keep_animating()` asks for another tick. `UiHost::on_renderer(address, value)` runs the callback at `address` on the renderer thread during a tick. The first 4 ms of each tick keep the runtime lock, and callbacks from native code take it before background threads.

`HostGlass` from `@uikit` paints Liquid Glass over the live desktop for see-through windows. `follow(window, message)` watches what is behind `window` and posts `message` when it changes, `stop()` ends that, `behind()` returns 1 for a light backdrop, 0 for a dark one and -1 while idle, and `auto_ink(mode)` picks the ink. `compose`, `capture` and `shape` work on native pixel memory.

See the [runnable example](../examples/native/managed.mika).

Mikasa Native also runs this example, within the limits in [AOT coverage](en/aot-stdlib-coverage.md).

## Building through LLVM

`mikasa-managed build-llvm app.mika app.exe` lowers the same program to LLVM IR and links it with the runtime as a static library, so the executable carries no compiler. It is experimental and runs on Windows x64, Linux x64 and macOS (arm64 and x64); see [requirements](../REQUIREMENTS.md).

The same compiler is `mikasa build --backend llvm` and `mikasa run --backend llvm` (or `backend = "llvm"` in the project configuration). It needs clang and the runtime static library, taken from `MIKASA_RT_LIB` or from beside `mikasa`; without them it stops with an error.

Without `--backend`, `mikasa build` and `mikasa run` try the static native compiler first (`--backend native --strict`), whose programs carry no runtime, and use LLVM AOT for what it refuses. If clang or the runtime library is missing, or LLVM rejects the program, every compilation prints a warning saying why and uses the native compiler. Flags only the native compiler knows (`--dynamic`, `--strict`, `--target`, `--services`, `--gui` and the grants) also select it, as does `MIKASA_LLVM=0`.

A library named `mikasa_managed_lean.lib` (`libmikasa_managed_lean.a`) beside the runtime library, built with `--no-default-features --features bare`, is linked for programs that import no library and use no C FFI or byte buffer. It carries no network, TLS or async runtime.

A program with Rust imports is built with their libraries (`mika_bridge_*`, or the adapter) copied beside the executable. Ship them together.

The runtime library must be built from the same sources as `mikasa-managed`; a different one does not link.

| Variable | Use |
| --- | --- |
| `MIKASA_RT_LIB` | The runtime static library. Defaults to `mikasa_managed.lib` next to `mikasa-managed`. |
| `MIKASA_CLANG` | The `clang` to use. |
| `MIKASA_LINK_ARGS` | Further linker arguments, separated by `;`. |
| `MIKASA_RT_INIT` | A function of the runtime library to call first, used by UI hosts. |
| `MIKASA_KEEP_IR` | Keeps the `.ll` file next to the output. |

Each optional service is a feature of the runtime library (`gpu`, `image`, `pdf`, `db`, `quic`), so a program links only what it imports. Calling a service the library was built without fails when the program runs. Do not use the `lean` feature for programs that call C or other host services.

## Language support

- `async`, `await`, `spawn`, `join!`, `select!` and `timeout`: each future is a task on its own thread, started where it is created. `select!` and `join!` take the arities the examples use (two arms; two or three futures).
- `Fx` plans, closures, boxes and scoped heaps.
- `invariant` blocks of a struct, checked on every field write.
- Rust imports: `.rs` files, Cargo packages and `@cargo` adapters whose functions take and return one of `i32`, `i64`, `f32` or `f64`, with up to three arguments. Set `MIKASA_TRUST_RUST=1` to allow the build. The built program loads the library from the build cache, so it does not yet move to another computer.

`#[kernel]` functions keep the machine code of the managed backend; LLVM does not optimize them.
