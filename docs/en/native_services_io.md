# @io library: I/O, files and processes

[Português (Brasil)](../pt-br/native_services_io.md) · [Repository reference](../native_services_io.md)

The `@io` library provides binary files with multiple handles, directories, environment overlays, subprocesses and standard streams. It runs in the interpreter, ownership-checked VM, Cranelift JIT and hosted Windows PE/Linux ELF AOT, not freestanding AOT. See the [service guide](native-services.md). JIT requires the jit feature. Input and output use the checked 1 MiB binary bank: addresses are byte offsets, never pointers. UTF-8 text input has explicit byte length and cannot contain NUL, except for process manifest separators. Every signature argument and return below is int (i64). Stream reads may return fewer bytes or 0 at EOF; output capacity is explicit.

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
```

## Complete API (opcodes 200–228)

| Opcode | Signature (returns `int`) | Success |
|---|---|---|
| 200 | `file_open(path: int, length: int, flags: int)` | Positive file handle |
| 201 | `file_read(handle: int, offset: int, length: int)` | Bytes read; 0 at EOF |
| 202 | `file_write_all(handle: int, offset: int, length: int)` | Length written |
| 203 | `file_seek(handle: int, delta: int, whence: int)` | Absolute byte position |
| 204 | `file_flush(handle: int)` | 0 |
| 205 | `io_close(handle: int)` | 0 (file or process-result handle) |
| 206 | `path_metadata(path: int, length: int, offset: int, capacity: int)` | 24 bytes |
| 207 | `file_metadata(handle: int, offset: int, capacity: int)` | 24 bytes |
| 208 | `dir_create(path: int, length: int, recursive: int)` | 0 |
| 209 | `dir_list(path: int, length: int, offset: int, capacity: int)` | Byte count |
| 210 | `file_unlink(path: int, length: int)` | 0 |
| 211 | `dir_remove(path: int, length: int)` | 0 |
| 212 | `env_get(key: int, key_len: int, offset: int, capacity: int)` | Value byte length |
| 213 | `env_set(key: int, key_len: int, value: int, value_len: int)` | 0 |
| 214 | `env_unset(key: int, key_len: int)` | 0 |
| 215 | `process_run(manifest: int, length: int, timeout_ms: int)` | Positive process-result handle |
| 216 | `process_status(handle: int)` | Exit code, or -256 if terminated on Unix |
| 217 | `process_stdout(handle: int, stream_offset: int, offset: int, capacity: int)` | Bytes copied from stdout |
| 218 | `process_stderr(handle: int, stream_offset: int, offset: int, capacity: int)` | Bytes copied from stderr |
| 219 | `file_sync(handle: int)` | 0 |
| 220 | `file_set_len(handle: int, length: int)` | 0 |
| 221 | `file_rename(old_path: int, old_length: int, new_path: int, new_length: int)` | 0 |
| 222 | `process_output_len(handle: int, stream: int)` | Captured stream length |
| 223 | `process_run_with_input(manifest: int, length: int, input_descriptor: int, timeout_ms: int)` | Positive process-result handle |
| 224 | `stdin_read(offset: int, capacity: int)` | Bytes read; 0 at EOF |
| 225 | `stdout_write(offset: int, length: int)` | Length written |
| 226 | `stderr_write(offset: int, length: int)` | Length written |
| 227 | `stdout_flush()` | 0 |
| 228 | `stderr_flush()` | 0 |

## File modes, buffers and metadata

Open flags are additive: read=1, write=2, append=4, truncate=8, create=16,
exclusive create=32. At least read or write is required; mutation flags require
write, append and truncate are mutually exclusive. For example, 35 means
read + write + exclusive create (fails if the path already exists). Seek
origin 0 means absolute (nonnegative), 1 current position, 2 end.

`file_read` can return fewer bytes than capacity; loop until the required
quantity or EOF. `file_write_all` attempts the complete write; on error some
bytes may already have been written. `file_flush` is a file API flush, not a
durability guarantee (there is no extra service buffer); `file_sync` requests
data and metadata durability from the OS. `file_set_len` truncates or extends
a file. Rename replacement, permissions and concurrent changes follow host OS
semantics; directory removal is nonrecursive.

Metadata is three little-endian signed i64 fields, occupying 24 bytes:

| Relative byte offset | Meaning |
|---|---|
| 0 | 1 regular file, 2 directory, 3 symbolic link, 0 other |
| 8 | File byte length |
| 16 | Modification time in signed Unix nanoseconds, i64::MIN if unavailable |

`path_metadata` does not follow symlinks. `dir_create` accepts recursive=0
(single directory) or 1 (create parents). `dir_list` returns sorted UTF-8
names, each terminated by one NUL, without a header or extra terminator.
Insufficient capacity returns -6 without a partial listing. Non-UTF-8 names
return -10.

### Example: binary file

Run in a writable working directory. Exclusive creation preserves an existing
file of the same name; only the newly created example file is removed.

```mika
import { buffer_write_text, buffer_set, buffer_get, buffer_read_i64 } from @buffer
import { file_open, file_write_all, file_seek, file_read, file_metadata, io_close, file_unlink } from @io

func main() {
    n = buffer_write_text(0,"native-io-example.bin")
    h = file_open(0,n,35)
    if h <= 0 {
        println(h)
        return
    }
    buffer_set(128,0)
    buffer_set(129,255)
    println(file_write_all(h,128,2))
    println(file_metadata(h,256,24))
    println(buffer_read_i64(256 + 8))
    println(file_seek(h,0,0))
    count = file_read(h,128,2)
    if count == 2 {
        println(buffer_get(128))
        println(buffer_get(129))
    }
    println(io_close(h))
    println(file_unlink(0,n))
}
```

## Environment overlay

Reads inherit the host environment by default. Overrides and removals belong to
one logical execution, not the global host process. Subprocesses launched by
that execution inherit the overlay. ASCII keys are normalized to uppercase on
Windows. The limit is 1024 overrides, 64 KiB per key/value pair. Keys cannot be
empty or contain an equals sign or NUL. Empty values differ from absent keys.

### Example: environment and binary stdout

```mika
import { buffer_write_text } from @buffer
import { env_set, env_get, env_unset, stdout_write, stdout_flush } from @io

func main() {
    key_len = buffer_write_text(0,"MIKASA_EXAMPLE")
    val_len = buffer_write_text(128,"hello")
    if env_set(0,key_len,128,val_len) == 0 {
        n = env_get(0,key_len,256,64)
        if n >= 0 {
            stdout_write(256,n)
            stdout_flush()
        }
        env_unset(0,key_len)
    }
}
```

## Subprocesses and standard streams

The manifest is UTF-8: executable followed by zero or more explicit arguments
separated by NUL bytes. A trailing NUL denotes an empty final argument, not a
terminator. Manifest length is at most 65,536 bytes. No implicit shell is
inserted; Windows requires an explicit .exe or .com extension to reject
implicit batch-file execution. Program resolution and working directory follow
the host OS. Operation 215 closes stdin; operation 223 supplies finite input.

Execution is synchronous, with a 1–60,000 ms timeout starting after spawn. On
timeout or excess output the service attempts to kill and reap the direct child,
but does not manage its descendant process tree. Captured stdout and stderr are
independent binary streams; read them by byte offset using `process_stdout`
and `process_stderr`. Use `process_output_len` with stream 0 for stdout or 1
for stderr. Combined capture is capped at 8 MiB per result and 32 MiB across all
live results. Capture uses private temporary files, checked periodically and
bounded when read; this is not a hard disk quota. Cleanup is best effort.
Windows exit codes are nonnegative unsigned 32-bit; -256 specifically means
termination without an exit code on Unix, not an ordinary service error.

For `process_run_with_input` the stdin descriptor is two little-endian
signed i64 fields: at relative offset 0 the byte bank source offset; at offset
8 the byte length. Capacity is limited to the 1 MiB bank. Input is written to a
temporary file before spawn, positioned at zero; a child that ignores stdin
cannot deadlock a pipe writer. EOF follows the finite input.

Operations 224–228 access the host process's real standard streams. In hosted
AOT these are the broker's streams, not the guest's private protocol pipe.
`stdin_read` blocks until input, EOF or an OS error; it has no per-read deadline,
and the AOT outer deadline does not guarantee cancellation of a blocked broker
call. Writes can partially succeed on an OS error. Explicit flush releases
buffered output. Redirected files and pipes support binary bytes, but a real
Windows console may require UTF-8. No new terminal is opened.

### Example: explicit executable, argument, finite stdin and captured stdout

The current executable is the Astra host when invoked through the commands
above. This example requests its harmless version output; the finite input is
supplied even if the chosen program does not consume it. No shell is used.

```mika
import { buffer_write_text, buffer_set, buffer_write_i64 } from @buffer
import { current_exe } from @system
import { process_run_with_input, process_status, process_stdout, io_close, stdout_write, stdout_flush } from @io

func main() {
    n = current_exe(0,4096)
    if n <= 0 { return }
    buffer_set(n,0)
    arg_len = buffer_write_text(n + 1,"--version")
    body_len = buffer_write_text(8192,"example input")
    buffer_write_i64(9000,8192)
    buffer_write_i64(9008,body_len)
    h = process_run_with_input(0,n + 1 + arg_len,9000,3000)
    if h > 0 {
        println(process_status(h))
        copied = process_stdout(h,0,16384,4096)
        if copied > 0 {
            stdout_write(16384,copied)
            stdout_flush()
        }
        io_close(h)
    } else {
        println(h)
    }
}
```

## Handles, errors and limits

Handles are monotonically increasing positive i64 values within one execution.
At most 1024 resources can be live; stale and wrong-type handles are rejected.
Close each file and process-result handle with `io_close`; dropping the
execution releases its live resources. Handles are not OS descriptors or global
IDs. Expected errors return these integer statuses:

| Code | Meaning |
|---|---|
| -1 | Invalid arguments or bank range |
| -2 | Missing path or environment key |
| -3 | Permission denied |
| -4 | Already exists |
| -5 | Other OS I/O failure |
| -6 | Insufficient output capacity |
| -7 | Missing, stale or wrong-type handle |
| -8 | Subprocess timeout |
| -9 | Service limit or unrepresentable value |
| -10 | Invalid UTF-8 |

Unknown opcodes trap. Use only trusted programs: this service grants host I/O,
not a filesystem or subprocess sandbox. Guarded execution does not authorize
these operations, and Pure functions cannot access the gateway. The local
loopback composition example also tests file, environment and binary I/O
across the supported execution modes.

## High-level API

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

- `file_open_path(path: &str, flags: int) -> int`
- `file_read_into(handle: int, data: Buffer) -> int`
- `file_write_from(handle: int, data: Buffer) -> int`
- `file_unlink_path(path: &str) -> int`
- `dir_create_path(path: &str, recursive: int) -> int`
- `stdout_write_from(data: Buffer) -> int`
- `stdin_read_into(data: Buffer) -> int`
- `env_get_into(key: &str, data: Buffer) -> int`
- `env_set_text(key: &str, value: &str) -> int`
- `write_file_buffer(path: &str, data: Buffer) -> int`

```mika
import { Buffer } from @buffer
import { write_file_buffer } from @io
func main() {
    content = Buffer::from("hello")
    println(write_file_buffer("example.txt",content))
    content.free()
}
```
