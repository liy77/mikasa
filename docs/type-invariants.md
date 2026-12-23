# Type invariants in Mikasa

[Português (Brasil)](pt-br/type-invariants.md)

A named, nongeneric struct may declare one or more `invariant { condition }` clauses. Each clause must be a pure boolean expression over its `i64` (or `int`), `f64` (or `float`), and `bool` fields. Calls, type aliases in fields, references, and other members are not supported in this first version. Clauses check the value at runtime; they are not formal proofs.

See `examples/mikasa/type_invariants.mika`. To construct the struct, use a local literal providing all fields, or write `Inventory::new(3, 5)` with values in declaration order. Fields remain available for reads, but no constructor or write may skip validation.

- A simple assignment to a field of an identifiable local variable (`inventory.quantity = 4`) checks the proposed value before writing it.
- `inventory.set_quantity(4)` performs an explicit checked update. This is the portable form for indirect access and bindings inferred from other calls. A false condition causes a runtime error.
- `inventory.try_set_quantity(4)` returns `false` and keeps the old value when the condition is false. If validation succeeds, the method applies the update and returns `true`. Type mismatches and arithmetic errors are not suppressed.

A clause sees all proposed fields, including unchanged ones. An update that needs to change two fields together should construct a new complete value first rather than making invalid intermediate updates. The names `new`, `set_<field>`, and `try_set_<field>` are generated and reserved on the struct. Deriving deserialization, `codable`, struct update syntax (`..`), compound assignment, and mutable field references are outside the portable contract. Fields of structs with invariants also cannot be captured by `old(object.field)` in this version; use an explicit scalar parameter to retain the old value. The guarantee applies to ordinary language code, not foreign code or explicitly unsafe operations.

The Mikasa transpiler and ordinary Astra VM enforce the same rule. Astra stores structs with invariants in the `.ast` v5 format and continues to read earlier formats. Astra Native, JIT, and `--owned` reject invariant clauses rather than ignoring them.
