# Function contracts

[Português (Brasil)](../pt-br/contracts.md) · [Full guide / Guia completo](checked-programs.md)

Mikasa can check a function's assumptions and guarantees without mixing those
checks into its body. Contracts are **runtime checks**, including in release
builds. They are inspired by [Rattle](https://github.com/anthropics/rattle/blob/main/rattle/docs/GUIDE.md);
Mikasa does not run Rattle's proof system or statically prove these clauses.
The optional [`mikasa verify`](mikasa-verify.md) command checks a separate,
limited set of integer operations and can use simple preconditions as assumptions.

```mika
func int credit(balance: int, amount: int)
    requires { balance >= 0 && amount >= 0 }
    ghost { before = balance }
    ensures { result >= before && result - old(balance) == amount }
{
    if amount == 0 { return balance }
    return balance + amount
}

func main() {
    println("${credit(7, 5)}")
}
```

- `requires { predicate }` must be true before the function body runs.
- `ensures { predicate }` must be true when the function returns normally.
  Use `result` for the returned value and `old(parameter)` for an entry
  snapshot. A parameter name used directly in a contract also denotes its
  entry value. A failed check stops the call and identifies the contract kind.
- `ghost { name = expression }` declares an immutable contract-only value.
  Ghost names aren't bindings in the function body or the calling code. They
  exist to name values used in checks, not to change program state.

Contracts currently apply to synchronous, non-generic free functions with named
parameters. Contract expressions are restricted to scalar values and operators.
They cannot call arbitrary functions, perform I/O, or mutate program state. Integer
arithmetic inside a contract also rejects overflow in release builds. A
contract cannot access local variables introduced in the body. `vector.len()` is the one call a contract may make: for a parameter it is the length on
entry, for `result` the length returned. Ordinary
functions without contract clauses behave as before.

The Astra VM and the Rust-transpiled Mikasa backend execute these checks.
Native AOT runs integer, boolean and length contracts too; a failure stops the program.
Float contracts need the VM or the JIT, and the checked ownership mode rejects contracts. Astra
bytecode with function contracts uses format v4, and a file containing
any type invariants uses v5. Ordinary v2 bytecode and the separate v3
ownership format are unchanged.

Try the [example](../../examples/mikasa/contracts.mika):

```sh
mikasa run --backend rust examples/mikasa/contracts.mika
astra run examples/mikasa/contracts.mika
```
