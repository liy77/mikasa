# Portable comparison and checked arithmetic

[Português (Brasil)](../pt-br/stdlib-numeric.md)
`cmp` and `num` are bundled Mikasa source libraries. Import the functions
by name (rather than glob or alias). They operate on the language's signed
64-bit `int`, use no operating-system resources, and do not need an
external Cargo dependency. Import a project-local copy by explicit file path
for a checked ownership source package or native source lock.

```mika
import { min, max, compare, clamp } from @cmp
import { checked_add, checked_pow, saturating_mul } from @num

func main() {
    println(min(10, 4))
    println(compare(4, 10))
    println(clamp(30, 1, 20).unwrap())
    println(checked_add(20, 22).unwrap())
    println(checked_pow(2, 10).unwrap())
    println(saturating_mul(9223372036854775807, 2))
}
```

## cmp

| Function | Return |
| --- | --- |
| `min(a, b)`, `max(a, b)` | `int` |
| `compare(a, b)` | `int`: -1 (less), 0 (equal), +1 (greater) |
| `clamp(value, lower, upper)` | `Result<int,int>`: Err(1) if bounds are inverted |

## num

| Function | Return |
| --- | --- |
| `checked_add(a,b)`, `checked_sub(a,b)`, `checked_mul(a,b)` | `Result<int,int>` |
| `checked_div(a,b)`, `checked_rem(a,b)` | `Result<int,int>` |
| `checked_neg(value)`, `checked_abs(value)` | `Result<int,int>` |
| `checked_pow(base, exponent)` | `Result<int,int>` |
| `saturating_add(a,b)`, `saturating_sub(a,b)`, `saturating_mul(a,b)` | `int` |
| `saturating_neg(value)`, `saturating_abs(value)` | `int` |

Error codes: `1` for signed overflow, `2` for division or remainder by
zero, and `3` for exponents outside 0 through 4,294,967,295. Division
truncates towards zero. Remainder follows signed integer remainder. In
particular MIN / -1 and MIN % -1 return Err(1); the checked operations
never intentionally overflow or divide by zero. Saturation returns the
nearest representable bound.

Rust's checked integer methods generally return Option; Mikasa returns a
typed Result to retain the error reason and support the checked scalar
Result lowering. The APIs are specifically for signed integers, not Rust's
generic Ord traits or all primitive widths. For the direct native subset,
use an explicit match on Ok/Err instead of assuming the full VM method API.
See [the shared executable example](../../examples/mikasa/portable-math.mika).

These modules require no io, filesystem, network or process capability. The
current scalar capability verifier can nevertheless reject a call whose
signature includes Result or another unsupported non-scalar type; this is
not a claim that every checked annotation is accepted.

## Direct native floating-point scalars

Astra's direct x86-64 AOT backend transports IEEE-754 bits in its private
one-word ABI and emits SSE2 binary32/binary64 operations. Use explicit
`f32` or `float32` for single precision, `f64` or `float` for double precision.
Unsuffixed decimal literals default to f64, and a literal in a typed f32
binding, argument, return, or right-hand operand rounds to binary32.
Convert existing values explicitly with `as f32`, `as f64` or `as int`.
Floating-point division by zero follows IEEE semantics rather than the
checked integer division trap. Arithmetic (+, -, *, / and truncating %),
ordered/equality comparisons, unary minus and compound assignment are
native. Comparisons with NaN follow IEEE unordered rules, including in
conditional branches.

Methods available without imports: `abs()`, `sqrt()`, `recip()`,
`floor()`, `ceil()`, `round()`, `trunc()`, `is_finite()`, `is_infinite()`,
`is_nan()`. Round uses ties away from zero.
The native x87 math subset also supports `sin()`, `cos()`, `atan()`,
`log2()`, `ln()`, `log10()`, `exp2()` and `exp()`. Their approximate
results are computed in extended precision and rounded to the requested
width (not guaranteed bit-identical to Rust/libm). Sin/cos arguments are
radians; finite |x| > 65,536 traps with an explicit range diagnostic,
rather than relying on inaccurate large-angle range reduction. Nonfinite
trig arguments yield NaN. Logarithms of zero yield negative infinity and
negative inputs produce NaN; exponential overflow/underflow yields positive
infinity/zero.

Float-to-int casts truncate and saturate (NaN maps to zero). Direct native
output uses exact finite decimal rendering, not Rust's shortest-roundtrip
format; it preserves negative zero and prints NaN and infinities explicitly.

```mika
func f32 half(value:f32) { return value / 2.0 }
func main() {
    println(half(1.5))
    println(2.0.sqrt())
    println((1.0 / 0.0).is_infinite())
}
```

Build the [native example](../../examples/native/float.mika) with `astra native`
or `mikasa vm build --native`. No host formatter or math runtime is required.
This is scalar support, not yet general float vectors, typed JSON float
retrieval, unbounded trigonometric reduction or additional functions such as powf, or generic
floating-point contracts and invariants. The optional JIT and VM retain
their existing f64-based float lane; f32 precision is specifically provided
by the standalone AOT path.

## Expanded integer operators

`@num` includes `wrapping_add`, `wrapping_sub`, `wrapping_neg`,
`wrapping_mul` with signed two's-complement 64-bit wrapping; no unchecked
overflow is required. `checked_div_euclid` and `checked_rem_euclid` use
nonnegative remainders, rejecting zero divisor (2) and MIN/-1 (1).
`@bits` provides `leading_zeros`, `trailing_zeros` (64 for zero),
`rotate_left`, `rotate_right` (distances modulo 64, including negative
distances) and `swap_bytes`. `@cmp` adds `in_range` (inclusive;
inverted intervals return false), `compare_bool`. `@convert` adds
`try_i64`, `try_nonnegative_int`, `try_nonzero_int`, keeping the signed
int representation. `@primitive` adds `int_is_zero`, `int_is_odd`,
`int_bytes`, `bool_and`, `bool_or`.

```mika
import { wrapping_add } from @num
import { rotate_right } from @bits
func main() {
    println(wrapping_add(9223372036854775807,1))
    println(rotate_right(1,1))
}
```

Expected output: `-9223372036854775808` twice. See the
[conformance example](../../examples/mikasa/portable-text-numeric-expanded.mika).
