# Standard library coverage in Native AOT

[Português (Brasil)](../pt-br/aot-stdlib-coverage.md) · [Direct Rust imports](precise-stdlib.md)

Mikasa Native is the primary execution route for Mikasa. Its own checked
standard library makes common systems, data and application operations available
without generating Rust. This table identifies the available AOT profile for each
module; it is not a claim that arbitrary Rust traits, generics, pointers or ABIs
are supported. Direct Rust imports provide actual Rust modules through Cargo as an optional
interoperability route.

- **Standalone AOT:** the generated PE/ELF program performs the operation
  without a running Astra interpreter or broker.
- **Hosted AOT:** actual PE/ELF code calls bounded host services. The broker or
  an explicit external renderer/device may be required; no silent VM fallback.
- **Language / pending:** use existing language constructs or the linked
  route; importing an unsupported name is not emulated.

| Module names | AOT availability and actual scope |
| --- | --- |
| @path | Hosted [lexical paths and PathBuf](native-path.md): independent owned handles, mutation, copying and components. Not Rust OsStr or borrowed Path. |
| @time | [Direct-native clocks, Duration, Instant and SystemTime](native-time.md). |
| @collections, @iter, @slice | [Native scalar collections and iterators](native-collections.md); typed lanes and bounded source helpers, not arbitrary closure iterators. |
| @fs, @io, @env | [Filesystem/I/O](native-fs-classes.md) and [native I/O](native_services_io.md); @env aliases the checked host environment API. Standalone byte-bank I/O uses its documented [specific API](astra-native-streams.md). |
| @thread, @mpsc, @sync, @atomic | [Direct x64 named threads, channels, synchronization and atomics](concurrency.md); arbitrary Rust types and Ordering enum remain Rust-backed. |
| @process | [Hosted process and command API](native-process.md) with explicit process operations. |
| @net | [Native networking](native_services_net.md); host services and separate standalone socket subset. |
| @system, @os, @arch | Hosted [System](native_services_system.md), [platform classes](system-platform-classes.md) and [CPU](native-cpu.md). Thirty target-gated ABI queries are real host calls, not arbitrary platform syscalls. |
| @mem, @ptr, @alloc | [Standalone, checked memory layout and logical byte vectors](native-memory.md); not raw machine addresses or global allocators. |
| @rc, @cell, @borrow | [Hosted managed i64 ownership and checked borrow leases](native-shared-int.md); no arbitrary generic Rc or Rust lifetime equivalence. |
| @cmp, @num, @convert | [Portable checked scalar operations](stdlib-numeric.md). |
| @hash, @str, @string, @char, @ascii | [Portable text and checksums](portable-text.md): byte/Unicode scalar validation, parsing, noncryptographic checksums. |
| @array, @vec, @option, @result, @default, @ops | [Portable value and container helpers](portable-std.md); supported scalar and vector lanes, not unrestricted Rust generic types. |
| @task, @future | [Hosted Task/Promise operations](native_services_tasks.md); not arbitrary Rust Future, executors, or Pin. |
| @fmt, @primitive, @error, @panic | [Portable scalar formatting to UTF-8 bytes, bounds/classification, explicit error codes and checked fatal termination](portable-std.md). No generic formatting/error traits or Rust panic unwinding. |
| @any, @marker, @pin | Direct Rust imports expose actual Rust modules; arbitrary type erasure, marker traits, pinning and primitive-name module are not implemented as native library modules. |
| @backtrace, @hint | Full native backtraces and compiler hint intrinsics remain separate work; no no-op hints. |

Use the exact AOT examples linked above, and choose the target/profile explicitly.
Do not substitute a Cargo build for a standalone or hosted AOT test. For
more Rust capabilities in direct Rust imports, an ordinary Rust use path is also available.
