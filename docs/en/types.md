# Types, variables, and inference

[Português (Brasil)](../pt-br/types.md)

A type describes what a value means, what operations are allowed, and how it can be passed to a function. Mikasa can infer local types when there is enough information. A value inferred with `auto` is not an untyped variable that can freely change its type.

## Declare a variable

```mika
func auto twice(value: int) {
    return value * 2
}

func main() {
    auto count = 21
    mut total: int = twice(count)
    total += 1
    label: string = "Total"
    println("${label}: ${total}")
}
```

- `count = 21` and `auto count = 21` both introduce an inferred immutable binding.
- `mut total: int = ...` explicitly declares a signed integer that can be reassigned. `mut` changes mutability, not type.
- `func auto twice(value: int)` infers one return type from the body. If inference is ambiguous, annotate the result: `func int twice(value: int)`.
- Use a concrete parameter type for portable public API signatures. The ordinary VM accepts `x: auto`; checked Astra can specialize supported direct calls only when the argument type is concrete and consistent across all calls. Rust lowering requires explicit parameter types, or a declared generic parameter. `auto` does not mean generic polymorphism.

The [auto example](../../examples/mikasa/auto_bindings.mika) prints 14 through the portable result-inference form. Run with `mikasa run` on a supported native host or choose `--backend vm` / `--backend rust` explicitly.

### When to use `auto`

`auto` asks the compiler to infer a concrete type at the binding or return
site. It does not introduce a new runtime type and does not allocate a
wrapper. For example, `auto visits = 42` infers `int`, while
`auto active = true` infers `bool`. Use `mut visits = 42` for an
inferred mutable counter; changing it to a boolean is rejected by checked
Astra and Rust. The ordinary VM retains its general dynamic execution
rules, so use `mikasa check --backend native` (or owned VM) when you need
static guarantees. Specify `items: Vec<int> = []` instead of assuming
an empty collection reveals its element type. Return inference works for
supported expressions; explicit return annotations keep a public API
stable and avoid ambiguity.

## Scalar values

| Mikasa spelling | Meaning | Rust spelling |
| --- | --- | --- |
| int, int64, i64 | Signed 64-bit integer, -2^63 through 2^63-1 | i64 |
| int8, int16, int32 | Signed integer widths 8, 16, 32 | i8, i16, i32 |
| uint, uint64, u64 | Unsigned 64-bit integer, 0 through 2^64-1 | u64 |
| uint8, uint16, uint32 | Unsigned widths 8, 16, 32 | u8, u16, u32 |
| float32, f32 | IEEE 754 binary32, roughly 7 significant decimal digits | f32 |
| float, float64, f64 | IEEE 754 binary64, roughly 15–17 significant decimal digits | f64 |
| bool | Logical true or false | bool |
| string, String | UTF-8 text | String |
| str, &str | String slice / borrowed text in Rust; checked text lane in Astra | str, &str |
| void, () | No useful returned value (unit) | () |

The widths in this table are language spellings and Rust lowering. Astra's ordinary VM stores integer values in a signed 64-bit lane and floats in a binary64 lane. The checked native backend supports signed 64-bit scalar operations and explicit binary32/binary64 floating-point arithmetic. The narrower/unsigned spellings do not, by themselves, guarantee identical overflow, layout or representation on every Astra backend. Use the portable `int` profile and checked conversion functions from `@convert` for cross-backend range validation. Use explicit C bindings for external ABI widths. `usize`, `isize`, `i128` and `u128` may be emitted to Rust; do not assume all such widths exist in Astra.

An integer division by zero is an error in the checked integer profile. Floating-point division follows IEEE rules (infinity and NaN may result). Floating-point values have finite precision; use tolerance or a domain-appropriate comparison rather than expecting every decimal result to be exact.

```mika
func main() {
    value: int = 42
    precise: f64 = 2.5
    single: f32 = 2.5
    println(value)
    println(precise * 2.0)
    println(single.sqrt() > 1.0)
}
```

Use `as f32`, `as f64`, or `as int` for documented native scalar casts; checked narrowing and saturation are in [numeric helpers](stdlib-numeric.md). Not every method of a Rust primitive is implemented in every backend.

Text is UTF-8, and a byte length is not a count of Unicode characters. Use the documented string and UTF-8 helpers rather than indexing a string as if each byte were one character. Use `@buffer` for arbitrary binary data.

## Composite types

| Type | Use |
| --- | --- |
| Vec<T> | Growable sequence of T values |
| [T; N] | Fixed-size array on supported Rust forms; checked native vectors have separate allocation rules |
| (A, B) | Tuple, two values with independent types |
| Option<T> or T? | Some(value) or None, an optional value |
| Result<T,E> | Ok(value) or Err(error), explicit failure |
| &T | Shared borrow; no ownership transfer |
| &mut T | Exclusive mutable borrow; may write back to the owner |
| &[T] | Shared slice of a sequence; lifetime tied to source in supported checked forms |
| HashMap<K,V>, HashSet<T>, VecDeque<T> | Typed collections; native generic collections specialize int/bool lanes |

The native checked subset supports only documented element types, record fields, tuple shapes and Result payloads. Rust supports broader generic types; the ordinary VM does not enforce the complete Rust borrow checker. See [collections](native-collections.md), [borrows](astra-ownership.md), [lifetimes](astra-lifetimes.md) and [backend guarantees](astra-safety.md).

```mika
struct Point { x: int, y: int }

func int area(point: Point) {
    return point.x * point.y
}

func main() {
    point = Point { x: 6, y: 7 }
    values: Vec<int> = [10, 20, 30]
    println(area(point))
    println(values[1])
}
```

A `struct` creates a named type; an `enum` defines alternative variants. Classes group fields and methods and support documented inheritance/interface forms. Their internal representation is not automatically a C or Rust ABI. For layout at a native boundary, consult [C interop](native-c-ffi.md).

## Phantom types: compile-time identity without a marker field

A phantom parameter makes two values different types even if their stored
fields are identical. This is useful for domain identifiers (a user ID is not
an order ID), units, and type-state APIs. It is not a runtime string tag,
address, or dynamically allocated object.

```mika
struct UserKind {}
struct OrderKind {}

struct Identifier<Tag> {
    phantom Tag
    value: int
}

func int read_user(id: Identifier<UserKind>) {
    return id.value
}

func main() {
    auto user = Identifier::<UserKind> { value: 42 }
    auto order = Identifier::<OrderKind> { value: 42 }
    println(read_user(user))
    // read_user(order)  // error: different marker identity
}
```

`auto user` retains `Identifier<UserKind>`; inference does not erase
the marker. `Identifier<OrderKind>` is a different nominal type, not an
alias for an integer and not implicitly convertible. Conversion between
units should be a deliberately named function that validates or transforms
the underlying data.

In generated Rust, `phantom Tag` is real `std::marker::PhantomData<Tag>`,
which is zero-sized and affects Rust's type checking. In checked Astra, each
concrete marker combination specializes to a nominal record with exactly its
real fields: the marker consumes **no native storage or argument lane**.
The checked native compiler and checked VM reject incompatible markers
before execution; Rust rejects the call at compile time. Ordinary VM keeps
the nominal record name and checks annotated bindings, record fields, direct assignments,
casts, and function boundaries at runtime; it is not the full static checker.

The portable Astra subset currently supports:

- `struct Name<T> { phantom T; value: int }` and multiple declared tags
  (`phantom T, U`), one to eight actual scalar `int`, `bool`, or `string` fields.
- Explicit constructor arguments `Name::<Tag> { ... }` and direct annotation
  `Name<Tag>`; every generic parameter must be marked exactly once.
- Concrete tags declared as structs/enums, including empty structs used
  solely for marking types; primitive tags `int`/`i64`, `bool`, `string`,
  and `void`. Empty tag structs are type-only in Astra.
- Up to four parameters and 256 distinct concrete phantom record types
  per program. Ordinary scalar ADT limits still apply.

The full Rust generic/variance/auto-trait/lifetime model, general generic
records and classes, all-marker records with no real fields, containers or
references of phantom records, and reflection/FFI ABI guarantees are
outside this portable subset. A bare constructor must not guess a tag;
provide the explicit arguments. The marker does not itself validate units
or values (use a constructor/check for that).

Run the same [typed IDs and units example](../../examples/mikasa/phantom_native.mika) via:

```sh
mikasa run examples/mikasa/phantom_native.mika
mikasa run --backend vm examples/mikasa/phantom_native.mika
mikasa run --backend rust examples/mikasa/phantom_native.mika
```

## Choose the right type

Prefer `int` for ordinary counters and indices within its range, `f64` for general computation, `f32` for memory-efficient numeric data when precision suffices, `bool` for flags, `string` for text, and `Option`/`Result` rather than sentinel values. Use explicit types for library boundaries and `auto` for obvious local calculations. Test the target backend with `mikasa check --backend native` and a real run.

[Type representations (repr)](repr.md).

## Bits

| Operator | On `int` | On `bool` |
| --- | --- | --- |
| `&` `\|` `^` | bit by bit | both, either, only one; both sides always run |
| `<<` `>>` | shift; `>>` keeps the sign | not allowed |

Each has an assignment: `&=`, `|=`, `^=`, `<<=`, `>>=`. They bind as in Rust: `*`, then `+`, then the shifts, then `&`, `^`, `|`, then the comparisons. A shift amount outside 0 to 63 stops the program in the VM, the JIT and AOT. [Example](../../examples/native/bits.mika).
