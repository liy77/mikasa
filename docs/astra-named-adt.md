# Checked scalar records and enums

Astra's checked VM, native compiler and JIT support non-generic records of
`int`/`bool` fields, plus enums whose variants are either nullary or carry one
`int` or `bool`. Named values can be passed to functions, copied into fresh
immutable locals, read by field, and matched. They cannot be returned, nested
in aggregates, mutated, or borrowed. The ABI is internal: records use a
separate scalar slot per field, and enums a tag and full-width payload slots.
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
