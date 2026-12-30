# Generic functions in Mikasa and Astra

A function can declare type parameters before its signature:

```mikasa
func<T, U> T first(value: T, _ignored: U) {
    return value
}

func main() {
    println(first::<int, bool>(42, true))
}
```

In Astra, a static call must list its types in `::<...>`. The compiler creates and reuses a specialized function for each type combination. Before native or JIT emission, that function goes through normal signature, ownership, refinement, and effect checks. A function can call another generic function, or itself with the same type arguments. The VM checks arguments at the point of the call, and an `.ast` file stores the specialized functions without requiring their original source at runtime.

The shared subset uses `int`/`i64`, `bool`, `string`, and `void`. In the Rust transpiler, `string` maps to `String`; use `&str` to pass a string literal without allocation in the example above. In Astra, text values are immutable in the scalar subset.

Astra supports up to four type parameters per function and 256 combinations per program. AOT and JIT check types and `Pure<T>`/`IO<T>` effects per specialization; an unused generic declaration generates no machine code. Unsafe blocks are rejected even in unused declarations. The `#[needs]` analysis rejects generic calls it cannot verify. This subset does not support generic inference, traits, bounds, const parameters, or lifetime parameters. General generic structs remain unsupported; the separate [phantom-record subset](types.md#phantom-types-compile-time-identity-without-a-marker-field) uses concrete type-only tags.

Try [generics.mika](../examples/mikasa/generics.mika):

```sh
astra run examples/mikasa/generics.mika
astra build --native examples/mikasa/generics.mika -o ./generics
astra jit examples/mikasa/generics.mika
mikasa build --backend rust examples/mikasa/generics.mika
```

## Generic aliases and vectors

An alias gives the same type another name, without a copy or conversion:

```mikasa
type Buffer<T> = Vec<T>
type Word<T> = T
type Entry<T> = (T, bool)
type Table<T> = Vec<Entry<T>>
```

Astra resolves these aliases before checking ownership. The concrete type determines which operations are available: `Buffer<int>` has the operations of `Vec<int>`, and `Table<int>` is the local vector of pairs supported by the checked backend. An alias does not add a new heap representation. Cyclic declarations and declarations with the wrong arity are rejected.

A generic call can use `Vec<int>`, `Vec<bool>`, `Vec<Vec<int>>`, `Vec<Vec<bool>>`, or a pair vector such as `Vec<(int, bool)>`, including under a transparent alias. Depth and element types are part of the specialization: a vector of integers does not become a vector of vectors. When a specialization takes or returns a vector in the checked backend, ownership moves through the same ABI as for a concrete vector. A moved variable cannot be read afterwards. The VM without `--owned` checks the existing elements at the entry and exit of specialized calls, while retaining its dynamic ownership rules. An empty vector has no elements to check in that mode; use `--owned` to check its declared type and moves, as AOT and JIT do.

See [generic_pair_vectors.mika](../examples/mikasa/generic_pair_vectors.mika) for the four combinations, including `relay::<Table<T>>` inside another generic function.

See the runnable [generic_aliases.mika](../examples/mikasa/generic_aliases.mika) example. General inference, traits and arbitrary generic structs remain outside the shared subset; [phantom records](types.md#phantom-types-compile-time-identity-without-a-marker-field) are a special nominal subset. A transparent alias is not a new nominal type.

## Generic classes

`class Pair<A, B>` becomes one ordinary class per combination of type arguments in Astra. The arguments come from an annotation (`pair: Pair<int, string>`), from `Pair::new::<int, string>(...)` or from the constructor's arguments. They may be `int`, `bool`, `string`, `float` or a record. Declare the methods inside the class body and use the instance as a direct type or a reference to one. Each instance goes through the same checks as a hand-written class. See [generic-class.mika](../examples/mikasa/generic-class.mika).
