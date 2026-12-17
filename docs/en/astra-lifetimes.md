# Input lifetimes in Astra

[Português (Brasil)](../pt-br/astra-lifetimes.md)

Declare a lifetime in the function header and use its name in parameter references. The call does not repeat the name: local borrows determine it.

```mikasa
func<'a> int read(value: &'a int) {
    return *value
}

func<'a> increment(value: &'a mut int) {
    *value += 1
}

func main() {
    mut value = 41
    increment(&mut value)
    println(read(&value))
}
```

The compiler checks that the lifetime is declared in the header and used in a parameter. AOT, JIT, and the checked VM then apply their existing local borrowing rules: naming a lifetime does not allow an exclusive borrow to overlap another borrow of the same owner. A [slice projection](astra-slices.md) can return a window into its sole input vector without transferring ownership.

This subset accepts input lifetimes on scalar references (`int`, `bool`) and shared borrows of supported scalar vectors. They can be combined with type parameters in the order `func<'a, T>`. Other reference returns, lifetimes in fields or type aliases, relations such as `'a: 'b`, `'static`, `'_`, and mutable vector parameters with explicit lifetimes are outside this subset.

The transpiler preserves the lifetime in the Rust signature. For checked execution in Astra, use `astra run --owned`, `astra jit`, or compile with `astra build --native`. See [named_lifetimes.mika](../../examples/mikasa/named_lifetimes.mika).
