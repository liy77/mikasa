# Native byte streams in Astra

[Português (Brasil)](../pt-br/astra-native-streams.md)

These operations are available on the **native Linux x86-64** backend. Astra emits an ELF directly; the program runs without Cargo, rustc, libc, a subprocess or the VM. The language still has no raw pointers: the program indexes a private, initially zeroed byte bank of exactly **1 MiB**. Functions share the bank within the process, but each run starts with its own. There are no borrowed slices or references that can outlive a call. The bank is writable and non-executable.

An entire `(offset, len)` range must fit in the bank. Only a zero-length range can start at index 1048576. Bounds are checked before accessing memory or asking the kernel to read or write it. An out-of-bounds argument terminates the process with status 2, as does an open, read or write failure. Do not confuse end of input with an error: a successful read asks the kernel for up to `len` bytes and returns the number actually read. When `len > 0`, zero means end of input.

| Operation | Result |
| --- | --- |
| `native_argc()` | Number of arguments, excluding the program name. |
| `native_arg_load(index, offset, limit)` | Copies an argument into the bank and returns its byte length without a terminator. Exceeding the limit is an error. |
| `native_open_arg(index)` | Opens the argument as a read-only file path and selects it as input, closing the previously selected file if any. |
| `native_read(offset, len)` | Reads up to `len` bytes from the selected input, or stdin if no file is selected. |
| `native_byte_get(offset)` | Returns the byte as an integer from 0 to 255. |
| `native_byte_set(offset, byte)` | Writes an integer from 0 to 255. |
| `native_move(dest, src, len)` | Copies a range within the bank, including overlapping ranges. |
| `native_write(offset, len)` | Writes to stdout, retrying partial writes. |
| `native_exit(status)` | Exits immediately with status 0 to 255. |

All arguments are `int`. These names denote backend operations, not VM libraries; neither the JIT nor the transpiler supports them. In `#[needs(...)]`, reading arguments requires `env`, opening a file requires `fs` and `env`, and exiting requires `process`. Reading, writing and accessing the bank require `io`. None of these operations is allowed in `Pure<T>`. This checks declared effects; it does not restrict which files the process can read on the operating system.

[`grep.mika`](../../examples/native/grep.mika) uses these operations to search text incrementally while preserving original output bytes. It sends complete lines directly from the read buffer and saves a fragment only when a line spans reads. See [how to build and use the example](astra-utilities.md#standalone-grep-written-in-mikasa).
