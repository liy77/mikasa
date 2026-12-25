# @path: lexical filesystem paths

[Português (Brasil)](../pt-br/native-path.md) · [Repository reference](../native-path.md).

`@path` provides lexical UTF-8 path operations. It does not open files, resolve
symlinks, consult the current directory, or grant filesystem access.

```mika
import { Path } from @path
func main() {
    file = Path::join("assets", "café.png")
    println(Path::fileName(&file)) // café.png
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
| `basename(path)` / `fileName(path)` | Last normal filename, empty when absent |
| `stem(path)` | Filename without its last extension |
| `extension(path)` | Extension without dot; empty when absent |
| `isAbsolute(path)` / `isRelative(path)` | Host lexical classifier |
| `separator()` | Host separator |

`joinInto(base,child,output)`, `normalizeInto(path,output)`,
`parentInto`, `basenameInto`, `stemInto`, `extensionInto` write to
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
