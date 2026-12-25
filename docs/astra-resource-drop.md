# Destructors for local resources

[Portuguese edition](pt-br/astra-resource-drop.md)

A scalar resource can declare an actual destructor in Mikasa's checked subset:

```mika
struct Resource { id: i64, ready: bool }

impl Drop for Resource {
    func void drop(&mut self) {
        println("fechando {} {}", self.id, self.ready)
    }
}

func main() {
    first = Resource { id: 1, ready: true }
    second = Resource { id: 2, ready: false }
    println(first.id)
    drop(second)
}
```

Here, the explicit call destroys `second`, and leaving `main` destroys `first`. Each destructor runs once. Leaving a lexical scope cleans up live resources in reverse construction order. `return`, `break`, and `continue` clean up the scopes they leave; a return expression is evaluated before cleanup. The [resource-drop.mika example](../examples/mikasa/resource-drop.mika) also exercises early returns and loop exits.

```sh
astra run --owned examples/mikasa/resource-drop.mika
astra native examples/mikasa/resource-drop.mika
astra jit examples/mikasa/resource-drop.mika
mikasa build --backend rust examples/mikasa/resource-drop.mika
```

The checked VM, AOT, and JIT represent resources in scalar locals and emit the cleanup call. Generated Rust uses Rust's actual `Drop`; the compiler does not automatically derive `Copy` or `Clone` when it sees the corresponding `impl Drop`. For the interoperability shown here, declare the struct and its impl in the same file. Without `--owned`, the dynamic VM rejects these programs rather than skipping cleanup.

<a id="limites-intencionais"></a>

## Intentional limits

- The struct cannot be generic. Declare one to eight `int`/`i64` and/or `bool` fields initialized in a single local literal. On checked backends, fields are read-only and the `Drop` body may only call console output builtins.
- This subset does not support transferring, copying, borrowing, capturing, returning, passing as parameters, embedding in other types, or reassigning resources. Only the owner's declaration scope accepts `drop(x)`; reading or destroying the resource again is an error.
- The guarantee applies to normal control flow. Checked backends do not support cleanup on traps, process abort, `native_exit`, or panic unwinding.
- Until implicit effects are modeled, the checker rejects graphs containing both `#[needs(...)]` and `impl Drop`. A `Pure<T>` function cannot hide output from a destructor.
