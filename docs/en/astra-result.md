# Checked Result

[Português (Brasil)](../pt-br/astra-result.md)

A function can return `Result<int, int>`, `Result<bool, int>`, or either
combination with `bool` as the error type. `int`/ `i64` keep their full
signed range. Write `return Ok(value)` or `return Err(reason)`.
`value = f(args)?;` evaluates the call once. On success it binds the
payload; on failure it returns the original error from this function.
The success types may differ, but the error types must match.
Nested lexical Drop resources and heap owners follow the ordinary return path.

See [the executable example](../../examples/mikasa/result-propagation.mika).
Use `astra run --owned`, `astra native`, `astra jit` (with the JIT feature),
or transpile to Rust. The dynamic VM also supports direct bindings like `v = f()?` in functions declared to return Result.

Results may also be held in fresh immutable local bindings and matched
with one unguarded `Ok(name)` and one `Err(name)` arm (or `_` for a payload).
Use match as a statement or function return. In a local initializer or
a returned constructor payload, `?` may appear inside arithmetic, comparison,
and boolean expressions: for example,
`return Ok(base() + read(a)? * read(b)?)`. Operands run left to right
and exactly once. An error skips all remaining operands and performs
ordinary lexical cleanup. With `&&` and `||`, a skipped operand makes no
call and cannot propagate an error. See [operand evaluation](../../examples/mikasa/result-operands.mika)
for an executable trace. Bind intermediate values explicitly for function
arguments. Implicit error conversions remain unsupported in checked code. Keep the built-in names for the type and its constructors.

## Nested results

Both branches accept another Result. Each level has its own tag. In `inner = order(n)?`, only the outer `Err` returns early. With `Ok(Err(-7))`, `inner` is still `Err(-7)`. Match each layer in turn. The error branch may also carry a result, as in `Result<int,Result<int,bool>>`. The checked parser allows 16 inner levels of angle brackets. An active vector still has one owner. An `FxObject` is a handle that remains valid only while its heap retains the object.

- [Distinguish two layers of Result](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.nested#effect-playground)
- [Return a heap object through nested Results](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.heap_result#effect-playground)

## Records and vectors

Both branches accept records, including nested fields as in `Result<Receipt,Rejection>`. The compiler preserves each field type. Use up to 65 scalar fields per branch and 32 record levels. Integers and booleans work in all checked modes. Dynamic strings require a native text backend. Recursive fields and vectors inside records are unsupported.

An integer vector may directly occupy either or both branches, as in `Result<Vec<int>,Vec<int>>`. The result owns the active vector. Extracting the vector with `match` or `?` transfers ownership. Use a fresh result for the next consumption.

Try the [Fx reservation example](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.record#effect-playground).

## Parameters, tests and values

An ordinary function can take a Result parameter when neither branch owns a vector, as in `func str show(r: Result<int,str>)`. The argument must have exactly that type: another Result, `Ok(value)` or `Err(reason)`. `is_ok()` and `is_err()` test a Result. A `match` whose arms produce the same scalar type can initialize a local or be a call argument. The [broader lowering of values](aot-stdlib-coverage.md#values-and-builtin-methods) also accepts vectors inside a Result, error text built at run time, and uses on the right side of `&&` or in a `while` condition. See [data_values.mika](../../examples/mikasa/data_values.mika).
