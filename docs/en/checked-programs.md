# Contracts, invariants and verification

[Português (Brasil)](../pt-br/checked-programs.md)

Make input assumptions, state changes and safety checks visible in the code.

## Start here

Read the function contract first, then try a state invariant and the static checker. Use a current build from main; older releases may not contain these features. Run these commands from the repository root after installing the [Mikasa and Astra tools](INSTALL.md).

```sh
astra run examples/mikasa/contracts.mika
mikasa run examples/mikasa/contracts.mika
```

Both runs print `12`. With Cargo on your PATH, `mikasa run` exercises the Rust-transpiled path; `mikasa vm run` explicitly selects the VM.

## Function contracts: requires, ensures and ghost

Use `requires` for assumptions a caller must satisfy, `ensures` for guarantees on every normal return (including early returns), and `ghost` to name values used only by other contract clauses. They are runtime checks, including in release builds.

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
    println("{}", credit(7, 5))
}
```

[View source: contracts.mika](../../examples/mikasa/contracts.mika)

`result` is the return value. In a contract, bare scalar arguments and `old(parameter)` refer to entry values; use `old` in `ensures`. The body cannot see ghost bindings, and contracts cannot see body locals. A failed precondition prevents the body from running. A failed postcondition stops the call after the body and does **not** undo its effects.

Use this for synchronous, non-generic free functions with named parameters and pure scalar expressions (integers, floats and booleans). Arbitrary calls, I/O and mutation are not allowed inside clauses. Integer operations in contracts reject overflow even in optimized builds. These semantics were inspired by the [Rattle contracts guide](https://github.com/anthropics/rattle/blob/main/rattle/docs/GUIDE.md#contracts); Mikasa does not invoke AnTT or prove these clauses.

## Compare a mutable field before and after

Use a field snapshot when a function changes a score, account balance, or other scalar field and you want to verify the exact change.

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

func main() {
    mut account = Account { balance: 7 }
    println("{}", credit(&mut account, 5))
}
```

[View source: contracts-old-field.mika](../../examples/mikasa/contracts-old-field.mika)

In `ensures`, `old(account.balance)` is a copied entry value, while `account.balance` reads the same object's field on return, after deferred cleanup. This first version requires a typed `&mut` parameter and a direct `int`/`i64`, `float`/`f64`, or `bool` field on a plain, non-generic struct declared in the same source file. No nested paths, indexes, getters, optional access, whole-parameter rebinding, or fields on an invariant-bearing struct. If the body already wrote the field and `ensures` fails, the write is not rolled back.

## Invariants: protect valid state

Use `invariant` when a rule belongs to the type, not to a single function. This inventory must keep its quantity between zero and its capacity. Construction and supported writes check the proposed complete value before changing state.

```mika
// An inventory may be changed only if its new state still satisfies every rule.
struct Inventory {
    quantity: int,
    capacity: int,
    invariant { quantity >= 0 && quantity <= capacity }
}

struct Plain {
    quantity: int,
}

func main() {
    mut inventory = Inventory { quantity: 3, capacity: 5 }
    println("{}", inventory.try_set_quantity(-1))
    println("{}", inventory.quantity)
    inventory.quantity = 4
    println("{}", inventory.quantity)

    mut plain = Plain { quantity: 7 }
    plain.quantity = 99
    println("{}", plain.quantity)
}
```

[View source: type_invariants.mika](../../examples/mikasa/type_invariants.mika)

Use a local literal with all fields or the generated `Inventory::new` in field declaration order. A simple assignment to a known local may be used; `set_quantity` is the explicit checked call and fails if the rule is false. `try_set_quantity` returns `false` for a false rule and leaves the old value intact; type errors and arithmetic failures are not silently swallowed. If two fields must change together, construct a new valid value rather than committing an invalid intermediate state.

This first version supports pure boolean predicates over named scalar fields. Mutable field aliases, compound assignments, field spreads, custom constructors and deserialization paths that could bypass checks are out of scope. Generated names `new`, `set_<field>` and `try_set_<field>` are reserved for checked types.

## mikasa verify: check selected code without running it

Use the experimental verifier to investigate integer arithmetic, possible division by zero and indexes into fixed literal arrays. The selected function below uses simple `requires` clauses to narrow the input ranges before checking the index and the divisor.

```mika
func int damage_at(index: int, divisor: int)
    requires { index >= 0 && index < 3 && divisor > 0 }
{
    damage = [12, 24, 36]
    return damage[index as usize] / divisor
}

func main() {
    println("{}", damage_at(1, 2))
}
```

[View source: verify_damage.mika](../../examples/mikasa/verify_damage.mika)

```sh
mikasa verify examples/mikasa/verify_damage.mika --function damage_at
```

This example reports **3 obligations proved, 0 open**. Remove `&& divisor > 0` and rerun to see the zero-divisor obligation left open. Run the checker before compilation or in CI; it does not generate code, install dependencies, or replace runtime contracts.

It reasons only about a straight-line subset: non-generic free functions, immutable bindings and direct returns. It uses a conservative signed 32-bit range for several arithmetic operations, even when runtime operands can be wider. It does not prove the whole program, its callers, `ensures`, loops, UI, imports, or mutation. Without `--function` it visits the file's free functions; without a file it uses the configured entry or `main.mika`. Exit `0` means at least one selected check and no open findings, `1` means open/unsupported/no obligations, and `2` means invalid input or usage.

## MocidaUI example: inventory preview

A `.mui` document describes the window, view, reactive `signal`, and click handlers. This preview keeps its display between 0 and 5 with explicit UI guards. The separate `.mika` inventory example shows the same business rule enforced by the type.

```mika
App() {
    name: "Inventory preview"
    width: 480
    height: 300
    mainContent: InventoryPreview
}

view InventoryPreview() {
    mut quantity = signal(3)

    Stack(orientation: vertical, gap: 12, padding: 24) {
        Text("Quantity: ${quantity}", size: 24)
        Stack(orientation: horizontal, gap: 8) {
            Button("-", onClick: { if quantity > 0 { quantity = quantity - 1 } })
            Button("+", onClick: { if quantity < 5 { quantity = quantity + 1 } })
        }
    }
}
```

[View source: inventory.mui](../../examples/mui/inventory/inventory.mui)

```sh
mikasa check examples/mui/inventory/inventory.mui
mikasa run examples/mui/inventory/inventory.mui
```

`mikasa check` validates the example's syntax without opening a window. `mikasa run` needs a compatible `mui-dev` host; point `MUI_DEV_BIN` at it if it isn't found. This is a pair of independent examples, not a live binding: `requires`, `ensures`, `invariant` and `mikasa verify` apply to the plain Mikasa source here, not to a `view` or button handler. A custom app host can forward actions to its model through a separately implemented integration. See the [MocidaUI guide](mui.md) for host and editor setup.

## Backend and .ast compatibility

| Path or format | What to expect |
| --- | --- |
| Mikasa with Cargo | Runs function contracts, field snapshots and invariants through generated Rust. |
| Ordinary Astra VM | Executes those checks; reads legacy v1 and ordinary v2. Writes v4 for function contracts (including field snapshots) and v5 when type invariants are present. Rebuild with current Astra when an older reader cannot interpret the new syntax. |
| Astra `--owned` / format v3 | This is checked-source packaging, not normal VM bytecode. It rejects these features. |
| Astra Native and JIT | The source preparation path rejects these runtime features rather than silently skipping them. |

```sh
astra build examples/mikasa/contracts-combined.mika -o checked.ast
astra run checked.ast
```

If an optimized Astra mode rejects the file, use ordinary `astra run` or `mikasa run` with Cargo. If a `.ast` is unsupported or has a feature/version mismatch, rebuild from the original source with current tools; do not change its version header. If a rule fails, check the reported function or operation, the entry values, and (for an invariant) the entire proposed value.

## More information

- [Function contract syntax](contracts.md)

- [Mutable field snapshots](old-field-contracts.md)

- [Type invariant syntax](type-invariants.md)

- [Static verifier limits](mikasa-verify.md)

- [MocidaUI host and runtime](mui.md)
