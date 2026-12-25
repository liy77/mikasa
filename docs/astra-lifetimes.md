# Optional lifetimes and borrowing in Mikasa

[Português (Brasil)](pt-br/astra-lifetimes.md)

You can usually omit lifetime **names** in Mikasa. The compiler infers how long a supported borrow is needed and, for restricted slice returns, which input owns the storage. You can also write an explicit name such as `'a` when a signature is clearer that way. Optional does not mean unchecked: in the checked native, JIT and ownership-checked VM profiles, a reference cannot keep being used after its owner has been moved, destroyed or incompatibly borrowed.

## Start with ownership, not lifetime syntax

| Form | Meaning in the checked native subset |
| --- | --- |
| `v: Vec<int>` | Owns the vector; passing or assigning it by value transfers that owner. |
| `&v`, parameter `&Vec<int>` or `&int` | Shared read borrow. The owner remains responsible for the storage. Compatible shared reads may coexist. |
| `&mut v`, parameter `&mut int` or supported `&mut Vec<int>` | Exclusive borrow of a mutable location; other access that conflicts with it is forbidden until the loan ends. |
| `'a` | An optional name for a lifetime region in a signature, not a value, allocation or runtime timer. |

A lifetime region is about which uses of a reference are valid while its owner is alive. The loan checker follows control-flow paths, including loop back edges, so a loan often ends at its final reachable use, before the enclosing block ends. Naming a lifetime does not prolong storage or bypass ownership and exclusivity.

### Two kinds of inference

Omitting a lifetime name is different from omitting the borrow operator at a call site. The parameter's type still states whether the callee reads, mutates, or takes a value. When the callee's supported signature is known and the argument is a named local, the compiler can insert the appropriate borrow.

```mikasa
func int read(n: &int) {
    return *n
}

func bump(n: &mut int) {
    *n += 1
}

func main() {
    mut n = 41
    bump(n)
    println(read(n))
}
```

Output: `42`. This is equivalent to `bump(&mut n)` and `read(&n)`. The mutable parameter requires a mutable caller location; it does not modify a copy that is discarded. In the checked scalar calling profile it writes back on return. An explicit wrong operator is not silently repaired. This is not arbitrary inference over unknown callees or temporary expressions.

For a supported vector parameter, `&Vec<int>` reads the existing vector while `&mut Vec<int>` edits it without transferring its owner. Exclusive scalar/vector parameters have additional restrictions (at most one exclusive parameter and a Unit return in this profile); details in [Ownership](astra-ownership.md).

## The last use matters

```mikasa
func main() {
    mut points = 9
    shown = &points
    println(*shown)    // last use of shown
    points += 1       // permitted: that loan is over
    println(points)
}
```

Output: `9`, then `10`. No extra braces are needed. If the write came **before** `println(*shown)`, the checked compiler would reject it. A loop may keep a borrow alive because the next iteration uses it again. Independent branches are considered by the checker; rules still apply to each possible execution path.

For a vector the same principle prevents reallocation, mutation, moving or dropping its owner while a borrowed slice remains live. After the slice's last use, growth is allowed again. See [borrow diagnostics](borrow-explain.md) for explaining these conflicts.

## Explicit lifetime names

The optional annotation is Rust-like but uses Mikasa's function syntax. Declare the name after `func`; use it on the outer input reference. Calls infer the name from the actual arguments and never pass a lifetime as a turbofish argument.

```mikasa
func<'a> int read(value: &'a int) {
    return *value
}

func<'slot> increment(value: &'slot mut int) {
    *value += 1
}

func main() {
    mut value = 41
    increment(&mut value)
    println(read(&value))
}
```

Output: `42`. The checked profile accepts named input lifetimes on supported scalar references (`int`, `bool`), shared supported vector references and supported generic specializations. For example `func<'scope, T> bool tagged(_value: &'scope T, flag: bool) { return flag }` can be instantiated with a supported type such as `int`. Lifetimes precede type parameters, each named lifetime must be declared and used on an input, and at most eight input lifetime names are accepted. A name cannot make two incompatible loans of the same place valid.

<a id="omitir-o-lifetime-de-uma-fatia-retornada"></a>

## Omit the lifetime of a returned slice

The supported escaping reference is a shared slice with a proven origin in a borrowed input vector. The compiler can infer that origin from the signature and function body.

```mikasa
func &[int] window(src: &Vec<int>, lo: usize, hi: usize) {
    return &src[lo..hi]
}

func main() {
    mut samples: Vec<int> = [10, 20, 30, 40]
    part = window(samples, 1, 3)
    println(part[0])
    println(part.len())
    samples.push(50)
    println(samples.len())
}
```

Output: `20`, `2`, `5`. The half-open range includes the start and excludes the end. The returned slice keeps `samples` borrowed until its last use in the checked backends. It does not transfer ownership or copy elements there; index checks use the slice's length, not just the vector's length.

For this single-source projection, the function has exactly one shared `Vec<int>` (or `Vec<bool>`) input and any remaining arguments are integers. Its body is a single return of a range from that input, with each bound an integer literal or parameter name. The input and output element types must agree. Bounds are checked when the slice is created, including empty slices. The result is used directly in a local binding (not stored in a struct or returned again as an arbitrary pointer).

Use a named lifetime for the same projection if you prefer the relationship visible in the signature:

```mikasa
func<'a> &'a [int] window(src: &'a Vec<int>, lo: usize, hi: usize) {
    return &src[lo..hi]
}
```

With the only input already named `'a`, you can also omit the redundant output name: `func<'a> &[int] window(src: &'a Vec<int>, lo: usize, hi: usize)`. The checked compiler verifies that input and output have the same origin. The Rust backend preserves explicit names and emits an elided Rust slice signature for the unnamed single-input version. No general native ABI for arbitrary returned references is implied by this feature.

<a id="escolher-entre-duas-entradas-emprestadas"></a>

## Choose between two borrowed inputs

A Boolean parameter can select one of two direct shared slice projections. This is a restricted multi-origin inference rule, not general inference over arbitrary control flow.

```mikasa
func &[int] choose(a: &Vec<int>, b: &Vec<int>, first: bool, end: usize) {
    if first { return &a[0..end] } else { return &b[0..1] }
}

func main() {
    mut a: Vec<int> = [5, 7]
    mut b: Vec<int> = [81]
    part = choose(a, b, true, 2)
    println(part[1])
    a.push(11)
    b.push(82)
}
```

Output: `7`. Inputs must be two shared vectors of the same supported scalar element type, a Boolean parameter selecting the branch, and integer bounds where needed. Both input lifetimes and the returned lifetime must be elided in this conditional form. Arguments are evaluated once in source order; only the selected range is bounds-checked.

Although only one range is selected at runtime, the checked compiler conservatively keeps **both owners** borrowed until the last use of `part`. Mutating even the unselected `b` before that last use is rejected. Rust output expresses the same shared region with a generated name `'__mika_slice`: both inputs and the output use it. You do not have to write it in Mikasa.

## What is rejected, and why

Keep these restrictions in mind; they are checks, not hints.

```mikasa
func main() {
    mut v: Vec<int> = [1, 2, 3]
    part = &v[0..1]
    v.push(4)          // error: v is still borrowed
    println(part[0])
}
```

Move the push below the last use of `part`, rather than trying to change its lifetime name. Calling `drop(v)` or moving `v` into another owner in that position is also rejected.

```mikasa
func &[int] bad(src: &Vec<int>) {
    local: Vec<int> = [1]
    return &local[0..1] // error: not a projection of the input
}
```

The local owner's storage cannot escape with a borrowed result. Return an owning vector instead if the caller must retain independent data.

```mikasa
func<'a> change(x: &'a mut int, y: &'a int) {
    *x = *y
}

func main() {
    mut v = 9
    change(&mut v, &v) // error: conflicting loans of the same location
}
```

The shared name does not authorize exclusive and shared access concurrently. The checked compiler also refuses undeclared or duplicate lifetime names, unused lifetime binders, nested named references, explicit `'static` / `'_`, lifetime bounds such as `'a: 'b`, lifetime arguments at calls, named-lifetime fields/classes/methods/type aliases, named mutable vector parameters, mutable slice returns and arbitrary scalar reference returns. An unannotated mutable vector parameter is supported under the restricted exclusive call profile. These are current native profile boundaries, not a promise of complete Rust lifetime inference.

## Backend guarantees

| Backend | What is checked or generated |
| --- | --- |
| Native AOT (default `mikasa run`), optional JIT, `astra run --owned` | The shared ownership checker verifies the supported lifetime/projection signatures, moves, overlapping loans, reachable last use and bounds. The native slice projection is lowered to the existing owner's storage, with no element copy. |
| Regular Astra VM (`astra run` or `mikasa run --backend vm`) | Can evaluate the examples but does not enforce the full checked ownership model. Its range implementation currently creates a copied subvector with runtime-managed storage; do not treat VM success as proof of a zero-copy borrow or acceptance by the native checker. |
| Generated Rust (`mikasa run --backend rust`) | Emits actual Rust reference/slice types, preserving explicit input names or eliding/synthesizing regions for supported projections. Rust's checker validates the final generated program. Rust's larger lifetime/type system is not a promise of native feature parity. |

## How this relates to Blood

Blood also reduces ownership ceremony: its [official ownership guide (v0.0.22)](https://github.com/anomalyco/blood/blob/v0.0.22/docs/guide/ownership.md) describes inferred origins and last-use checking without named lifetime parameters. Its parameter syntax distinguishes reading (`x: T`), exclusive mutation (`mut x: T`) and ownership transfer (`move x: T`); returned views may carry origins and use a `from { ... }` ceiling. See also the [current upstream guide](https://github.com/anomalyco/blood/blob/dev/docs/guide/ownership.md).

Mikasa shares the goal of removing unnecessary lifetime names and supporting static borrow checks, while retaining `&T` / `&mut T` in signatures, optional explicit lifetime names and its own checked projection rules. A by-value checked vector parameter in Mikasa transfers ownership; it is not equivalent to Blood's default read parameter. Blood's general origin/view syntax, regional arena rules and view-containing types should not be assumed available in Mikasa. The languages have different implementation boundaries.

## Try and verify

```sh
mikasa run examples/mikasa/automatic_borrowed_slice.mika
astra run --owned examples/mikasa/conditional_borrowed_slice.mika
astra check --native examples/mikasa/named_lifetimes.mika
astra jit examples/mikasa/inferred-window.mika
```

The JIT requires an Astra build with its optional JIT feature. The Rust backend needs Cargo and a Mikasa project. More runnable examples: [named lifetimes](../examples/mikasa/named_lifetimes.mika), [single-source inference](../examples/mikasa/inferred-window.mika), [automatic borrows](../examples/mikasa/automatic_borrowed_slice.mika), [named slice projection](../examples/mikasa/borrowed_slices.mika), [conditional slice](../examples/mikasa/conditional_borrowed_slice.mika) and [last use](../examples/mikasa/borrow-last-use.mika).

The implementation and acceptance/rejection tests are in [lifetimes.rs](../crates/astra-vm/src/lifetimes.rs), [lifetime CLI tests](../crates/astra-vm/tests/lifetimes_cli.rs), [slice CLI tests](../crates/astra-vm/tests/slice_cli.rs) and [Rust transpiler lifetime tests](../tests/transpiler_lifetimes.rs). Related guides: [Ownership](astra-ownership.md), [Shared slices](astra-slices.md), [Simpler code](simpler-code.md), [Backend safety](astra-safety.md).
