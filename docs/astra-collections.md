# Typed vectors in Astra

[Portuguese edition](pt-br/astra-collections.md)

The x86-64 native backend (Linux ELF and Windows PE), the JIT, and the Astra VM's checked mode support local dynamic vectors of `int` and `bool`. Vectors grow as elements are inserted; their length is not fixed at compile time. The same code can be transpiled to Rust, which uses its own `Vec` and applies its own borrowing and move rules.

```mikasa
func main() {
    mut valores: Vec<int> = [7, 11]
    valores.push(42)
    valores[0] = 8
    first = valores[0]
    last = valores.pop().unwrap()
    println(first, last, valores.len())
}
```

```sh
astra native main.mika -o ./demo
./demo                     # 8 42 2
astra jit main.mika
astra run --owned main.mika
mikasa vm run --owned main.mika
```

- Use `[]` or `Vec::new()` for an empty vector with a type annotation.
- `v[i]` and `v[i] = valor` check indices, including negative ones.
- `v.len()` and `v.is_empty()` do not modify the vector.
- `v.pop();` discards the last element, if any. To retrieve it, use `v.pop().unwrap()`: an empty vector terminates execution with a diagnostic. The native backend does not yet materialize generic `Option<T>`.
- Moving a vector to another owner transfers the allocation without copying elements. Use `drop(v)` to free the allocation before scope exit. After a move or drop, the old owner cannot be used.
- Functions can take and return `Vec<int>` and `Vec<bool>` by value. The former owner loses access. In helper functions, `return` gives the allocation to the caller; other vectors go out of scope normally. The `main` function neither takes nor returns vectors.
- `&Vec<int>` and `&Vec<bool>` can cross function boundaries for reading, without copying data or transferring the allocation. For exclusive access, use a parameter of type `&mut Vec<int>` or `&mut Vec<bool>`. See [ownership](astra-ownership.md#borrowing-a-vector-for-reading).
- Homogeneous vectors support [`clear`, `truncate`, and `swap_remove`](astra-vec-mutations.md), but not Rust's entire `Vec<T>` API.

```mikasa
func Vec<int> acrescente(entrada: Vec<int>, valor: int) {
    mut resultado = entrada
    resultado.push(valor)
    return resultado
}
```

<a id="limites-e-execução"></a>

## Limits and execution

Each vector can occupy up to **8 MiB** including the header, allowing up to 1,048,574 elements. Live vector allocations have a combined limit of **64 MiB**. Both implementations count the same capacity blocks. Exceeding either limit, accessing an invalid index, or failing to allocate memory produces an error rather than incomplete data.

AOT executables use non-executable system memory and release the owner's allocation when it leaves scope. ELF uses Linux memory facilities; PE uses Windows `VirtualAlloc` and `VirtualFree`. Neither needs Cargo, rustc, or the VM at runtime. The JIT uses a runtime-validated handle table; no host address can be constructed from a program integer. The checked VM uses the same table; both modes clean the heap between runs, including after errors. The regular VM retains its previous rules. With `--owned`, run source or a [checked source package](astra-owned-artifact.md) created with `build --owned`; dynamic bytecode and external imports are not accepted. ELF execution was tested on Linux. PE generation and structure were validated on Linux; running the PE requires Windows x86-64.

<a id="vetores-com-dois-níveis"></a>

## Two-level vectors

`Vec<Vec<int>>` and `Vec<Vec<bool>>` store actual child vectors with independent allocations and lengths. See [nested-vectors.mika](../examples/mikasa/nested-vectors.mika).

```mikasa
mut rows: Vec<Vec<int>> = [[1, 2], [3]]
rows.push([4, 5])
println(rows[0][1], rows[2].len())
mut last = rows.pop().unwrap()
last.push(6)
```

- `rows.push(row)` and `rows[i] = row` transfer ownership of `row`. Replacement frees the previous child.
- `rows.pop().unwrap()` and `rows.swap_remove(i)` return an owned child. `rows[i][j]` and `rows[i].len()` read without copying a child. A bare `rows[i]` cannot move or store the child.
- `rows.pop();`, `rows.clear()`, and `rows.truncate(n)` release removed children’s allocations. At scope exit or on `drop(rows)`, the parent and its remaining children are freed.
- Two-level vectors cross function boundaries by value. The **64 MiB** total includes parents and children. More than two levels, references to children, and methods that mutate a child in place are outside this subset.

## Ordinary VM: iterate a vector

`for value in [2, 3] { println(value) }` runs both from source and from an ordinary standalone `.ast`. Astra evaluates the vector expression once and snapshots its elements before the first iteration: pushing to the original vector does not extend the loop. This is a shallow snapshot (nested collections are not deep-copied). Use a name or `_` for the binding. This is not a claim about the checked ownership, JIT or native AOT profiles.
