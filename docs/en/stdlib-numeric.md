# Portable comparison and checked arithmetic

[Português (Brasil)](../pt-br/stdlib-numeric.md)
`cmp` and `num` are bundled Mikasa source libraries. Import the functions
by name (rather than glob or alias). They operate on the language's signed
64-bit `int`, use no operating-system resources, and do not need an
external Cargo dependency. Import a project-local copy by explicit file path
for a checked ownership source package or native source lock.

```mika
import { min, max, compare, clamp } from cmp
import { checked_add, checked_pow, saturating_mul } from num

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
