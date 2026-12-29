# Checked scalar records and enums

[Português (Brasil)](../pt-br/astra-named-adt.md)

Astra's checked VM, native compiler and JIT support non-generic records of
`int`/`bool`/`str` fields or other concrete records, plus enums whose variants are
nullary or carry one `int`, `bool`, `str`, or checked record. Named values can be passed to functions, returned, copied into locals, read by field, and matched. A `&mut` record parameter is written back to the caller. The ABI is internal: records use a separate scalar slot per leaf, and enums a tag and full-width payload slots.
These are not portable external or Rust ABI layouts.

```mika
struct Scene { id: int, visible: bool }
enum Event { Spawn(int), Sleep }

func int score(scene: Scene, event: Event) {
    if scene.visible {
        return match event {
            Event::Spawn(n) => scene.id + n,
            Event::Sleep => 0
        }
    }
    return 0
}

func main() {
    scene = Scene { id: 37, visible: true }
    println(score(scene, Event::Spawn(5)))
}
```

Use one qualified arm for every variant, with a fresh binding or `_` for
the entire payload. Guards and nested patterns aren't supported. Initializers
evaluate in source order. A record literal passed directly as a function
argument must list its fields in declaration order; bind it first to use a
different order. Use functions rather than top-level statements. These
restrictions apply to checked code, not the full Rust transpiler. Use
`astra check --owned main.mika` to validate before execution.

A record may contain another checked record, including one declared later.
Use a path such as `scene.bounds.near.x` from a local or parameter. A subrecord
like `scene.bounds.near` can initialize a record field, be bound to a fresh
immutable local, or be passed to a function expecting its exact declared
type. Matching field names and types alone do not make records interchangeable.
Nested literals retain source-order evaluation; the direct-call field-order
restriction applies at every depth. Layouts must be nonrecursive, at most
32 records deep and at most 65 scalar leaves wide. Enums, resources,
collections, and references are not supported as record fields. See
[`nested-records.mika`](../../examples/mikasa/nested-records.mika).

## Constants, `let` and `match`

These Rust spellings work on the VM, the JIT and AOT:

- `const NAME: T = value`, in any order and across files. The value goes where the name is used. A `static` takes a literal only. `static mut NAME: int = 0` is global state, also inside modules and beside records.
- `let x = e`, `let mut x = e`, `let (a, b) = e` and `let P = e else { return }`.
- `match` on numbers, booleans, text and tuples written in place, with `0..=9`, `10..`, `-1`, `a | b`, `name @ 0..=9`, guards, and `return`, `break` or `continue` as an arm.
- Enum variants with several values or named fields: `Shape::Rect { w, .. }`. In AOT each field pattern is a name or `_`, and the fields follow the rules of records above.

[Example](../../examples/native/rust_forms.mika).
