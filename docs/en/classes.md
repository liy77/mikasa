# Classes in Mikasa

[Português (Brasil)](../pt-br/classes.md) · [Language documentation](README.md) · [Website](https://liy77.github.io/mikasa/docs/classes/)

Classes group fields, construction and methods. The common concrete-class subset works in the Rust transpiler and Astra VM, checked VM, JIT and native AOT. Rust-only generic classes and advanced property features have separate backend limits.

## Inheritance, interfaces and overrides

```mika
interface Readable {
    int value();
}

class Base {
    count: int
    Base(initial: int) { self.count = initial }
    virtual int value() { return self.count }
    final int base_only() { return self.count + 1 }
}

class Child extends Base implements Readable {
    extra: int
    Child(initial: int, bonus: int) {
        super(initial)
        self.extra = bonus
    }
    override int value() { return super.value() + self.extra }
}

func main() {
    child = Child::new(40,2)
    println(child.value())     // 42
    println(child.base_only())  // 41
}
```

- `extends Base` inherits fields, methods, and construction from one base class; inherited fields may not be redeclared. A class may implement multiple interfaces with `implements A, B`. Interfaces may inherit interfaces with `extends A, B`.
- Interface declarations use typed instance method signatures terminated by semicolons. All required methods must have matching argument/return types and receiver mutability. Missing contracts, cycles, unknown bases and incompatible overrides are rejected before execution.
- An inherited instance method may be replaced using `override` with its matching signature. `virtual` marks an overridable method; instance methods are overridable by default. `final` prevents overriding a method or extending a class. Static methods are not overridden.
- `super(...)` must be first in a derived constructor if the base has a constructor. The actual base constructor runs once and its fields are inherited. `super.method(...)` calls the non-mutating base implementation. With no derived constructor, an ordinary base constructor is inherited. The checked inherited constructor currently defaults new `int`/`bool` fields only.
- `abstract class` can declare abstract method signatures. Concrete descendants must implement them; an abstract class cannot be directly instantiated.

The common source checker resolves and lowers the hierarchy before execution, using the concrete receiver's override in the Rust transpiler, VM, checked VM, JIT and standalone PE/ELF AOT. These are **value classes** with static concrete receiver dispatch, not implicit upcasting, runtime trait-object dispatch, or garbage collection. Inheritance declarations and their interfaces must be in the same source file; generic inheritance, mutating `super.method` calls and generic interface-object storage are not implemented yet. AOT uses its existing supported record/return layouts.

Run the [complete fixture](../../examples/mikasa/inheritance.mika) with `mikasa run --backend rust`, `astra run`, `astra run --owned`, `astra jit` or build it with `astra native` and run the resulting executable.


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

To run, create a project with `mikasa init`, save this example as `main.mika`, and use `mikasa run --backend rust main.mika` with Cargo on your PATH. It prints `42` and then `0`. The [complete example](../../examples/mikasa/classes.mika) is also in the repository.

For observed properties, see the [separate `will_set`/`did_set` example](../../examples/mikasa/observers.mika). For Rust source and dependency integration, see [the Cargo bridge](astra-cargo-bridge.md).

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
