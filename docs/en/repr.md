# Type representations (repr)

[Português (Brasil)](../pt-br/repr.md)

See [Mikasa types](types.md) for type spellings, widths and backend support.

Use `#[repr(...)]` on a named type when its representation matters at a binary boundary. The Rust backend preserves the actual Rust representation attribute: Rust determines the in-memory layout and ABI; it checks the field and variant rules. Mikasa recognizes the attribute itself and reports invalid hints, placement and combinations during `check` and in the editor.

## Portable scalar-record boundary

On Astra VM, checked ownership VM and direct x86-64 native AOT, the checked portable profile provides real C-layout **byte serialization**, not C-compatible internal stack slots. It works for non-generic plain named structs containing `bool`, `int`/`i64`, `f64`, with explicit representation:

- `#[repr(C)]`: declaration order, C-style alignment and padding.
- `#[repr(C, packed)]` or `#[repr(C, packed(N))]`: field alignment capped at N (default 1).
- `#[repr(C, align(N))]`: minimum alignment N; tail padding rounds up.
- `#[repr(transparent)]`: exactly one supported scalar field.

The portable profile is the little-endian x86-64 C layout (boolean size/alignment 1, signed int 8/8, f64 8/8). Alignment must be a positive power of two, at most 256 for this profile. The checked byte representation is limited to 4096 bytes. No raw field memory addresses, unaligned borrows, unions, nested records, polymorphic, dynamically sized or reference fields, or C by-value struct ABI are implied. Unsupported requested representations fail on Astra rather than silently becoming ordinary structs.

The compiler generates methods, so no imports or manual padding arithmetic are needed:

```mikasa
#[repr(C)]
struct Header {
    active: bool
    count: int
    done: bool
}

func main() {
    header = Header { active: true, count: 258, done: false }
    println(Header::repr_size())           // 24
    println(Header::repr_align())          // 8
    println(Header::repr_offset("count"))  // 8
    bytes = header.repr_bytes()
    println(bytes[8])                     // 2
    println(bytes[9])                     // 1
}
```

`repr_bytes()` returns a `Vec<int>` of byte values 0–255, with deterministic zero padding. Integer fields use signed little-endian two's-complement; floating fields use IEEE binary bit patterns. `repr_offset(name)` returns -1 for an unknown field. A copy of the returned vector is independent of the original value. For a binary host buffer on Astra, use `Buffer::from_bytes(header.repr_bytes())` with [@buffer](native_services_buffer.md); do not equate a vector's internal memory with a C pointer.

```sh
mikasa run examples/native/repr_layout.mika
mikasa run --backend vm examples/native/repr_layout.mika
mikasa run --backend rust examples/native/repr_layout.mika
```

The Rust backend also generates these methods for the same scalar-record profile, using the current target’s real Rust layout (portable byte parity is defined for x86-64). Tests independently compare Rust `size_of`, `align_of` and `offset_of!` to the expected layout and check the actual bytes.

## Full Rust-specific representations

```mikasa
#[repr(u8)]
enum State {
    Ready = 7,
    Running = 200
}
```

Integer enum representations (`u8/u16/u32/u64/u128/usize` and signed counterparts) and Rust-only legal type layouts are emitted as actual Rust attributes. Use `mikasa build --backend rust` or `mikasa run --backend rust`. The Rust compiler validates discriminants, field widths, enum variants, alignment, and all other ABI constraints. `repr(Rust)` explicitly selects Rust representation.

Astra's portable contract intentionally does not admit integer enum representations, Rust-default layouts, generic/heap-backed representations or arbitrary native FFI structures. The C scalar-symbol boundary is described in [C and C++ interoperability](mikasa-c-interop.md). C by-value structs and reference aliasing are not part of that boundary. The optional JIT is subject to its existing expression/vector support; it is not an independent claim of ABI layout.

## Packed data safety

Packing controls the boundary representation. On Astra, field access remains checked language-value access, not an unaligned pointer. Rust enforces its own packed-reference restrictions. Always copy a packed scalar before passing it by reference; the generated boundary serializer copies field values. Do not transmute or expose uninitialized padding.
