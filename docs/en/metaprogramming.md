# Compile-time metaprogramming

[Português (Brasil)](../pt-br/metaprogramming.md)

Mikasa evaluates metaprogramming forms in one frontend after declarative macro expansion and target selection, before VM, ownership-checked VM, JIT, native AOT or Rust code generation. No runtime calls, external interpreter or compiler plugin are needed.

## Named constants and assertions

```mika
comptime_const(BASE, 16)
comptime_const(CAPACITY, BASE * 4)
comptime_assert(CAPACITY >= 64, "capacity contract")

func main() {
    println(comptime(CAPACITY))
}
```

Output: 64. A compile-time constant is scoped to its own file, declared before use, immutable and referenced only inside comptime expressions, other constants or assertions. Names use uppercase ASCII letters, digits and underscores, starting with a letter. Duplicate names, forward references, runtime variables, incompatible scalar types and checked integer overflow are compile errors. A successful assertion and constant declaration are erased completely. A failed assertion stops compilation before executing main; the optional message is a compile-time string. Both forms are standalone file-scope declarations.

## Static record metadata

```mika
struct Profile { score: int, label: string, active: bool }

comptime_const(FIELD, ct_field_name("Profile", 1))
comptime_assert(ct_field_count("Profile") == 3, "layout changed")
comptime_assert(ct_field_type("Profile", "score") == "int")

func main() {
    println(comptime(FIELD)) // label
    println(comptime(ct_has_field("Profile", "active"))) // true
}
```

Metadata is taken from the actual parsed concrete, file-local struct declaration after macros and target configuration. No instance is needed. Fields are in declaration order (not the alphabetical ordering of runtime `@reflect`). The declared type spelling is normalized to Mikasa primitive/container names but is not an ABI layout, byte size, alias resolution or type specialization mechanism. Imported types, classes/inheritance, generic and invariant structs, ambiguous names and malformed declarations are outside this profile; introspecting them fails. Missing field names and out-of-range indexes are compile errors, except `ct_has_field`, which returns false for a missing field in an existing supported record.

| Intrinsic inside a compile-time form | Returns |
|---|---|
| `ct_type(value)` | `int`, `bool` or `str` of an evaluated scalar |
| `ct_len(text)` / `ct_bytes(text)` | Unicode scalar count / UTF-8 byte count |
| `ct_min(a,b)` / `ct_max(a,b)` | Integer minimum / maximum |
| `ct_field_count("Type")` | Number of direct fields |
| `ct_field_name("Type",index)` | Field name at zero-based declaration index |
| `ct_field_type("Type","field")` | Declared field type |
| `ct_has_field("Type","field")` | Whether a field exists |

## Macro composition and target selection

Declarative macros can emit real declarations, assertions and compile-time expressions, including record definitions inspected later. See [declarative macros](macros.md). Target-selection attributes work with constants and assertions, so incompatible variants are removed before evaluation:

```mika
#[config(windows)]
comptime_const(FLAVOR, "win")
#[config(not(windows))]
comptime_const(FLAVOR, "other")
func main() { println(comptime(FLAVOR)) }
```

Use `comptime(if condition { a } else { b })` for scalar conditional evaluation; both branches must have the same scalar type and only the selected branch executes during compilation. This does not perform arbitrary source execution, external file reads, network access, compile-time user callbacks, runtime reflection, or unrestricted code generation. Expressions are bounded to 4 KiB, 128 tokens and nesting depth 32; a file may declare up to 128 constants and 1024 forms. Metadata is limited to 128 concrete records, 256 fields per record and a 16 KiB declaration. Assertion messages are limited to 256 bytes. See the runnable [metaprogramming example](../../examples/native/metaprogramming.mika).

```sh
mikasa run examples/native/metaprogramming.mika
mikasa run --backend vm examples/native/metaprogramming.mika
mikasa check examples/native/metaprogramming.mika
```

`--backend rust` works from a Mikasa project with Cargo; optional JIT uses the same frontend. A freestanding native image has no metaprogramming runtime dependency.