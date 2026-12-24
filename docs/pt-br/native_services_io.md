# Managed native I/O service ABI (200–228)

[English](../en/native_services_io.md)

Referência técnica do ABI compartilhado pelo VM, JIT e AOT hospedado. Consulte o [guia em português](native-services.md) para execução, banco binário, limites e exemplos; os identificadores e descritores abaixo são mantidos iguais ao contrato do runtime.

The service receives four signed 64-bit arguments and a mutable byte bank. It
provides a common runtime for Astra backends that wire this gateway. This
document describes the service contract, not standalone PE/ELF support.
Addresses are byte offsets in the bank, never raw pointers. Unused arguments
are reserved; callers must pass zero. Input text is UTF-8 with explicit byte
length (no embedded NUL). All output buffers are validated with checked
arithmetic; insufficient capacity is an error except for stream reads, which
may return a shorter count or zero at EOF. Binary file data and subprocess
output are not decoded as text.

| Op | Arguments | Success |
|---|---|---|
| 200 open | path offset, length, flags, 0 | file handle |
| 201 read | handle, destination, capacity, 0 | bytes read, 0 EOF |
| 202 write_all | handle, source, length, 0 | bytes written |
| 203 seek | handle, signed delta, origin, 0 | absolute position |
| 204 flush | handle, 0, 0, 0 | 0 |
| 205 close | handle, 0, 0, 0 | 0 (file or process result) |
| 206 path_metadata | path offset, length, destination, capacity | 24 |
| 207 file_metadata | handle, destination, capacity, 0 | 24 |
| 208 mkdir | path offset, length, recursive (0 or 1), 0 | 0 |
| 209 listdir | path offset, length, destination, capacity | bytes written |
| 210 unlink | path offset, length, 0, 0 | 0 |
| 211 rmdir | path offset, length, 0, 0 | 0, empty directory only |
| 212 env_get | key offset, length, destination, capacity | value length |
| 213 env_set | key offset, length, value offset, length | 0 |
| 214 env_unset | key offset, length, 0, 0 | 0 |
| 215 process_run | manifest offset, length, timeout milliseconds, 0 | process-result handle |
| 216 process_status | handle, 0, 0, 0 | exit status |
| 217 stdout_read | handle, stream offset, destination, capacity | bytes read |
| 218 stderr_read | handle, stream offset, destination, capacity | bytes read |
| 219 sync_all | file handle, 0, 0, 0 | 0 |
| 220 set_len | file handle, new length, 0, 0 | 0 |
| 221 rename | old path offset, length, new path offset, length | 0 |
| 222 output_len | process handle, stream (0 stdout / 1 stderr), 0, 0 | capture length |
| 223 process_run_with_input | manifest offset, length, stdin descriptor offset, timeout milliseconds | process-result handle |
| 224 stdin_read | destination offset, capacity, 0, 0 | bytes read, 0 EOF |
| 225 stdout_write | source offset, length, 0, 0 | bytes written |
| 226 stderr_write | source offset, length, 0, 0 | bytes written |
| 227 stdout_flush | 0, 0, 0, 0 | 0 |
| 228 stderr_flush | 0, 0, 0, 0 | 0 |

Open flags are additive: read=1, write=2, append=4, truncate=8, create=16,
exclusive create=32. At least read or write is required; mutation flags require
write, append and truncate are mutually exclusive. Seek origin 0 means
absolute (nonnegative), 1 current position, 2 end. Write uses write_all;
on error, some bytes may already have been written. Flush is the file API's
flush (the service does not maintain an extra userspace buffer); sync_all
requests durability from the OS. Filesystem permissions, rename replacement,
and concurrent file mutation follow the host OS. No recursive removal.
Metadata is three little-endian i64 fields: kind (1 regular file, 2 directory,
3 symbolic link, 0 other), byte length, modification time in signed Unix
nanoseconds (i64::MIN if the host cannot provide it). Path metadata does not
follow symlinks. listdir emits sorted UTF-8 names, each terminated by NUL,
with no header or extra terminator. No partial listing on capacity error.
Non-UTF-8 directory names return encoding error.

Environment reads inherit the host environment by default. Overrides and
removals belong to one IoState (logical program), not global Rust host process
state; child processes launched by that state inherit the overlay. On Windows
ASCII keys are normalized to uppercase. Up to 1024 overrides, 64 KiB per
key/value pair. Empty values are distinct from absent keys.

Process manifests encode the executable followed by zero or more explicit
arguments, separated by NUL (a trailing NUL denotes an empty final argument).
No shell is inserted; operation 215 closes stdin and operation 223 supplies finite binary stdin. Windows requires an explicit
.exe or .com suffix to avoid implicit batch-file interpretation. Program
resolution and child working directory follow the OS/runtime. Execution is
synchronous, with a 1–60,000 ms timeout. On timeout or excess output the
service attempts to kill and reap the direct child; it does not manage
descendant process trees. The timeout starts after spawn. Captured stdout
and stderr are binary, independent, seekable byte streams, with a combined
8 MiB per result and 32 MiB total across live results. Capture uses private
temporary files, checked periodically during execution and bounded when read;
the polling limit is not a hard disk quota. Cleanup is best effort (e.g.
descendants can hold files open). Exit status is nonnegative (Windows
unsigned 32-bit); -256 denotes termination without an exit code on Unix.

For operation 223 the descriptor is exactly two little-endian signed i64
fields: source bank offset and stdin byte length. The source range must fit
in the bank and is capped at 1 MiB. Bytes are written to a temporary file
before spawn and supplied as finite input at offset zero, so a child that
does not read stdin cannot deadlock a parent pipe writer. Capture and timeout
semantics are identical to operation 215. This is not interactive subprocess
stdin; it always reaches EOF once the supplied bytes have been consumed.

Operations 224–228 access the actual hosting process's standard streams.
In hosted AOT they access the broker's streams, not the guest's private
protocol pipe. Stdin read is a blocking, explicit user-driven operation that
returns a potentially short count; reaching EOF returns zero. It has no
per-read deadline, and an AOT outer child timeout cannot guarantee
cancellation of a blocked broker I/O call. Writes use write_all and may have
partially written data on an OS error; explicitly flush to release buffered
output. Redirected files/pipes preserve binary data, but a real Windows
console may require valid UTF-8. No new terminal, shell, or prompt is opened.
Handles are positive monotonically increased i64 values unique within one
IoState with at most 1024 live resources; IDs are never recycled. Dropping
IoState releases live files and captured results. Unknown operations return
a runtime error; expected operational failures return:

| Code | Meaning |
|---|---|
| -1 | invalid arguments or bank range |
| -2 | missing path or environment key |
| -3 | permission denied |
| -4 | already exists |
| -5 | other OS I/O failure |
| -6 | insufficient output capacity |
| -7 | missing, stale or wrong-type handle |
| -8 | subprocess timeout |
| -9 | service limit or unrepresentable value |
| -10 | invalid UTF-8 |

The service is not a filesystem sandbox; the caller must only run trusted
programs and apply any runtime permission boundary separately.
