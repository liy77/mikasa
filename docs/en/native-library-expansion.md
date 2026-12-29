# Native standard library expansion

[Português (Brasil)](../pt-br/native-library-expansion.md)
These modules are actual bundled Mikasa source, not imported host Rust
crates. They run using the language's signed int, bool, checked Result,
owned Vec<int>, and shared vector borrows. Named imports work through the
Astra loader. They do not require Cargo or a Rust runtime to execute in a
standalone AOT executable. These are concrete subsets of Rust concepts, not
generic trait or iterator compatibility.

```mika
import { count_ones, test_bit } from @bits
import { sort_unstable_ints, lower_bound_ints } from @collections
import { position } from @iter
import { try_u8 } from @convert
import { starts_with_ints } from @slice

func main() {
    println(count_ones(-1))
    values = sort_unstable_ints([7, 1, 7, 4])
    println(lower_bound_ints(&values, 7))
    prefix: Vec<int> = [1, 4]
    println(starts_with_ints(&values, &prefix))
    match position(&values, 7) {
        Ok(index) => { println(index) },
        Err(code) => { println(code) }
    }
}
```

## Modules

| Module | Portable APIs |
| --- | --- |
| bits | count_ones, count_zeros, is_power_of_two, test_bit, set_bit, clear_bit, toggle_bit |
| collections | reverse_ints, sort_unstable_ints, lower_bound_ints, contains_sorted_ints, dedup_ints |
| iter | count, position, any_equal, all_equal, min_value, max_value |
| convert | try_i8, try_i16, try_i32, try_u8, try_u16, try_u32, bool_to_int, try_bool |
| slice | equal_ints, starts_with_ints, ends_with_ints, copy_range_ints |

bits works on the 64-bit two's-complement representation of int. Bit indices
are checked (0 through 63); invalid indices yield Err(1). The sign bit is
handled without signed overflow. convert checks ranges without changing the
native integer storage width, and accepts only 0/1 for try_bool.

collections consumes vectors for reverse, heapsort (O(n log n) time and O(1)
extra memory), and consecutive deduplication (new owned vector). lower_bound
and contains_sorted require a sorted ascending vector; lower_bound returns
the first equal position or a valid insertion index. iter reads borrowed
vectors; position returns Err(1) for no match, min/max Err(1) for empty input.
all_equal of an empty vector is true. slice compares borrowed vectors; range
copies allocate a fresh Vec and Err(1) for invalid half-open bounds.

Ordinary VM, bytecode, Rust transpiler and direct Mikasa Native support is
exercised by the CLI examples. JIT support follows the checked native subset;
use the optional feature and its tests, rather than inferring JIT from AOT.
Checked ownership/source locks require an explicit project-local source copy
of each embedded module. The code does not provide arbitrary borrowed slice
returns, user-defined iterators or synchronization.

Examples: [bits/collections/iter](../../examples/mikasa/native-collections-bits.mika)
and [convert/slice](../../examples/mikasa/native-convert-slice.mika).
