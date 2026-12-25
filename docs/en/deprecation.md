# Deprecation annotations (@deprecated)

[Português (Brasil)](../pt-br/deprecation.md)

Mark an existing API as discouraged without removing it or changing its runtime behavior. Use `@deprecated`, `@deprecated()`, or `@deprecated("replacement message")`. The message is optional; a message must be a single-line string literal of at most 4,096 bytes, not a runtime expression.

```mika
@deprecated("Use b instead")
func int a() {
    return 1
}

func int b() {
    return 2
}

class Test {
    @deprecated("Use new prop instead")
    old: int;
    new_value: int;
}

func main() {
    println(a())
    t = Test { old: 1, new_value: 2 }
    println(t.old)
    println(b())
}
```

The compiler warns at the actual reference, not merely when reading the declaration. The example continues to run. A field initializer also constitutes a use of that field. Warnings are emitted on stderr while running or compiling a source program; regular output stays on stdout. `mikasa check` includes the warnings in its report; the explicit `--deny-warnings` mode may reject warnings. An annotation does not change visibility, permissions, generated object layout, or availability of the old API.

Supported declaration forms in the ordinary Mikasa source profile include free functions, classes, structs, traits, type aliases, enum declarations and variants, class fields/methods/constructors, impl methods, explicit named import bindings, and parsed local/global bindings and parameters. Declaration metadata is source-only; native AOT, VM, JIT, and the Rust emitter consume the same byte-preserving masked source.

For public APIs in another local file, name the export explicitly:

```mika
// helpers.mika
@deprecated("Use next instead")
pub func int previous() { return 1 }

pub func int next() { return 2 }
```

```mika
// main.mika
import { previous as legacy, next } from helpers
func main() {
    println(legacy())
    println(next())
}
```

The warning for `legacy()` carries the remote message. A local binding with the same spelling as a deprecated global is not that declaration. A field with the same spelling on a different class is not that field. The language server marks resolved deprecated references with a warning and deprecated tag, provides explanatory hover text at those references, and tags deprecated named/member completion candidates when the owner is known.

This is advisory, not an alternate type checker: unsupported or ambiguous expressions, dynamically inferred receiver types, unsupported declarations in backend-specific profiles, external Rust/C symbols and source not present in a replayed artifact are not guaranteed to have deprecation diagnostics. An invalid annotation target or malformed argument fails syntax validation rather than silently pretending to be supported. Frozen-source capture/replay, source locks, watched builds and guarded mode never reopen ambient project imports for these warnings. Live-source diagnostics inspect at most 64 explicit imports, 2 MiB per regular file and 8 MiB total. Compiled native executables do not re-run a source diagnostic pass at runtime.
