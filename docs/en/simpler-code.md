# Simpler code

[Português (Brasil)](../pt-br/simpler-code.md)

Mikasa keeps the parts of a program that carry meaning and leaves out ceremony that the compiler can fill in. The same idea shows up in C++ `auto`, in Blood's inference without named lifetime parameters, and in a bare Mikasa binding.

## Infer a type with `auto`

`auto` asks the compiler to take the type from the value, as C++ does.

```mika
func auto twice(x: int) {
    return x + x
}

func main() {
    auto n = 7
    println(twice(n))
}
```

This prints `14`. `auto n = 7` is an integer binding. `func auto twice` infers the return type from `return x + x`. On the Astra VM, a parameter may also be written `x: auto`. The Rust backend needs an explicit parameter type, because Rust function parameters are not inferred from the call.

A bare assignment still works: `n = 7` infers the type without writing `auto`. Use `auto` when you want the inference to be visible, the way C++ code does. Native AOT also infers `auto` from method calls, record fields, `byte_len()`, `byte_at()` and range loop variables.

## Borrow a named local without repeating `&`

When the parameter type is a reference, a named local can be passed directly. The signature supplies the borrow.

```mika
func mostrar(pontos: &int) {
    println(*pontos)
}

func somar(pontos: &mut int, extra: int) {
    *pontos += extra
}

func main() {
    mut saldo = 40
    mostrar(saldo)
    somar(saldo, 2)
    println(saldo)
}
```

This prints `40` and then `42`. `somar(saldo, 2)` writes the new value back to `saldo`. The explicit forms `mostrar(&saldo)` and `somar(&mut saldo, 2)` still work. See [ownership](astra-ownership.md).

## Omit a slice lifetime

A function that returns a range of one shared vector does not need a lifetime name. Astra ties the slice to that input.

```mika
func &[int] window(src: &Vec<int>, lo: usize, hi: usize) {
    return &src[lo..hi]
}

func main() {
    mut samples: Vec<int> = [10,20,30,40]
    part = window(samples, 1, 3)
    println(part[0])
    println(part.len())
}
```

This prints `20` and `2`. `window(samples, 1, 3)` borrows `samples` because the parameter is `&Vec<int>`. `astra run` evaluates the window. `astra run --owned`, the JIT, and the native compiler also keep the owner borrowed until the last use of the slice. See [optional lifetimes](astra-lifetimes.md) for explicit names, checked projection limits and the ordinary VM's copied-slice behavior.

## Other short forms

- Strings interpolate with `"${expression}"`.
- `guard` leaves early when a condition fails. `defer` runs cleanup when the scope ends. A returned value is computed before that cleanup.
- `mikasa test` runs named tests in the same file as the functions they check. See [tests](named-tests.md).

[Auto example](../../examples/mikasa/auto_bindings.mika).
