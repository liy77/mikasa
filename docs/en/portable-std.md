# Portable array, vector, optional, result, default and operator helpers

[Português (Brasil)](../pt-br/portable-std.md).

These six named-import libraries are implemented in Mikasa itself. They
need no host-service broker, external code or OS APIs. They use the checked
standalone scalar/vector/ADT profile, the VM, the ownership-checked VM,
and generated Rust. Precise mode instead imports the actual `std::array`,
`std::vec`, `std::option`, `std::result`, `std::default`, `std::ops`
Rust modules; the ordinary helpers are not blanket implementations of
Rust's const generics, arbitrary traits, allocation or iterator APIs.

## Quick start — read without boilerplate

```mika
import { Array } from @array
import { IntVec } from @vec
func main() {
    values = Array::repeat(7,3)
    println(IntVec::get_or(&values,2,0))
}
```

This prints 7. Array::repeat and Array::repeat_bool enforce length
0–65,536 before allocation; invalid length terminates the checked execution.
Use array_repeat_int for recoverable errors. IntVec::get_or,
first_or and last_or use explicit caller defaults on missing values.
BoolVec::get_or, any, all, count_true cover boolean vectors.
The classes are ordinary Mikasa source, usable via VM, owned VM,
generated Rust and standalone native AOT. They do not alter Precise Rust's
standard library.

## @array — fixed-length operations

The portable representation is a `Vec<int>` or `Vec<bool>` with an
explicit length. A Rust-style fixed `[T; N]` crossing function boundaries
is not supported in the checked standalone profile.

- `array_repeat_int(value, length) -> Result<Vec<int>,int>`: create exactly
  length copies.
- `array_copy_exact_ints(&values, length)`: verify the input length and
  copy it.
- `array_swap_ints(values, a, b)` and
  `array_replace_int(values, index, value)`: consume and update the vector
  without changing length. Both check bounds before indexing.
- `array_repeat_bool(value, length) -> Vec<bool>`: exact bool shape, using
  a declared precondition of 0–65,536 elements. Invalid length aborts the
  checked execution before allocation; it cannot be returned as
  `Result<Vec<bool>,int>` in this profile.

## @vec — checked vector helpers

- `vec_get_int(&values,index) -> Result<int,int>` and
  `vec_get_bool(&values,index) -> Result<bool,int>`: signed indexes reject
  negative or oversized values before indexing.
- `vec_concat_ints(&left,&right)`, `vec_insert_int(&values,index,value)`,
  `vec_remove_int(&values,index)`, `vec_resize_ints(&values,length,fill)`,
  `vec_take_ints(&values,length)`, `vec_drop_ints(&values,length)` produce
  new vectors without mutating the input. Insert allows index == length.
  Take/drop require length within the input; resize permits growth.
- `vec_count_true(&values)`, `vec_any_true(&values)`,
  `vec_all_true(&values)` query a bool vector. All-true is true on empty
  input, any-true false.

Array and vector Result-producing operations use `Err(1)` for invalid
shape or index, `Err(2)` for output larger than 65,536 elements. This is
a library output limit, not a process-wide memory quota. Use `@collections`
for sorting, reversing and deduplication; `@slice` for borrowed
comparisons and range copies; `@iter` for integer search/min/max.

## @option and @result — checked typed alternatives

These return the language's actual variants. Use an immediate exhaustive
match at the call site.

```mika
import { option_get_int } from @option
import { result_require_range } from @result
func main() {
    values: Vec<int> = [4,5,6]
    match option_get_int(&values,1) {
        Some(v) => { println(v) }
        None => { println("missing") }
    }
    match result_require_range(5,0,10,42) {
        Ok(v) => { println(v) }
        Err(code) => { println(code) }
    }
}
```

- `option_int_if(condition,value)`, `option_nonzero_int(value)`,
  `option_get_int(&values,index)`, `option_first_int(&values)`,
  `option_last_int(&values)` return `Option<int>`. No result is represented
  by `None`.
- `result_int_if(condition,value,error)`, `result_bool_if(condition,value,error)`,
  `result_require_nonzero(value,error)`,
  `result_require_range(value,lower,upper,error)` return typed
  `Result<int,int>` or `Result<bool,int>`; failures preserve the caller's
  error code. Range bounds are inclusive; inverted bounds fail.

Ordinary checked AOT does not support generic ADT combinators accepting
arbitrary Option/Result parameters or closure-based maps, nor the
`Option<bool>` and `Result<Vec<bool>,int>` payloads here.
Do not use a fabricated bool sentinel for missing data.

## @default and @ops

- `default_int()` → 0; `default_bool()` → false;
  `default_vec_int()` / `default_vec_bool()` → fresh empty vectors. These
  are explicit helpers, not the Rust generic `Default` trait.
- `ops_floor_div(a,b)` rounds toward minus infinity.
  `ops_euclidean_rem(a,b)` returns the nonnegative remainder.
  Both reject zero divisors and i64.min / -1.
- `ops_checked_shift_left(value,count)` multiplies by 2 to the requested
  exponent only when representable; unlike Rust's checked shift, it
  checks arithmetic overflow, not only shift width.
  `ops_arithmetic_shift_right(value,count)` sign-extends with floor
  division. Both accept counts 0–63.
  Operator helpers return `Result<int,int>` with error 1 for overflow,
  2 for zero divisor/invalid count. Other checked scalar arithmetic
  already lives in `@num`; single-bit operations in `@bits`.

[Complete executable witness](../../examples/mikasa/portable-std.mika).

```sh
mikasa vm run examples/mikasa/portable-std.mika
mikasa vm build examples/mikasa/portable-std.mika --native -o portable-std
./portable-std
```

The executable is actual standalone machine code, not a service launcher.

## @fmt, @primitive, @error and @panic

These ordinary helpers are also pure Mikasa, not the original Rust traits.

### Native formatting with @fmt

`@fmt` produces owned UTF-8 byte vectors (`Vec<int>`) without Cargo or a host broker.
Use `@text_data` to decode them for textual output:

```mika
import { Fmt } from @fmt
import { utf8_from_bytes } from @text_data

func main() {
    bytes = Fmt::grouped(1234567)
    println(utf8_from_bytes(bytes).unwrap())
}
```

Output: `1,234,567`. Run with `mikasa run main.mika` or build with
`mikasa build main.mika -o report` (choose `report.exe` on Windows).
The result is standalone machine code, not a Rust-generated program.

| Need | API |
| --- | --- |
| Short common forms | `Fmt::integer`, `Fmt::boolean`, `Fmt::hex`, `Fmt::binary`, `Fmt::octal`, `Fmt::grouped`, `Fmt::decimal` (two fractional digits) |
| Custom integer | `fmt_int_options_bytes(value,radix,upper,prefix,sign,group,separator,min_digits)`: radix 2–36, prefix only for 2/8/16, sign 0 negative only / 1 explicit plus / 2 space for nonnegative, group 0 off or 1–64, ASCII separator 32–126 when grouping, minimum digits 0–64 |
| Standalone integer helpers | Existing `fmt_int_bytes`, `fmt_int_radix_bytes`, `fmt_radix_valid`, `fmt_bool_bytes` plus `fmt_hex_bytes`, `fmt_binary_bytes`, `fmt_octal_bytes`, `fmt_grouped_bytes`; signed magnitude even for i64.MIN |
| Floating point | `fmt_float_fixed_bytes(value,precision)`, `fmt_float_scientific_bytes(value,precision,upper)`; 0–18 fractional digits, IEEE binary64 exact conversion with nearest-even decimal rounding, signed zero preserved, `inf`, `-inf`, `nan`; exponent sign and at least two digits |
| Padding | `fmt_align_bytes(text,width,fill,direction)` with 0 left/1 right/2 center (odd extra on right), or `fmt_pad_left_bytes`, `fmt_pad_right_bytes`, `fmt_center_bytes`; Unicode fill is scalar integer |
| Truncation | `fmt_truncate_bytes(text,maximum,ellipsis)`; never cuts a UTF-8 scalar, optional U+2026 counts toward maximum |
| Repetition and joining | `fmt_repeat_text_bytes(text,count)`; `fmt_join_ints_bytes(values,separator)` consumes an owned integer vector |
| Numeric tables | `fmt_table_row_bytes(&values,&widths,separator)`: right-aligned decimal fields, minimum widths, equal vector lengths, printable ASCII separator, no trailing separator |
| Diagnostics | `fmt_quote_bytes(text)`: quotes, backslash and ASCII controls escaped; preserves UTF-8; not a JSON serializer |

All advanced functions return `Result<Vec<int>,int>`. `Err(1)` means invalid
options/shape and `Err(2)` means the bounded output/input would exceed 65,536
bytes/items. Width/truncation counts Unicode scalars, **not grapheme clusters
or terminal cell widths**. Locale-specific numbers, shortest float formatting,
arbitrary formatting traits, general template interpolation, and monetary
decimal arithmetic are outside this API. Binary64 precision is the rounding
of the actual binary value, not the original decimal spelling. For example,
1.125 at two fractional digits is 1.12, and 1.375 is 1.38.

See the [readable showcase](../../examples/mikasa/fmt-showcase.mika) and
[boundary checks](../../examples/mikasa/fmt-extended.mika). The same byte
formatters use pure-source standalone AOT, hosted AOT when combined with
services, VM and checked-VM; the optional generated Rust backend uses the
same formatting algorithm and native bit conversion. No external renderer
or JSON service is used. Native support is still profile-specific; the
examples do not imply generic Rust formatting compatibility.

### Other scalar helpers

- `int_min()`, `int_max()`, `int_bits()`, `int_is_negative(value)`,
  `int_is_positive(value)`, `int_signum(value)`, `int_is_even(value)`,
  `bool_not(value)` and `bool_xor(a,b)` operate on the existing portable
  i64/bool types, not imported Rust primitive type aliases.
- `error_is_status(status)`, `error_from_status(status,value)`,
  `error_require(condition,code)` and `error_status_kind(status)` are
  explicit error-code helpers: zero status means success; any nonzero
  status becomes Err(status). Kind returns -1, 0 or 1 according to
  the status sign. No dynamic Error trait objects or source-chain inspection.
- `panic_assert(condition)` is a checked fatal assertion.
  `panic_now()` fails unconditionally. Both use runtime preconditions
  and terminate the checked execution on failure. Native AOT may report a
  generic checked arithmetic/contract trap; no successful continuation,
  catch_unwind or Rust unwinding guarantee is promised.

[Scalar witness](../../examples/mikasa/portable-scalar.mika). Precise's
reserved imports still resolve to actual Rust std modules. Compiler/runtime
facilities such as arbitrary formatting traits, Any/reflection, Pin,
marker traits, optimizer hints and backtraces are not implied.

### Typed formatting, byte sizes and diagnostic contexts

For portable integer template formatting, `Fmt::template("jobs: {}", [42])`
returns checked UTF-8 bytes. `{}` consumes one integer, `{{` and `}}` emit
literal braces. Every supplied value must be consumed; malformed braces or
incorrect arity return error 1. More than 65,536 output bytes returns error 2,
without partial output. `Fmt::byte_size(1536,true)` returns `1.5 KiB`; false uses
decimal units (`kB`, `MB`, etc.). Nonnegative values through i64::MAX are rounded
to one decimal using exact integer arithmetic, promoting across unit boundaries.
The low-level alternatives are `fmt_template_ints_bytes` and
`fmt_byte_size_bytes`. `Fmt::fixed`, `scientific`, `align`, `truncate` and
`quote` expose the existing checked operations through the typed class.

`ErrorInfo::new(code,domain,detail)` keeps application-defined numeric status,
domain and detail. Check `is_error()`, `is_success()`, `kind()` or
`matches(domain,code)`. `error_first(primary,cleanup)` preserves the first
nonzero status; `error_require_int(condition,value,code)` returns an explicit
Result. Dynamic message fields are not claimed for standalone records yet.
`panic_assert_message` and `panic_with_message` write a caller's diagnostic to
stderr before checked fatal termination; `panic_assert_eq_int` and
`panic_assert_ne_int` enforce integer comparisons. No unwind or catch emulation.

See the [complete conformance example](../../examples/mikasa/fmt-errors-native.mika)
for matching Native AOT and VM outputs and boundary examples.
