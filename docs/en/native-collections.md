# Generic native collections
[Português (Brasil)](../pt-br/native-collections.md)

The named module `generic_collections` adds typed collections to Astra's
direct native backend on Windows PE and Linux ELF (x86-64). These are
Mikasa source algorithms using the checked native vector heap; there are no
Rust calls, host pointers, runtime Rust dependencies, or interpreter fallbacks.
Type arguments are explicitly specialized. The native collection lane types
are **int and bool**. The four key/value combinations of those lanes work.

```mika
import { HashMap, hashmap_int_new, hashmap_int_insert, hashmap_int_get } from @generic_collections
import { VecDeque, deque_new, deque_push_front, deque_front } from @generic_collections

func main() {
    mut counts: HashMap<int,bool> = hashmap_int_new::<bool>(false)
    counts = hashmap_int_insert::<bool>(counts, 42, true)
    match hashmap_int_get::<bool>(&counts, 42) {
        Ok(value) => { println(value) }
        Err(code) => { println(code) }
    }

    mut queue: VecDeque<int> = deque_new::<int>(0)
    queue = deque_push_front::<int>(queue, 7)
    match deque_front::<int>(&queue) {
        Ok(value) => { println(value) }
        Err(code) => { println(code) }
    }
}
```

Compile and run [the full executable example](../../examples/native/generic_collections.mika):

```sh
astra native examples/native/generic_collections.mika --target linux-x86_64 -o collections
./collections
astra native examples/native/generic_collections.mika --target windows-x86_64 -o collections.exe
```

## HashMap<K,V> and HashSet<T>

These are real hash tables, not association-list aliases with linear scans
over every live entry. Integer keys use an open-addressed table, deterministic
base-capacity hash folding, linear collision probing, and deleted-bucket
tombstones. Capacity starts at eight buckets and grows geometrically before
75 percent live occupancy. Boolean keys have exactly two possible values;
identity hashing selects one of two buckets. Inserting an existing key
replaces its value without increasing the count. Set insertion is idempotent.

- `hashmap_int_new::<V>(fill)`, `hashmap_bool_new::<V>(fill)` construct an empty
  table. The names distinguish the key lane; `V` can be int or bool.
- `hashmap_int_insert::<V>(map,key,value)` and `hashmap_bool_insert::<V>(...)`
  consume the owning table and return the updated owner, allowing growth.
- `hashmap_int_get::<V>(&map,key)` and `hashmap_bool_get::<V>(...)` return
  `Result<V,int>`; error 1 means missing. Reads borrow the map. Use an
  explicit match in direct AOT.
- `hashmap_int_contains::<V>(&map,key)`, `hashmap_bool_contains::<V>(...)`
  return bool.
- `hashmap_int_len::<V>(&map)`, `hashmap_bool_len::<V>(...)` return int.
- `hashmap_int_remove::<V>(&mut map,key)` and `hashmap_bool_remove::<V>(...)`
  update the owner; missing-key removal does nothing.
- `hashset_int_new()` and `hashset_bool_new()`, plus the corresponding
  `hashset_*_insert(set,key)`, `hashset_*_contains(&set,key)`,
  `hashset_*_len(&set)` and `hashset_*_remove(&mut set,key)`.

The fill argument initializes typed placeholder lanes internally; it is
never an entry or a missing-key return value. Hashing is deterministic,
not randomized/adversarially hardened. Probe chains can grow under collisions;
do not depend on iteration order or cryptographic hash properties.

## VecDeque<T>

`deque_new::<T>(fill)` constructs an empty circular buffer of either
scalar lane. The capacity doubles on growth; pushes at either end consume
and return the updated owning queue. Pop operations need one exclusive
borrow and discard the removed item, consistent with the existing native
exclusive-vector ABI. Use front/back first when retrieving the item.

- `deque_push_front::<T>(queue,value)`, `deque_push_back::<T>(queue,value)`
- `deque_pop_front::<T>(&mut queue)`, `deque_pop_back::<T>(&mut queue)`
- `deque_len::<T>(&queue)`
- `deque_get::<T>(&queue,index)`, `deque_front::<T>(&queue)`,
  `deque_back::<T>(&queue)`: `Result<T,int>`, Err(1) when empty/out of bounds.

## ScalarIterator<T>

The iterator owns an explicit typed snapshot of a borrowed scalar vector.
This avoids dangling references and supports repeated observation without
copying on each step. It is not a Rust trait object or a lazy borrowed iterator.

- `iterator_new::<T>(&values,fill)`
- `iterator_has_next::<T>(&cursor)`, `iterator_remaining::<T>(&cursor)`
- `iterator_current::<T>(&cursor)`: Result; Err(1) at exhaustion
- `iterator_advance::<T>(&mut cursor)`: Unit, no-op at exhaustion
- `iterator_count_equal::<T>(&values,needle)`, `iterator_position::<T>(&values,needle)`,
  `iterator_collect_equal::<T>(&values,needle)` for typed count, search, and collect.

## Ownership and backend boundaries

The transparent collection aliases lower to typed pair vectors and retain
their logical row type at both owned and borrowed function boundaries.
Shared borrows cannot mutate; exclusive borrows reject conflicting access;
moves invalidate the former owner; dropped storage is reclaimed by the
existing native vector heap. Use the APIs rather than directly constructing
or editing backing rows: aliases do not enforce a nominal representation in
source. Growth remains subject to the native vector allocation caps (256 MiB per
allocation, 768 MiB total). Exhaustion of that budget fails with the native
allocation diagnostic instead of silently dropping an insert.

Native generic type parameters are explicit and restricted to supported
scalar lanes. Arbitrary keys, user-defined hash/equality traits, floating
point, strings, arbitrary objects, general closure-based Iterator traits and
Rust-identical methods are **not** implied. A typed invalid call is rejected,
not executed on a different backend. The Rust transpiler has separate real
`std::collections` implementations of these named operations; the native
compiler never invokes those implementations.

The complete example was also transpiled, Cargo-built and run; its 27 output lines matched native PE, ELF, VM and bytecode.
