# Explicit trait derives

[Português (Brasil)](../pt-br/derives.md)
Mikasa supports explicitly requesting Rust trait implementations on a struct,
class or enum with `#[derive(Trait, ...)]`. The Rust backend generates the real
trait implementations and checks the field types. For example:

```mika
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Key { value: int }

func main() {
    key = Key::default()
    copied = key.clone()
    println(copied.value)
}
```

This prints `0`. Explicit derives replace the automatic structural derives
that the transpiler otherwise chooses; list every implementation you need.
Derives can be split into multiple attributes and may appear before visibility
and `codable` modifiers. Generic structs and enums derive conditional Rust
trait implementations according to the requirements of their payloads.

| Trait | Behavior |
|---|---|
| `Debug` | Rust debug formatting |
| `Clone` / `Copy` | explicit clone / implicit copy; fields must qualify |
| `PartialEq` / `Eq` | fieldwise equality / total equality |
| `PartialOrd` / `Ord` | fieldwise and variant ordering |
| `Hash` | hashing compatible with equality |
| `Default` | default value of each field |

For an enum, mark a unit variant with `#[default]` to derive `Default`.
For example:

```mika
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Direction {
    #[default] North,
    South,
}
```

Traits with prerequisites must be requested together (e.g. `Copy` needs
`Clone`; `Ord` needs `PartialOrd` and `Eq`). A struct containing
`string` cannot derive `Copy`; a struct containing a float cannot derive
`Eq` or `Ord`. These are real Rust compiler errors, not ignored requests.
Qualified custom derive paths pass through; their macros and dependencies
must be available to the Rust build.

For named `codable struct` and `codable class` declarations, Mikasa adds the
required Serde `Serialize` and `Deserialize` implementations only when absent
from the explicit derive list, avoiding duplicate implementations.

## Backend support

The Rust transpiler supports the derives above. Rust compilation verifies trait
bounds; Mikasa check recognizes derive declarations and rejects malformed or
misplaced attributes.

The checked Mikasa Native (AOT) compiler supports explicit derives on a
non-generic named struct with int/bool fields and nested scalar records
declared and explicitly derived in the same source file. Every requested
trait is verified on the fields, including its prerequisite traits, even
if no derived operation is called. Multiple derive attributes are allowed;
duplicate traits, non-derive stacked attributes and conflicting user
implementations are rejected.

| Derived trait | Native operation |
|---|---|
| Default | Type::default() recursively constructs zero/false defaults |
| Clone | value.clone() makes a scalar-record value copy |
| Copy | verified value-copy marker and explicit native value.copy() |
| PartialEq / Eq | value == other, value != other, .eq(other), .ne(other) |
| PartialOrd | <, <=, >, >=, or .partial_cmp(other) returning -1/0/1 |
| Ord | .cmp(other) returning -1/0/1, in declaration field order |
| Hash | .hash() returns deterministic FNV-1a-32 as a nonnegative int |
| Debug | dbg(value) writes the fields to stderr and returns a copy; .debug() writes a line |

Hash feeds each int/bool scalar lane (including nested fields) as eight
little-endian two's-complement bytes, with bool encoded as 0 or 1. Hashing
is non-cryptographic; collisions are possible. Equal values have identical
hashes; the native fingerprint is not Rust's configurable Hasher protocol.
Ordering is signed integers, false before true, and lexicographic in
declaration order. Scalar record assignments already copy by value in
Astra's native representation; the Copy derive explicitly validates the
same field/Clone prerequisites, not Rust's generic move/trait machinery.

Example (standalone AOT):

```mika
#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Key { index: int, active: bool }

func main() {
    first = Key::default()
    mut second = first.clone()
    second.index = 42
    second.active = true
    println(first.index, second.index)
    println(first < second, first != second)
    println(first.cmp(second))
    println(second.hash())
    captured = dbg(second)
    println(captured.active)
}
```

The native executable has real checked scalar operations and output, not
Rust-transpiled code or host callbacks. Bind a returned record before using it
in expressions that require a record argument. Ordinary VM and checked owned
VM source admission reject explicit derives. Generic structs, classes, enums,
float/string/heap fields, arbitrary trait bounds, custom derive paths, and
invariant structs are not implemented in this native scope. The feature-enabled
JIT uses the same checked source lowering; the full Rust trait interface,
including formatter/hasher objects, remains separate.
