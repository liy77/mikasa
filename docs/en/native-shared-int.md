# Checked sharing and borrowing of integers (@rc, @cell, @borrow)

[Português (Brasil)](../pt-br/native-shared-int.md)

All three named modules resolve to the same bounded hosted-AOT service and
export `RcInt`, `WeakInt`, `CellInt`, `RefCellInt`, `IntBorrow`, and `IntAccess`.
They use actual managed i64 state, not unchecked raw pointers. In the
Rust/Cargo Precise backend the same library import names still expose the
real Rust `std::rc`, `std::cell`, and `std::borrow` types. These integer
classes are intentionally a different, limited API; generic Rust Rc,
RefCell, Borrow/Cow, generic Weak, destructor-driven lifetimes, and shared-memory
atomics are not provided by hosted AOT.

```mikasa
import { RcInt } from @rc
import { RefCellInt } from @cell
import { IntBorrow } from @borrow
func main() {
    a = RcInt::new(7)
    b = a.retain()
    println(b.strong_count())
    a.close()
    b.close()
    cell = RefCellInt::new(1)
    w = cell.borrow_mut()
    w.set(10)
    w.close()
    r = cell.borrow()
    result = r.read()
    println(result.value)
    r.close()
    cell.close()
}
```

Use `mikasa run --services main.mika`. Astra VM and service-backed
native x86-64 AOT use the same host registry. This is not a standalone
freestanding native image, and ordinary generated Rust does not silently
substitute these classes. Every token belongs to its execution's registry.
A token is a positive integer internally, never an address.

| Class | Operations |
| --- | --- |
| RcInt | new(value), retain(), strong_count(), read(), close() |
| CellInt | new(value), read(), set(value), replace(value), close() |
| RefCellInt | new(value), borrow(), borrow_mut(), close() |
| IntBorrow | read(), set(value) (unique mutable lease only), close() |
| IntAccess | status and value; value is meaningful only for status == 0 |

Successful new/retain/borrow returns a class with status() == 0 and valid()
== true. Explicit retain() creates a distinct owner and increments the
strong count. Plain assignment merely copies the token: closing either copy
invalidates both, with no second decrement. Closing the last Rc owner
reclaims its allocation. CellInt stores a copyable i64; replace returns the
prior exact value and writes the new value only after validating its output.
The RefCellInt owner allows multiple shared leases or exactly one unique
mutable lease; owner close fails while any lease is live. Explicitly close
all leases and owners. Stale tokens cannot become valid after handle reuse;
ids increase monotonically and are never reused. The whole registry is
dropped at execution end. These classes are not automatic RAII or
cross-process addresses. Do not share them across separate service sessions.

Status 0 succeeds; -1 invalid request, -2 stale token, -3 wrong type or
shared-lease mutation, -4 overlapping borrow or owner still borrowed, -5
capacity exhaustion, -6 invalid read output capacity. The registry is
bounded to 128 objects and 512 active tokens; failed read returns a separate
status, never confuses an i64 negative value with an error. No operation
exposes arbitrary host memory or trusts an unchecked handle kind.
See [example](../../examples/native/shared_int_example.mika).

## Weak owners

RcInt.downgrade() returns WeakInt, a non-owning token. Its retain()
creates another weak token; strong_count() returns zero after the last
strong owner closes, alive() is false, and upgrade() fails with an RcInt
whose status is -2. While the value lives, upgrade() creates a distinct
strong owner. WeakInt.valid() concerns the token itself, not the value.
close() releases the token; close weak tokens even after expiration.
A weak token cannot read or write the i64 directly. Its object ID is
never reused, so expiration is permanent.

See [weak lifecycle regression](../../examples/native/shared_weak_example.mika).
