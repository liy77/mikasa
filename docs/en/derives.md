# Explicit trait derives (Rust backend)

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

The checked Astra native AOT compiler (and its JIT source path) supports a
narrow concrete subset: a single #[derive(Default)] on a non-generic named
struct with int and bool fields. The compiler synthesizes a normal static
Type::default() method with zero and false defaults, then runs regular
native record and ownership verification. Other attributes in the same
declaration, custom default implementations, generic/enum/class derives, and
unsupported field types are rejected. There is no Rust runtime or foreign call.

Example:

```mika
#[derive(Default)]
struct Settings { retries: int, enabled: bool }
func main() {
    settings = Settings::default()
    println(settings.retries)
    println(settings.enabled)
}
```

The native result is 0 followed by false. Ordinary Astra VM and VM-owned
source admission still reject explicit derives; other traits use the Rust
backend. Invariant structs do not accept derives.
