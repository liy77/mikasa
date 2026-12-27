# @io library: I/O, files and processes

[Português (Brasil)](../pt-br/native_services_io.md) · [Repository reference](../native_services_io.md)

The `@io` library provides binary files with multiple handles, directories, environment overlays, subprocesses and standard streams. It runs in the interpreter, ownership-checked VM, Cranelift JIT and hosted Windows PE/Linux ELF AOT, not freestanding AOT. See the [service guide](native-services.md). JIT requires the jit feature. Input and output use the checked byte bank (1 MiB direct area plus 31 MiB managed pool): addresses are byte offsets, never pointers. UTF-8 text input has explicit byte length and cannot contain NUL, except for process manifest separators. Every signature argument and return below is int (i64). Stream reads may return fewer bytes or 0 at EOF; output capacity is explicit.

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
```

## Complete API (opcodes 200–230)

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
| 229 | `file_copy(source: int, source_length: int, target: int, target_length: int)` | Bytes copied; destination must not exist |
| 230 | `stdin_pending()` | Bytes available in a pipe; 0 when idle. Returns 1 as a readiness signal for EOF or redirected files. Terminals are not polled. Consume this stream only with `stdin_read`/`stdin_read_into`; do not mix with buffered stdio line reads. |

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

### Example: binary file with File and Buffer

Run in a disposable, empty writable directory. `File::open_exclusive` never overwrites an existing file; it writes and reads managed binary Buffers and removes only its own new file.

```mika
// Use an empty writable directory; never overwrite an existing file.
import { File } from @io
import { Buffer } from @buffer

func main() {
    file = File::open_exclusive("buffer-example.bin")
    if !file.valid() { println(file.status()) return }
    data = Buffer::from_bytes([0,255,65,66])
    println(file.write_from(data) == data.length())
    println(file.seek(0,0) == 0)
    received = Buffer::alloc(data.length())
    println(file.read_into(received) == 4 && received.get(1) == 255)
    data.free()
    received.free()
    println(file.close() == 0)
    println(File::remove("buffer-example.bin") == 0)
}
```

Runnable file: [file_buffer_roundtrip.mika](../../examples/native/file_buffer_roundtrip.mika). Five checks print `true`.

## Environment overlay

Reads inherit the host environment by default. Overrides and removals belong to
one logical execution, not the global host process. Subprocesses launched by
that execution inherit the overlay. ASCII keys are normalized to uppercase on
Windows. The limit is 1024 overrides, 64 KiB per key/value pair. Keys cannot be
empty or contain an equals sign or NUL. Empty values differ from absent keys.

### Example: environment and binary stdout with Buffer

The managed functional environment helpers accept text keys and Buffer storage; stdout receives only the exact initialized data. The logical environment overlay is discarded at execution teardown.

```mika
import { Buffer } from @buffer
import { env_set_text, env_get_into, stdout_write_from, stdout_flush } from @io

func main() {
    if env_set_text("MIKASA_EXAMPLE","hello") == 0 {
        result = Buffer::alloc(64)
        n = env_get_into("MIKASA_EXAMPLE",result)
        if n >= 0 {
            result.truncate(n)
            stdout_write_from(result)
            stdout_flush()
        }
        result.free()
    }
}
```

Runnable file: [env_buffer_example.mika](../../examples/native/env_buffer_example.mika). Prints `hello`.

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
8 the byte length. Capacity must fit the direct area or live managed buffer. Input is written to a
temporary file before spawn, positioned at zero; a child that ignores stdin
cannot deadlock a pipe writer. EOF follows the finite input.

Operations 224–228 access the host process's real standard streams. In hosted
AOT these are the broker's streams, not the guest's private protocol pipe.
`stdin_read` blocks until input, EOF or an OS error; it has no per-read deadline,
and the AOT outer deadline does not guarantee cancellation of a blocked broker
call. Writes can partially succeed on an OS error. Explicit flush releases
buffered output. Redirected files and pipes support binary bytes, but a real
Windows console may require UTF-8. No new terminal is opened.

### Example: Process and finite Buffer input

Run the current trusted Astra host executable with explicitly supplied `--version` argument and finite stdin. The manifest is UTF-8 executable + NUL + argument, stored in a Buffer. No shell is used. `Process` exposes status and captured stdout.

```mika
import { Process } from @io
import { System } from @system
import { Buffer } from @buffer

func main() {
    executable = System::executable_path()
    n = executable.byte_len()
    manifest = Buffer::alloc(n+10)
    manifest.write(executable,0)
    manifest.set(n,0)
    manifest.write("--version",n+1)
    input = Buffer::from("finite input")
    process = Process::run_buffer_with_input(manifest,input,5000)
    manifest.free()
    input.free()
    if !process.valid() { println(process.status()) return }
    println(process.status())
    output = Buffer::alloc(4096)
    copied = process.stdout(output,0)
    if copied > 0 {
        output.truncate(copied)
        println(output.to_string())
    }
    output.free()
    process.close()
    return
}
```

Runnable file: [process_buffer_example.mika](../../examples/native/process_buffer_example.mika). Prints exit status `0` and Astra version.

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

## Managed procedural helpers (compatibility)

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

- `file_open_path(path: &str, flags: int) -> int`
- `file_read_into(handle: int, data: Buffer) -> int`
- `file_write_from(handle: int, data: Buffer) -> int`
- `file_unlink_path(path: &str) -> int`
- `dir_create_path(path: &str, recursive: int) -> int`
- `stdout_write_from(data: Buffer) -> int`
- `stdin_read_into(data: Buffer) -> int`
- `stdin_pending() -> int`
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

## Managed File and Process classes

Import File and Process from @io; File is also a named export of @fs. They provide the same real checked OS service on VM, owned VM, optional JIT and broker-backed PE/ELF AOT, without requiring byte offsets. Import Buffer from @buffer. Existing functions and their status codes remain available.

Both File and Process hold one service handle; independent opens/runs create independent resources. Copying an object aliases its handle; close invalidates its aliases. There is no automatic RAII close: call close exactly once for each successfully opened resource. An unsuccessful constructor preserves its negative error in status(); valid() is false. On a previously closed resource, valid() is false and status() is -7.

### File

All methods return int status or byte count except constructors and valid(). The handle belongs to the ordinary file service, not a file descriptor.

| Method | Arguments | Result |
| --- | --- | --- |
| File::open | path: &str, flags: int | File using raw flags described above |
| File::open_read | path: &str | File; read-only (1) |
| File::open_write | path: &str | File; write/create/truncate (26), overwrites existing contents |
| File::open_append | path: &str | File; write/append/create (22) |
| File::open_exclusive | path: &str | File; read/write/exclusive create (35), existing file is preserved |
| File::remove | path: &str | 0 on unlink; negative on failure |
| valid | none | bool; validates seekable open resource |
| status | none | 0 for a valid seekable file; original open error or live probe error otherwise |
| read_into | data: Buffer | Bytes read, possibly 0 at EOF |
| read_into_at | data: Buffer, index: int, count: int | Bytes read into checked buffer subrange |
| write_from | data: Buffer | Bytes written (entire input on success) |
| write_from_at | data: Buffer, index: int, count: int | Bytes written from checked subrange |
| seek | delta: int, whence: int | Absolute byte position; 0=start, 1=current, 2=end |
| position | none | Current byte position, without advancing |
| flush | none | 0 on success; not a durability guarantee |
| sync | none | 0 on OS synchronization success |
| set_length | length: int | 0 on truncation or extension |
| metadata_into | output: Buffer | 24 bytes using the metadata layout above |
| close | none | 0; invalidates that handle and its copies |

The status/valid probe is seek-relative-zero: it is intended for regular seekable files and does not change their offset. A special non-seekable stream can fail this probe. The read/write methods preserve the Buffer's allocated length: use the returned count, and read or write only the intended subrange. The File API preserves the raw service's partial read and write-error semantics. Invalid Buffer handles and out-of-range subranges are checked by Buffer (and may trap); a failed File open returns its original negative error without accessing the Buffer.

### Process

Process is a completed subprocess result, not a live process object or PID. Each constructor synchronously starts and waits for an actual executable with the timeout and output limits above. No shell is added. The manifest is UTF-8 executable and arguments separated by NUL, not a shell command or JSON. A Buffer manifest can represent the same bytes exactly. No implicit quoting, argument splitting or batch-file execution occurs. For process stdin, the WithInput variants send finite Buffer contents and then EOF.

| Method | Arguments | Result |
| --- | --- | --- |
| Process::run | manifest: &str, timeout_ms: int | Process result or stored negative service error |
| Process::run_buffer | manifest: Buffer, timeout_ms: int | Same result, binary-safe manifest bytes |
| Process::run_with_input | manifest: &str, input: Buffer, timeout_ms: int | Result with finite stdin |
| Process::run_buffer_with_input | manifest: Buffer, input: Buffer, timeout_ms: int | Same with manifest Buffer |
| valid | none | bool, whether the captured result handle still exists (not whether exit code is 0) |
| status | none | Exit code; -256 for Unix termination without exit code; negative service error on failure |
| stdout_len | none | Captured stdout byte count |
| stderr_len | none | Captured stderr byte count |
| stdout | output: Buffer, stream_offset: int | Bytes copied from stdout |
| stderr | output: Buffer, stream_offset: int | Bytes copied from stderr |
| close | none | 0; releases captured streams and invalidates aliases |

Output methods preserve Buffer capacity and copy at most that many bytes from the given stream offset. Use the returned count and explicitly decode only known UTF-8 output. The two captures can coexist and remain independently readable until their own handles are closed. There is no asynchronous spawn, wait, interactive stdin or descendant process management in this completed-result class.

### Complete example: two files and subprocess results

Run in a disposable working directory using one of the execution modes above. This checked-in example creates two files exclusively, verifies independent positions and bytes, closes their handles and removes only those created files. Then it runs two genuine subprocesses with the current host executable, passing --version as a separate argument, verifies independent result handles, and prints clock checks. See [io_objects.mika](../../examples/native/io_objects.mika).

```mika
// Use a disposable writable directory. Files are created exclusively.
import { File, Process } from @io
import { System } from @system
import { Buffer } from @buffer

func main() {
    left = File::open_exclusive("managed-file-left.bin")
    right = File::open_exclusive("managed-file-right.bin")
    if !left.valid() || !right.valid() {
        if left.valid() { left.close(); File::remove("managed-file-left.bin") }
        if right.valid() { right.close(); File::remove("managed-file-right.bin") }
        println(false)
        return
    }
    data = Buffer::from_bytes([0,255,65,66])
    println(left.status() == 0 && right.status() == 0)
    println(left.write_from(data) == 4 && right.write_from_at(data,2,2) == 2)
    println(left.position() == 4 && right.position() == 2)
    println(left.seek(0,0) == 0 && right.position() == 2)
    received = Buffer::alloc(4)
    println(left.read_into(received) == 4 && received.get(0) == 0 && received.get(1) == 255)
    println(right.seek(0,0) == 0)
    println(right.read_into_at(received,1,2) == 2 && received.get(1) == 65 && received.get(2) == 66)
    info = Buffer::alloc(24)
    println(left.metadata_into(info) == 24 && info.read_int64_le(8) == 4)
    println(left.flush() == 0 && left.sync() == 0 && right.set_length(1) == 0)
    alias = left
    println(left.close() == 0 && !alias.valid() && alias.status() == -7 && right.valid())
    println(right.close() == 0)
    println(File::remove("managed-file-left.bin") == 0 && File::remove("managed-file-right.bin") == 0)
    println(File::open_read("managed-file-left.bin").status() == -2)
    data.free()
    received.free()
    info.free()

    // Run the current host executable with one explicit argument, no shell.
    exe = System::executable_path()
    n = exe.byte_len()
    manifest = Buffer::alloc(n + 10)
    manifest.write(exe,0)
    manifest.set(n,0)
    manifest.write("--version",n+1)
    p1 = Process::run(manifest.to_string(),5000)
    input = Buffer::from("finite input")
    p2 = Process::run_buffer_with_input(manifest,input,5000)
    println(p1.valid() && p2.valid() && p1.status() == 0 && p2.status() == 0)
    output = Buffer::alloc(256)
    count = p1.stdout(output,0)
    println(count > 0 && count == p1.stdout_len() && p1.stderr_len() == 0)
    println(p1.close() == 0 && !p1.valid() && p1.status() == -7 && p2.valid())
    println(p2.stdout(output,0) > 0 && p2.close() == 0)
    println(Process::run("",1000).status() == -1)
    manifest.free()
    input.free()
    output.free()

    stamp = System::monotonic_nanos()
    println(System::sleep_millis(1) == 0 && System::monotonic_nanos() >= stamp)
    println(System::process_id() > 0 && System::available_parallelism() > 0)
    println(System::platform().byte_len() > 0 && System::architecture().byte_len() > 0)
}
```
