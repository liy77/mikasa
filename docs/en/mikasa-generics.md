# Generic functions in Mikasa and Astra

[Português (Brasil)](../pt-br/mikasa-generics.md)

A function can declare type parameters before its signature:

```mikasa
func<T, U> T first(value: T, _ignored: U) {
    return value
}

func main() {
    println(first::<int, bool>(42, true))
}
```

In Astra, a static call must list its types in `::<...>`. The compiler creates and reuses one specialized function per type combination. Before native or JIT emission, each specialization undergoes normal signature, ownership, refinement, and effect checks. A function can call another generic function or itself with the same type arguments. The VM checks arguments at call time. An `.ast` file stores specialized functions and needs no source code to run them.

The shared subset uses `int`/`i64`, `bool`, `string`, and `void`. The Rust transpiler maps `string` to `String`; choose `&str` to pass a string literal without allocation in the example above. Astra text values in the scalar subset are immutable.

Astra permits up to four type parameters per function and 256 combinations per program. AOT/JIT check types and `Pure<T>`/`IO<T>` effects per specialization; an unused generic declaration emits no machine code. Unsafe blocks are rejected even in unused declarations. The `#[needs]` analysis rejects generic calls it cannot yet verify. This subset has no generic type inference, traits, generic bounds, or const or lifetime parameters. General generic structs remain unsupported; the separate [phantom-record subset](types.md#phantom-types-compile-time-identity-without-a-marker-field) uses concrete type-only tags.

Try [generics.mika](../../examples/mikasa/generics.mika):

```sh
astra run examples/mikasa/generics.mika
astra build --native examples/mikasa/generics.mika -o ./generics
astra jit examples/mikasa/generics.mika
mikasa build --backend rust examples/mikasa/generics.mika
```

## Generic aliases and vectors

An alias names the same type without copying or converting:

```mikasa
type Buffer<T> = Vec<T>
type Word<T> = T
type Entry<T> = (T, bool)
type Table<T> = Vec<Entry<T>>
```

Astra resolves aliases before checking ownership. The concrete type determines the available operations: `Buffer<int>` supports the operations of `Vec<int>`, and `Table<int>` corresponds to the checked backend's local vector of pairs. An alias introduces no new heap representation. Cyclic declarations or incorrect arity produce an error.

Generic calls accept `Vec<int>`, `Vec<bool>`, `Vec<Vec<int>>`, `Vec<Vec<bool>>`, or a vector of pairs such as `Vec<(int, bool)>`, including through transparent aliases. Depth and element types are part of the specialization: a vector of integers cannot become a vector of vectors. When a checked-backend specialization takes or returns a vector, it moves through the same ABI as a concrete vector. A moved variable cannot be read afterward. Without `--owned`, the VM checks existing elements on entry to and exit from specialized calls but retains its dynamic ownership rules. An empty vector has no elements to check in this mode; use `--owned` to check its declared type and moves as in AOT/JIT.

See [generic_pair_vectors.mika](../../examples/mikasa/generic_pair_vectors.mika) for all four combinations, including `relay::<Table<T>>` inside another generic function.

See the runnable [generic_aliases.mika](../../examples/mikasa/generic_aliases.mika) example. General inference, traits and arbitrary generic structs remain outside the shared subset; [phantom records](types.md#phantom-types-compile-time-identity-without-a-marker-field) are a special nominal subset. A transparent alias is not a new nominal type.

## Generic classes

`class Pair<A, B>` becomes one ordinary class per combination of type arguments in Astra. The arguments come from an annotation (`pair: Pair<int, string>`), from `Pair::new::<int, string>(...)` or from the constructor's arguments. They may be `int`, `bool`, `string`, `float` or a record. Declare the methods inside the class body and use the instance as a direct type or a reference to one. Each instance goes through the same checks as a hand-written class. See [generic-class.mika](../../examples/mikasa/generic-class.mika).
