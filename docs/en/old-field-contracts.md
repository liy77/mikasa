# Snapshot a struct field in a contract

[Português (Brasil)](../pt-br/old-field-contracts.md) · [Full guide / Guia completo](checked-programs.md)

In a synchronous free function with a typed mutable struct argument, an
`ensures` clause can compare `old(account.balance)` with
`account.balance`. The former is a copy of the field before the body starts.
The latter reads that same object's field after a normal return, including
after deferred cleanup. The usual scalar `old(parameter)` remains an entry
value; bare scalar parameters also retain their entry values inside contracts.

```mika
struct Account { balance: int }

func int credit(account: &mut Account, amount: int)
    requires { amount >= 0 }
    ensures { account.balance == old(account.balance) + amount }
    ensures { result == account.balance }
{
    account.balance = account.balance + amount
    return account.balance
}
```

Only **direct named fields** of a plain `parameter: &mut Struct` are allowed.
The non-generic struct must be declared in the same source file as the
contract and declare the field as an `int`/`i64`, `float`/`f64`, or `bool`.
There is no object cloning, getter, indexing, optional access, nested field
path, dereference expression, or implicit conversion inside a predicate.
Mutate the field rather than rebinding the whole observed parameter. Field
observations are for `ensures` only. Invariant-bearing structures are not
supported as direct field-contract roots. A failed postcondition stops the call; it does not roll back changes made by the body.

Both Mikasa's Rust backend and ordinary Astra enforce these runtime checks.
This is not formal verification or a new borrow checker. Astra still uses
v4 for contract bytecode and can read an imported function/struct from an
artifact without reopening the imported source. Astra Native, JIT and
`--owned` explicitly refuse these contracts. Older Astra v4 readers that lack
field contracts cannot evaluate these new expressions.

Try the [example](../../examples/mikasa/contracts-old-field.mika):

```sh
mikasa run --backend rust examples/mikasa/contracts-old-field.mika
astra run examples/mikasa/contracts-old-field.mika
```
