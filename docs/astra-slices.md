# Shared slices in Astra

[Portuguese edition](pt-br/astra-slices.md)

`parte = &valores[inicio..fim]` borrows a range from a local `Vec<int>` or `Vec<bool>` owner without allocating a vector or copying elements. The start is inclusive and the end exclusive: `[2..2]` is empty. The bounds are evaluated once and checked at creation, even if the slice is never read. An index must be within the **slice**, not just the vector. Astra accepts integer indices; index variables in generated Rust must be compatible with `usize`.

Use `parte[i]`, `parte.len()`, or `parte.is_empty()`. The shared borrow prevents modifying, moving, or dropping the vector while the slice is still in use. After its last use, the vector can be modified again. Mutable slices, nested slices, and slices stored in fields or vectors are not supported.

A projection can return a slice of **one borrowed vector** and take bounds as integer parameters:

```mikasa
func<'a> &'a [int] meio(v: &'a Vec<int>, inicio: usize, fim: usize) {
    return &v[inicio..fim]
}
```

In this subset the body must consist of that single return, with integer literals or integer parameter names as bounds. Arguments are evaluated exactly once, left to right, even if a parameter occurs twice in the range. The slice must retain the vector's lifetime and element type. Use the result directly in a local declaration, such as `parte = meio(&valores, 1, 3)`. Astra verifies the origin in the body and inserts the projection at the call site. Access still uses the same owner and ordinary borrow and bounds checks. There is no general ABI for returned references.

The signature follows the same order as other Mikasa functions: `func<'a>`, return type `&'a [int]`, then the function name and parameters. To run the example, use `astra run --owned examples/mikasa/borrowed_slices.mika`. The ordinary VM is not the checked slice backend: its range implementation currently copies the subvector into runtime-managed storage. The no-copy and ownership guarantees apply to the checked profiles (owned VM, native AOT, optional JIT); the Rust backend generates real Rust slices. See [optional lifetimes](astra-lifetimes.md) for named and inferred return regions.

Example: [borrowed_slices.mika](../examples/mikasa/borrowed_slices.mika).

<a id="seleção-entre-dois-vetores"></a>

### Choose between two vectors

An unannotated function may choose a direct range of either input vector using a Boolean parameter:

```mikasa
func &[int] escolher(a: &Vec<int>, usar_a: bool, b: &Vec<int>, fim: usize) {
    if usar_a {
        return &a[0..fim]
    } else {
        return &b[0..1]
    }
}
```

The selected range is bounds-checked. Both owners stay borrowed until the last use of the slice, including the owner not selected; neither may be moved, mutated or dropped early. Arguments are evaluated once in call order and elements are not copied. This covers checked VM, AOT and JIT for this pattern, not arbitrary reference returns.
