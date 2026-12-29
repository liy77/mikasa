# Additional operations on owned vectors

[Português (Brasil)](../pt-br/astra-vec-mutations.md)

In Mikasa Native for Linux/Windows x86-64, the VM with `--owned`, and the JIT, `Vec<int>` and `Vec<bool>` also support:

- `clear()`: empties the vector without reducing capacity.
- `truncate(n)`: keeps the first `n` elements. If `n` exceeds the length, nothing changes. Negative `n` is an error.
- `swap_remove(i)`: returns the element at `i` and replaces it with the old last element, without preserving order. A negative or out-of-bounds index is an error.

All three require a mutable owner or mutable borrow. They do not free reserved capacity; dropping the owner releases that memory.

```mika
func main() {
    mut data: Vec<int> = [10, 20, 30]
    println(data.swap_remove(0), data[0]) // 10 30
    data.truncate(1)
    data.clear()
    println(data.is_empty()) // true
}
```

The Rust backend calls Rust's `Vec` methods directly (for example, on `Vec<i64>`). For an index or size in a signed integer variable, use an explicit checked conversion to `usize`, such as `usize::try_from(n).expect("índice não negativo")`. Methods of types imported from Rust are not rewritten.
