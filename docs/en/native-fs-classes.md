# Filesystem classes (@fs)

[Português (Brasil)](../pt-br/native-fs-classes.md)

The `@fs` library exposes a convenient `Fs` class for common file and directory operations, `FileInfo` for metadata, and the managed `File` class for streaming I/O. Earlier bounded `read_text_bounded`, `write_text_atomic`, `list_sorted` and `join_path` stay available on freestanding native, VM and Rust where documented.

Scalar Fs methods use real host filesystem APIs in managed native AOT, VM/JIT, and generated Rust. The managed `File` and binary `Buffer` methods use Astra's explicit service runtime, not a freestanding binary or an implicit transpilation. Use the appropriate mode for the same source file:

```sh
mikasa run --services examples/native/fs_classes.mika
mikasa run --backend vm examples/native/fs_classes.mika
mikasa run --backend rust examples/native/fs_classes.mika
```

## Write and inspect

Run this example only in a new disposable directory. All file operations return actual results.

```mikasa
import { Fs } from @fs

func main() {
    println(Fs::write_text("hello.txt","hello") == 5)
    println(Fs::append_text("hello.txt","!") == 1)
    info = Fs::stat("hello.txt")
    println(info.is_file() && info.size == 6)
}
```

## API

| Method | Result |
| --- | --- |
| `Fs::stat(path)` | FileInfo (code, kind, size, modified_ns; non-following symlink metadata) |
| `Fs::exists(path)` | bool, false on error; use stat for details |
| `Fs::mkdir(path, recursive)` | 0 on success; recursive controls creating parents |
| `Fs::write_text(path, text)` | UTF-8 bytes written; create or truncate |
| `Fs::append_text(path, text)` | UTF-8 bytes appended; create if absent |
| `Fs::copy(source, target)` | Bytes copied; exclusive new destination, never overwrites |
| `Fs::rename(source, target)` | 0; OS-specific replacement semantics |
| `Fs::remove_file(path)` | 0; removes one file |
| `Fs::remove_dir(path)` | 0; nonrecursive removal only |
| `info.valid(), is_file(), is_directory(), is_symlink()` | bool |
| `Fs::read_bytes(path, limit)` | Astra managed Buffer, invalid handle on I/O failure or limit exceeded |
| `Fs::write_bytes(path, buffer)` | Astra managed bytes written |
| `Fs::list_into(path, buffer)` | Astra sorted NUL-separated UTF-8 entry names; byte count |

Status -1 invalid, -2 not found, -3 permissions, -4 already exists, -5 I/O, -6 capacity, -7 invalid handle, -9 limit, -10 encoding. Metadata code 0 means success, otherwise fields are not meaningful. Metadata kind 1 regular, 2 directory, 3 symlink, 0 other. Unavailable modification time is min i64. Paths up to 32 KiB; text writes and binary reads have no fixed size cap, and read_bytes reserves only what the file holds; the shared Buffer allocation limit still applies, including failures when its pool is exhausted. Copy uses efficient OS file transfers where supported; a failed copy may leave a partial new target. For atomic replacement use `write_text_atomic`, rather than a truncate/write.

## Binary file buffers

```mikasa
import { Fs } from @fs
import { Buffer } from @buffer

func main() {
    payload = Buffer::from_bytes([0,255,1,66])
    println(Fs::write_bytes("sample.bin",payload))
    payload.free()
    output = Fs::read_bytes("sample.bin",64)
    if output.valid() {
        println(output.get(1))
        output.free()
    }
}
```

On Astra, [binary round trip](../../examples/native/fs_bytes.mika) demonstrates bounded reads, overflow rejection, and sorted names. [Scalar fixture](../../examples/native/fs_classes.mika) uses the same source on native/VM/Rust. See [full I/O API](native_services_io.md) for independent stream handles, read/write/seek/flush/sync, processes and standard streams. These APIs have normal host authority; they are not a sandbox.

## Exact records and file cursor

`File.read_exact_into(buffer)` and `read_exact_into_at(buffer,index,count)` perform one service
call, returning the byte count or -6 on unexpected EOF. An incomplete record advances
the file cursor by bytes actually read but leaves the entire destination unchanged.
`read_into_at` and `write_from_at` now reject negative/out-of-range indices and stale buffers
before touching the file. `File.rewind()`, `seek_end(delta)`, `write_text(text)`, and
`info() -> FileInfo` simplify cursor movement, text writing, and metadata on an open handle.
The [executable fixture](../../examples/native/io_exact.mika) checks an incomplete
record, unchanged destination, cursor, metadata and exact subrange read. These File methods
use the checked service runtime, not freestanding AOT or generated Rust.
