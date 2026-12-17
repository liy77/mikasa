# Classes in Mikasa

[Português (Brasil)](../pt-br/classes.md) · [Language documentation](README.md) · [Website](https://liy77.github.io/mikasa/docs/classes/)

Use a class to group named fields, construction and methods. Mikasa emits a Rust `struct` and inherent `impl` blocks; it does not introduce inheritance, virtual dispatch, or a garbage collector. Run class programs through the Rust transpiler with Cargo. Astra's dynamic VM, checked VM, JIT and standalone native compiler do not offer equivalent class support; use supported `struct` declarations and plain functions for shared code.

## Fields, constructor and methods

```mika
class Counter {
    value: i32

    Counter(initial: i32) {
        self.value = initial
    }

    i32 get() {
        return self.value
    }

    void add(mut self, amount: i32) {
        self.value = self.value + amount
    }

    static Counter zero() {
        return Counter { value: 0 }
    }
}

func main() {
    mut counter = Counter::new(40)
    counter.add(2)
    println(counter.get())
    println(Counter::zero().get())
}
```

- A constructor has the class's name inside its declaration; call it with `Counter::new(...)`. Initialize each field in the constructor.
- `get()` receives a shared borrow by default. Writing `mut self` gives `add()` an exclusive borrow, so the caller's binding must be mutable.
- A `static` method has no receiver. Call it using the class name, as in `Counter::zero()`.
- Classes follow Rust's ownership rules after transpilation. A class containing a non-copyable value cannot be copied just because it is declared as a class.

To run, create a project with `mikasa init`, save this example as `main.mika`, and use `mikasa run main.mika` with Cargo on your PATH. It prints `42` and then `0`. The [complete example](../../examples/mikasa/classes.mika) is also in the repository.

For observed properties, see the [separate `willSet`/`didSet` example](../../examples/mikasa/observers.mika). For Rust source and dependency integration, see [the Cargo bridge](astra-cargo-bridge.md).

## Generic classes

Declare plain type parameters, as in `class Pair<A, B>`. The constructor infers the types from its arguments. The `replace` method accepts only the second field’s type without requiring the fields to implement `Copy` or `Clone`.

```mika
class Pair<A, B> {
    first: A
    second: B

    Pair(first: A, second: B) {
        self.first = first
        self.second = second
    }

    void replace(mut self, value: B) {
        self.second = value
    }
}

func main() {
    mut pair = Pair::new(7, "before".to_string())
    pair.replace("after".to_string())
    println(pair.second)
}
```

The output is `after`. Replacing the string with `false` is a type error. Trait bounds (such as `A: Clone`), const parameters and lifetimes are not supported in the header of a class with inline constructors and methods. See the [generic example](../../examples/mikasa/generic-class.mika).
