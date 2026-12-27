# @path: lexical filesystem paths

[Português (Brasil)](../pt-br/native-path.md) · [Repository reference](../native-path.md).

`@path` provides lexical UTF-8 path operations. It does not open files, resolve
symlinks, consult the current directory, or grant filesystem access.

```mika
import { Path } from @path
func main() {
    file = Path::join("assets", "café.png")
    println(Path::file_name(&file)) // café.png
    println(Path::extension(&file)) // png
}
```

The Astra service operates on the host OS's path grammar (Windows drive/UNC
prefixes and separators, Linux/macOS POSIX paths). Methods use the existing
checked native-service gateway, not freestanding AOT or a VM fallback.

| Static method | Operation |
| --- | --- |
| `join(base, child)` | Join with host semantics; an absolute child replaces the base |
| `normalize(path)` | Remove redundant separators/trailing separators and interior `.` components; **preserves `..`** |
| `parent(path)` | Parent, empty when absent |
| `basename(path)` / `file_name(path)` | Last normal filename, empty when absent |
| `stem(path)` | Filename without its last extension |
| `extension(path)` | Extension without dot; empty when absent |
| `is_absolute(path)` / `is_relative(path)` | Host lexical classifier |
| `separator()` | Host separator |

`join_into(base,child,output)`, `normalize_into(path,output)`,
`parent_into`, `basename_into`, `stem_into`, `extension_into` write to
a caller-managed `Buffer` and return byte count or status. Inputs and
outputs are capped at 32,768 UTF-8 bytes. Errors: -1 invalid arguments or
embedded NUL; -6 insufficient capacity; -9 limit; -10 invalid UTF-8.
On error the destination is unchanged. Text methods return empty on
error or absent component; predicates return false on invalid input.
Named free helpers `path_join`, `path_normalize`, `path_parent`,
`path_basename`, `path_stem`, `path_extension`, `path_is_absolute`,
`path_is_relative` and `path_separator` mirror the class.

This is not a secure containment check. Absolute children, Windows
root-relative and drive-relative paths, UNC/device prefixes, and symlinks
must be considered before performing any actual file operation. Use
`@fs` for filesystem I/O; do not use normalization as a sandbox.

Example fixture: [path_example.mika](../../examples/native/path_example.mika).
`astra run`, `astra run --owned`, optional `astra jit`, and
`astra native-services` share the gateway.

## Rust-backed profiles

The ordinary generated-Rust backend shares the same lexical implementation
for the text methods and predicates, via `mikasa run --backend rust`. Its `Path` class
does not include the bank/Buffer Into methods, which are specific to Astra.
The [text-only example](../../examples/native/path_text_example.mika) is common
to both. [Precise](precise-stdlib.md), when mapping `@path` to Rust std, uses Rust's
borrowed `std::path::Path` and owned `PathBuf` API instead; it is not this
static class facade.

## Owned PathBuf values

```mika
import { PathBuf } from @path
func main() {
    p = PathBuf::from("assets")
    println(p.push("café.png") == 0)
    println(p.file_name())
    q = p.with_extension("jpg")
    println(q.file_name())
    q.close()
    p.close()
}
```

- Constructors: `new()`, `from(text)`. `valid()` identifies a live handle;
  `status()` is 0 for live values, negative otherwise.
- Owned operations: `clone()`, `join(child)`, `parent()`,
  `with_file_name(name)`, `with_extension(ext)`, `strip_prefix(prefix)`
  return independent values (check `valid()`).
- Mutations: `push(child)`, `clear()`, `set_file_name(name)`,
  `set_extension(ext)` return 0 or negative status. `pop()` returns false
  when no parent exists or the handle is invalid. Failure does not change the value.
- Queries: `to_string()`, `as_path()` (UTF-8 string snapshot, not a Rust
  borrowed Path), `file_name()`, `file_stem()`, `extension()`, `normalize()`,
  `is_absolute()`, `is_relative()`, `has_root()`, `starts_with(prefix)`,
  `ends_with(suffix)`, `component_count()`, `component_at(index)`.
  Strings return empty on absence/invalid index; predicates return false
  on invalid input. Component indices start at zero.
- **Managed resource:** assigning copies the handle (aliases the same resource);
  use `clone()` for independent mutation. `close()` explicitly releases
  and invalidates all aliases; handle IDs never recycle. Max 256 live
  paths and 1 MiB aggregate path text per registry, 32 KiB each.
  The registry is execution-local in Astra and process-local in generated Rust.
  Not a Rust move/borrow-compatible `PathBuf` or arbitrary OS-string API.

The same ordinary Mikasa API uses shared lexical code in Astra and generated
Rust; no path operation accesses files. _Precise_ uses the actual Rust
`std::path::{Path, PathBuf, Component, Components}` and its ordinary
ownership rules instead.

## Reusing output storage

On the native backend, `PathBuf.write_into(output)` and `PathBuf.component_into(index, output)` write into a caller-owned Buffer. Use the returned byte count, or handle a negative status before reading. The buffer can be reused across calls.
