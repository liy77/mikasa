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

The Rust transpiler supports the derives above. `mikasa check` recognizes
derive declarations and reports malformed or misplaced attributes; Rust
compilation checks trait bounds. Astra VM (including owned execution), native
AOT and JIT do not synthesize Rust trait implementations: selected source
containing an explicit derive is rejected with a backend diagnostic rather
than silently ignoring the attribute. Choose the Rust backend for these
features. Invariant structs do not accept derive attributes.
