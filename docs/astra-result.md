# Checked scalar Result

A function can return `Result<int, int>`, `Result<bool, int>`, or either
combination with `bool` as the error type. `int`/ `i64` keep their full
signed range. Write `return Ok(value)` or `return Err(reason)`.
`value = f(args)?;` evaluates the call once. On success it binds the
payload; on failure it returns the original error from this function.
The success types may differ, but the error types must match.
Nested lexical Drop resources and heap owners follow the ordinary return path.

See [the executable example](../examples/mikasa/result-propagation.mika).
Use `astra run --owned`, `astra native`, `astra jit` (with the JIT feature),
or transpile to Rust. This is the checked subset, not a change to the dynamic VM.

Results may also be held in fresh immutable local bindings and matched
with one unguarded `Ok(name)` and one `Err(name)` arm (or `_` for a payload).
Use match as a statement or function return. Use `?` as the initializer
of a local or as the sole payload of a returned constructor; bind an
intermediate value first for compound expressions. Result parameters,
nested results, heap payloads, and implicit error conversions are not
part of this subset. Checked code must not rename or shadow the built-in
type or its constructors.
