# Rust standard library imports in Precise Mikasa

[Português (Brasil)](../pt-br/precise-stdlib.md)

A project with `syntax = "precise"` uses the Rust compiler and Cargo. Named
imports in this dialect are direct Rust `use` paths, not reimplementations
of Rust libraries. Rust resolves public names, generics, lifetimes, target
configuration and stable/unstable availability.

```mikasa
import { File } from @fs
import { Path, PathBuf } from @path
import { HashMap } from @collections
import { Arc, Mutex } from @sync
import { AtomicU64, Ordering, fence } from @atomic
import { Duration } from @time
import { c_void, c_long as CLong } from @c
```

Named imports allow aliases and multiline lists. Rust's compiler rejects
nonexistent or private names. For other paths, nested or glob imports, use
ordinary Rust `use` syntax.

| Mikasa names | Rust modules |
| --- | --- |
| @c, @ffi | std::ffi |
| @atomic, @mpsc, @sync | std::sync::atomic, std::sync::mpsc, std::sync |
| @path, @time, @collections, @fs, @io, @thread, @process, @env | corresponding std modules |
| @fmt, @mem, @ptr, @cmp, @net, @os, @rc, @cell | corresponding std modules |
| @hash, @iter, @str, @string, @borrow, @ops, @any, @num | corresponding std modules |
| @error, @char, @slice, @vec, @convert, @marker, @panic, @array | corresponding std modules |
| @alloc, @arch, @ascii, @backtrace, @default, @future, @hint | corresponding std modules |
| @option, @pin, @primitive, @result, @task | corresponding std modules |

`@uikit` is a separate linked-host mapping: Precise supports
`desktop_glass` and `SignalBridge` from `mui_runtime::native`. Cargo must
provide a compatible Mocida `mui-runtime` dependency. These symbols are
not simulated by the Astra renderer process.

The ordinary Mikasa VM, standalone Native AOT, service-backed AOT and
generated Rust profiles have their own documented native library APIs.
For example, the Astra `@path` API uses checked lexical operations rather
than borrowed Rust `Path`, and the Astra `@c` broker supports only its
documented homogeneous scalar signatures. Precise mappings do not add new
standalone AOT capabilities or imply identical APIs across profiles.

[AOT standard library coverage](aot-stdlib-coverage.md).
