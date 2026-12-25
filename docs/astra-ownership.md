# Local borrowing in Astra

[Portuguese edition](pt-br/astra-ownership.md)

In a native program, you do not need a separate block just to end a borrow. The compiler checks whether any path still uses the reference, including the next iteration of a loop.

```mika
func main() {
    mut pontos = 10
    editar = &mut pontos;
    parcela = &mut *editar;
    *parcela += 2;
    *editar += 3;
    pontos += 1
    println(pontos)
}
```

The example prints `16`. The last write through `parcela` releases `editar`. The last write through `editar` releases `pontos`. The semicolon before a line starting with `*` distinguishes a new statement from multiplication.

- `ler = &pontos` allows reading through `*ler`. Shared reads can coexist.
- `editar = &mut pontos` requires a mutable location and exclusive access. While any future use of `editar` remains, do not read or change `pontos` directly.
- `outra = &*editar` borrows the same location for reading. A read-only borrow cannot yield a mutable reference. A shared reference derived from a mutable one still preserves the original reference's exclusivity with respect to the owner.
- A local scalar reference cannot be returned, used as a scalar value, or taken outside its declaration block. Supported [shared slice projections](astra-slices.md) have a separate checked returning-borrow rule. Use `*ler` to copy the value or `&*ler` to reborrow the location for an explicit reference parameter.

<a id="o-que-um-laço-muda"></a>

## What a loop changes

```mika
func main() {
    mut n = 3
    ler = &n;
    while *ler > 0 {
        n--
    }
}
```

The compiler rejects the write to `n`: the next condition evaluation still needs `ler`. Using `while n > 0 { n-- }` solves this. You can also create a reference **inside** the loop and finish using it before writing to the owner. Flow analysis tracks distinct destinations for `break`, `continue`, and `return`; each branch of an `if` may have a different last use.

<a id="verificação-e-limites"></a>

## Checking and limits

```sh
astra check --native main.mika
cargo test --locked -p astra-vm --test native_contract --test cli_native
```

Borrows are checked and lowered to accesses to the original location. The executable exposes no addresses and incurs no reference-counting cost. On Linux x86-64 the CLI tests compare acceptance and rejection of paired programs with Rust's checker. The Rust compiler serves as a test reference, not as the compiler or runtime for the native program.

Borrow checking covers locals in the native subset and paths using the same checker. It is not Rust's general ownership model: arbitrary independent field borrows and arbitrary reference returns are not supported. Supported input lifetime names, lifetime inference and shared slice projections are described in [optional lifetimes](astra-lifetimes.md). The ordinary interpreter does not automatically gain these aliasing guarantees. It does write a `&mut int` or `&mut bool` argument back to the named local when the call returns, including when the call omitted `&mut`.

<a id="emprestar-um-valor-a-uma-função"></a>

## Lending a value to a function

Use `&int` or `&bool` for reading. A function returning no value may also take **one** exclusive `&mut int` or `&mut bool` parameter. When a named local is passed directly, the signature supplies the borrow: `mostrar(saldo)` or `somar(saldo, 2)`. Explicit `&value` and `&mut value` work as before. No temporary, clone, or ownership transfer is introduced. An explicit operator is never changed to repair a mismatch.

```mika
func mostrar(pontos: &int) {
    println(*pontos)
}

func somar(pontos: &mut int, extra: int) {
    *pontos += extra
}

func main() {
    mut saldo = 40
    mostrar(&saldo)
    somar(&mut saldo, 2)
    println(saldo)
}
```

The program prints `40` and `42`. An existing borrow can be reborrowed, as in `somar(&mut *editar, 2)`. Arguments are evaluated left to right. References remain live until the call ends: you cannot borrow the same location both exclusively and shared in one call, or change the owner while computing a later argument.

In native code and the JIT, shared scalar references lower to reads. A mutable reference loads the value on entry and writes the result back to its original location on return, including early returns. Analysis rejects escaping references without creating pointers for these borrows. This scalar calling profile does not support more than one exclusive parameter or arbitrary scalar reference returns. The supported vector reference parameters are described below; explicit lifetime names and inference are covered in [optional lifetimes](astra-lifetimes.md).

<a id="vetores-com-ownership"></a>

## Owned vectors

A `Vec<int>` or `Vec<bool>` annotation creates an owner for heap storage. The vector grows with `push`, checks index bounds, and is dropped at scope exit, including exits via `return`, `break`, and `continue`.

```mika
func main() {
    mut dados: Vec<int> = [5, 8]
    vista = &mut dados;
    vista.push(13)
    println(vista[2])
    outro = dados
    println(outro.len())
    drop(outro)
}
```

The last use of `vista` releases `dados`. Assigning `outro = dados` transfers ownership; using `dados` afterward is an error until the mutable location is reinitialized. A shared borrow permits reading, but not writing or moving the owner while the reference still has uses. A reference cannot stand in for an owned vector in assignments, returns, or by-value arguments.

```sh
astra run --owned examples/mikasa/owned-vec.mika
mikasa vm run --owned examples/mikasa/owned-vec.mika
astra native examples/mikasa/owned-vec.mika
astra jit examples/mikasa/owned-vec.mika
```

The `run --owned` mode executes on the VM using the same checker as compilation. It accepts source or [portable source packages](astra-owned-artifact.md) generated with `build --owned`. Ordinary dynamic bytecode is still rejected in this mode. The regular interpreter retains its previous semantics. The Rust path uses Rust's own borrow checker.

Native code with heap support targets Linux x86-64 (ELF) and Windows x86-64 (PE). On PE, the first insertion reserves virtual space, commits only the pages in use, and releases the entire reservation on drop. Pages are readable and writable but never executable. Limits remain 8 MiB per vector and 64 MiB of live pages per process. Allocation failures terminate execution without publishing a new length. PE emission was validated by compilation and inspection; Windows execution tests are enabled in target CI.

At loop back edges, the state of outer owners must remain unchanged; shadowing a visible owner is also rejected.

<a id="transferir-um-vetor-a-uma-função"></a>

### Transferring a vector to a function

```mika
func Vec<int> adicionar(entrada: Vec<int>, item: int) {
    mut dados = entrada
    dados.push(item)
    return dados
}

func main() {
    mut dados: Vec<int> = [5, 8]
    dados = adicionar(dados, 13)
    println(dados[2])
}
```

A by-value parameter becomes the owner. The function may consume it in another call, drop it, or return it; to edit it, move it to a `mut` local. The caller cannot continue using the passed vector unless it reinitializes the location. In the example, assignment installs the new owner only after the call. Returns can produce a vector directly with `return [1, 2]` or transfer an existing vector.

Arguments are evaluated left to right. If an argument moves the owner, subsequent arguments cannot use that owner or its references. On return, a transferred vector escapes callee cleanup; other live owners are dropped. A call used as a statement, such as `criar();`, also drops its result. Checked mode does not permit `return`, `break`, or `continue` inside a block used as a value.

This ABI accepts `Vec<int>`, `Vec<bool>`, and the scalar pairs described below by value. It does not include element types with destructors, exposed addresses, or general Rust parity.

<a id="emprestar-um-vetor-para-leitura"></a>

### Borrowing a vector for reading

```mika
func int primeiro(dados: &Vec<int>) {
    return dados[0]
}

func main() {
    mut dados: Vec<int> = [5]
    println(primeiro(&dados))
    dados.push(8)
}
```

`&Vec<int>` and `&Vec<bool>` leave ownership with the caller. The function can read indexed elements and forward the reference, but cannot modify, move, drop, or return the borrowed vector. Pass the named owner directly, write `&dono`, or pass an existing borrow. `&*emprestimo` creates an explicit reborrow, including from a local mutable borrow.

The call borrow stays live while the remaining arguments are evaluated. In `ler(&dados, { dados.push(8); 0 })`, mutation is rejected before execution. After the call, the owner can be used again provided no local borrow is still live. Native targets and the JIT pass only the internal storage handle. There is no content copy, user pointer, or callee-side drop.

<a id="emprestar-um-vetor-para-edição"></a>

### Borrowing a vector for editing

```mika
func acrescentar(dados: &mut Vec<int>, item: int) {
    dados.push(item)
}

func main() {
    mut dados: Vec<int> = []
    acrescentar(&mut dados, 42)
    println(dados[0])
}
```

A function without a result may take one `&mut Vec<int>` or `&mut Vec<bool>` parameter. It can modify elements, grow the vector, reborrow it, or replace its contents with `*dados = [1, 2]`. Exclusivity starts when that argument is evaluated: `acrescentar(&mut dados, dados[0])` is rejected. Compute the second argument before the call if you need to read the vector.

On every normal return, including an early `return`, the caller regains the same updated location. If growth changes the storage address, the updated handle goes back to the caller. The call copies no elements. To edit through a local borrow, use `&mut *emprestimo` or forward the mutable reference.

This subset does not include multiple exclusive vector parameters, combining a separate result with such a parameter, reference returns, or mixing vector borrows and scalar references in one signature. Element types with destructors and general Rust lifetimes are also outside this subset.

<a id="vetores-de-pares-escalares"></a>

## Vectors of scalar pairs

Checked mode also accepts a local vector of pairs with `int` or `bool` fields, such as `Vec<(int, bool)>` and `Vec<(bool, int)>`:

```mika
func main() {
    mut contas: Vec<(int, bool)> = [(40, true)]
    contas.push((42, false))
    contas[0] = (41, true)
    println(contas[0].0)
    println(contas[1].1)
    println(contas.len())
}
```

Read fields with `.0` or `.1`. Both `push` and indexed assignment take both fields. A `pop()` statement discards the last row; `pop().unwrap().0` or `pop().unwrap().1` removes the row and returns the selected field. Moves, local borrows, borrowed function signatures, and drops follow scalar vector rules. Shared and exclusive pair-vector parameters retain the exact logical row type before the scalar heap lowering. The exclusive signature still needs a Unit result. A by-value parameter or return transfers the vector when the pair shape matches exactly. For example, `Vec<(int, bool)>` and `Vec<(bool, int)>` are not interchangeable even though they use the same storage size. A borrow cannot be transferred as an owner, and a pair vector cannot become a scalar vector. See the [cross-function transfer example](../examples/mikasa/tuple-vec-functions.mika). Nested vectors of pairs, fields with destructors, and independent borrows of individual fields are not yet supported.

The checked VM, JIT, and AOT use a single backing vector with two 64-bit slots per row. This preserves the full `int` range and checks bounds before reading or writing. The API exposes no raw address or slot. The transpiler uses Rust's own `Vec<(i64, bool)>`.

```sh
astra run --owned examples/mikasa/tuple-vec.mika
astra native examples/mikasa/tuple-vec.mika --target linux-x86_64 -o tuple-vec
astra jit examples/mikasa/tuple-vec.mika
cargo test --locked -p astra-vm --test tuple_vectors
cargo test --locked -p astra-vm --features jit --test tuple_vectors
```
