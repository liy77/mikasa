# C ABI types and trusted scalar FFI (@c)

[Português (Brasil)](../pt-br/native-c-ffi.md)

The @c library loads a local shared C library through the operating system, binds explicitly declared scalar C signatures, and calls the actual exported native function. Use it for **trusted native code** whose ABI you already know. The library is not a sandbox. The separate [mikasa c-lib](mikasa-c-interop.md) command exports Mikasa functions for a C caller; this guide covers the opposite direction.

## C ABI types in Mikasa with generated Rust

Import exact target C types instead of assuming that C `char` is signed or
that `long` is always 64-bit:

```mikasa
import { c_void, c_char, c_int, c_long, c_uint, CStr, CString } from @c
```

The ordinary generated-Rust module exports `c_void`, `c_char`, `c_schar`, `c_uchar`, `c_short`,
`c_ushort`, `c_int`, `c_uint`, `c_long`, `c_ulong`, `c_longlong`,
`c_ulonglong`, `c_float`, `c_double`, `CStr` and `CString`. These are
the real Rust `std::ffi` types, not integer handles. In a project using
`syntax = "rust"`, for example:

```mikasa
import { c_void } from @c
extern "C" func *mut c_void identity(p: *mut c_void) { return p }
```

A `c_void` pointer is an opaque raw address, not a Mikasa integer.
Dereferencing it or invoking an unsafe foreign function still requires the
appropriate Rust safety invariants. Rust generation uses Cargo; ordinary
generated Rust also provides these named type imports. On the VM
and hosted AOT, `#[link]` declarations accept the same `c_` names without a
type import, and an address is an `int`: see [any C signature](#any-c-signature).
The regular Mikasa wrappers keep their existing int/f32/f64 value semantics. In [direct Rust imports](precise-stdlib.md), the Rust compiler resolves the public names of the entire std::ffi module; the scalar broker remains separate.

## Call a C function

For a C export with signature `int add(int a, int b)` (32-bit C int on the supported targets), use the matching i32 binding and arity:

```mikasa
import { CLibrary } from @c

func main() {
    lib = CLibrary::open_trusted("/absolute/path/to/library.so")
    add = lib.bind_i32("add",2)
    println(add.call2(20,22))
    add.close()
    lib.close()
}
```

Use the real absolute path to a shared library (`.dll` on Windows, `.so` on Linux or `.dylib` on macOS). Loading may run native initialization code, and C code can perform any operations allowed to the host process. Native functions are **not** isolated, and they can crash, hang or modify the process. Only load libraries you built or otherwise trust and use the exact declared C ABI. An exported symbol does not encode a verifiable C signature; a falsely declared signature can cause undefined behavior.

## API

| Class and method | Purpose |
| --- | --- |
| CLibrary::open_trusted(path) | Load an absolute regular-file path; resolve dependencies using the OS. |
| library.bind_i32(symbol, arity) | Bind a C signed 32-bit integer function (returns CI32). |
| library.bind_i64(symbol, arity) | Bind a C signed 64-bit integer function (returns CI64). |
| library.bind_f32(symbol, arity) | Bind a C float function (returns CF32). |
| library.bind_f64(symbol, arity) | Bind a C double function (returns CF64). |
| function.call0() / call1(a) / call2(a,b) / call3(a,b,c) | Call exactly the bound number of same-lane arguments; result is the same lane. |
| function.close() | Invalidate that binding, including copies. |
| library.close() | Invalidate its bindings before unloading its library reference. |

For the four original classes, every argument and return has the same scalar C lane, and arity is 0–3. The Mikasa CI32 and CI64 classes return Mikasa int; CI32 narrows input with an explicit range check. CF32 and CF64 use Mikasa f32 and f64. For anything else, use [any C signature](#any-c-signature) below.

32 live libraries and 256 live bindings per registry; library paths up to 4096 UTF-8 bytes, export names up to 255 ASCII letters/digits/underscores, no ordinal lookup. IDs are monotonic, not pointer values. Closing a library invalidates all still-bound functions even if a copy exists. Invalid path, symbol, arity, range and stale handles stop execution with a diagnostic. Separate libraries are independent. The shared registry caches the typed function pointer at bind time; it never guesses functions or signatures.

### Additional scalar signatures

`lib.bind_void(symbol,0)` returns CVoid for `void(void)`; arity 1 accepts `void(int32_t)`. Call `call0()` or `call1(value)`, with no result. `lib.bind_f64_i32(symbol)` and `lib.bind_i32_f64(symbol)` bind `double(double,int32_t)` and `double(int32_t,double)`; both offer `call2`. i32 arguments are range-checked before dispatch. These manual bindings do not enable arbitrary mixed ABIs or new #[link] signatures. See the [example](../../examples/native/c_ffi_extended.mika).

## Any C signature

`CLibrary::bind(symbol, signature)` accepts up to 16 arguments of mixed types, on the VM, checked VM, JIT, hosted AOT and generated Rust. Write the result and then the arguments: `"i32(ptr,u32,f64)"`. The types are `void` (result only), `bool`, `i8`/`u8` to `i64`/`u64`, `isize`, `usize`, `char`, `long`, `ulong`, `f32`, `f64` and `ptr`. The width of `long` and the sign of `char` are the host's. Integers are range checked before the call; `u64` and pointers use all 64 bits of an `int`.

A `#[link]` block takes the same types with their usual names, including `*mut T`, `*const T` and the `c_` names, and writes the wrappers for you. Use `name` for a library of the operating system: only the system's own folders are searched. `extern "system"` is accepted on the supported 64-bit hosts, where it is the C ABI.

```mikasa
import { CMemory } from @c

#[link(name = "user32")]
extern "system" {
    func isize GetForegroundWindow();
    func i32 GetWindowTextW(window: isize, text: *mut u16, size: i32);
}

func main() {
    title = CMemory::alloc(512)
    _size = GetWindowTextW(GetForegroundWindow(),title.address(),256)
    println(title.get_utf16(0,256))
    title.free()
}
```

| Class | Purpose |
| --- | --- |
| CFunction | `call0`–`call3`; for more arguments, `push(a,b,c)` the first ones three at a time and call with the last. `CFunction::at(address,signature)` binds a function pointer, `CFunction::method(object,index,signature)` an entry of a COM-style interface. |
| CBits | Floats travel to a CFunction as their bits: `of_f32`, `of_f64`, `to_f32`, `to_f64`. `#[link]` does it for you. |
| CMemory | `alloc(size)` gives zeroed memory for structs and arrays, with bounds checks. `trusted(address)` reads and writes an address the C code gave, unchecked. `get_`/`set_` for each type take byte offsets; `set_text`, `get_text`, `set_utf16` and `get_utf16` handle zero-terminated text. |
| CCallback | A function pointer for C. It keeps up to four integer or pointer arguments of each call, which the program reads after the C function returns, and answers a value chosen before: `returning(value)`, or `returning_for(value,calls,after)` to end an enumeration. |

Pass structs by pointer, and compute the offsets of their fields as the C compiler does. Struct values as arguments, variadic functions, and callbacks that must run Mikasa code before they answer are not supported. In hosted AOT the memory and the callbacks belong to the companion process, and each access is a call to it. See the [complete example](../../examples/native/c_abi.mika).

## Build and run the fixture

The [C fixture](../../examples/native/c_ffi_fixture.c) exports the original 16 homogeneous signatures. On Linux:

```sh
cc -shared -fPIC -O2 examples/native/c_ffi_fixture.c -o /tmp/libmikasa_c_fixture.so
```

On Windows, build a DLL with a compatible C compiler and MSVC ABI; on macOS, use `cc -dynamiclib`. Replace the placeholder absolute path in the [Mikasa fixture](../../examples/native/c_ffi.mika), then execute the same source:

```sh
mikasa run --services examples/native/c_ffi.mika
mikasa run --backend vm examples/native/c_ffi.mika
mikasa run --backend rust examples/native/c_ffi.mika
```

The native AOT service route runs real checked PE/ELF machine code with a host companion that owns the C library. Use the **host** path and ABI: when a Windows host brokers an ELF guest with WSL, the loaded library is still a Windows DLL. Freestanding AOT cannot load the service. The interpreter, checked ownership mode, optional JIT, and generated Rust share the scalar registry contract. The generated Rust module links libloading 0.8.9; ordinary Astra execution does not invoke Cargo. Never use untrusted C code, regardless of backend, and do not assume a guest deadline stops arbitrary native library code.

## Link declarations (dynamic #[link])

For repeatedly called C exports, declare functions once instead of opening and binding objects manually. The same source is lowered to the shared C registry on each backend:

```mikasa
#[link(path = "/absolute/path/to/libmikasa_c_fixture.so", kind = "dylib")]
extern "C" {
    #[link_name = "mika_i32_2"]
    func i32 add(a: i32, b: i32);
    func i32 mika_state_step(value: i32);
}

func main() {
    println(add(20,22))
    println(mika_state_step(1))
    println(mika_state_step(1))
}
```

The three outputs from the trusted fixture are 42, 1 and 2. The runtime opens the library on the first call, caches the typed symbol and keeps its reference alive until the registry ends. C globals therefore survive repeated calls. `#[link_name = "export"]` is optional; without it the Mikasa function name is the exact C export name. Declarations take up to 16 arguments of any [supported type](#any-c-signature). The generated wrappers expose integers and pointers as int, check narrowing, and preserve bool, f32 and f64. Declarations must end in semicolons and have no Mikasa body. Rust-style `fn add(a: i32,b: i32) -> i32;` and explicit `unsafe extern "C"` are equivalent accepted spellings.

Give `path`, the absolute path of the trusted shared library, or `name`, a library of the operating system; `kind = "dylib"` is optional. `kind = "static"` works only for [arm64 objects](native-cli.md#arm64-objects-for-ios-macos-and-linux). Other ABIs, variadic functions and unknown attributes are rejected. This attribute is **dynamic loading**, not Rust's link-time static-library directive. Astra freestanding AOT does not invoke a system linker; broker-backed native execution uses the actual C library instead.
On supported native hosts use `mikasa run --services FILE.mika`, and use `--backend vm` or `--backend rust` explicitly for the other routes. The complete [link fixture](../../examples/native/c_link.mika) checks all four lanes and repeated stateful calls with the same library. In code that manages the registry explicitly, `CLibrary::open_linked(path)` and `bind_linked_i32/I64/F32/F64(symbol,arity)` expose the same cached dynamic handles. Closing one of those handles invalidates it and subsequent linked calls will reopen/rebind as needed. Use ordinary `open_trusted` and `bind_i32/I64/F32/F64` for independent explicit lifetime management.

The declaration's types are a promise about the **actual C ABI**. Symbols alone cannot verify that promise. Never load or link untrusted libraries, and do not try alternate signatures to discover a function's parameters.
