# Native byte streams in Astra

[Português (Brasil)](../pt-br/astra-native-streams.md)

The basic operations below were introduced on the **native Linux x86-64** backend; see the Windows support and OS extensions at the end. Astra emits an ELF directly; the program runs without Cargo, rustc, libc, a subprocess or the VM. The language still has no raw pointers: the program indexes a private, initially zeroed byte bank of exactly **1 MiB**. Functions share the bank within the process, but each run starts with its own. There are no borrowed slices or references that can outlive a call. The bank is writable and non-executable.

An entire `(offset, len)` range must fit in the bank. Only a zero-length range can start at index 1048576. Bounds are checked before accessing memory or asking the kernel to read or write it. An out-of-bounds argument terminates the process with status 2, as does an open, read or write failure. Do not confuse end of input with an error: a successful read asks the kernel for up to `len` bytes and returns the number actually read. When `len > 0`, zero means end of input.

| Operation | Result |
| --- | --- |
| `native_argc()` | Number of arguments, excluding the program name. |
| `native_arg_load(index, offset, limit)` | Copies an argument into the bank and returns its byte length without a terminator. Exceeding the limit is an error. |
| `native_open_arg(index)` | Opens the argument as a read-only file path and selects it as input, closing the previously selected file if any. |
| `native_read(offset, len)` | Reads up to `len` bytes from the selected input, or stdin if no file is selected. |
| `native_byte_get(offset)` | Returns the byte as an integer from 0 to 255. |
| `native_byte_set(offset, byte)` | Writes an integer from 0 to 255. |
| `native_base64_pairs(src, dst, len, table)` | Encodes complete triplets using a checked pair table. |
| `native_base64_unpairs(src, dst, len, table)` | Decodes ordinary quartets until a table entry is invalid; returns input bytes consumed. |
| `native_move(dest, src, len)` | Copies a range within the bank, including overlapping ranges. |
| `native_write(offset, len)` | Writes to stdout, retrying partial writes. |
| `native_exit(status)` | Exits immediately with status 0 to 255. |

All arguments are `int`. These names denote backend operations, not VM libraries; neither the JIT nor the transpiler supports them. In `#[needs(...)]`, reading arguments requires `env`, opening a file requires `fs` and `env`, and exiting requires `process`. Reading, writing and accessing the bank require `io`. None of these operations is allowed in `Pure<T>`. This checks declared effects; it does not restrict which files the process can read on the operating system.

The pair operations are low-level helpers used by `@base64`, not complete
streaming codecs. The encoder requires `len` divisible by 3 and an 8192-byte
table of 4096 two-byte entries indexed by 12-bit value. The decoder requires
`len` divisible by 4 and a 131072-byte table of 65536 little-endian entries
indexed by `first_byte + 256 * second_byte`; values above 4095 stop it before
that quartet.
The caller must populate the tables and handle padding and canonical tail
validation. Source, destination and table ranges are checked before writes;
the destination must not overlap either input range. A bad range, overlap or
block length exits with status 2. Both operations also work in native Windows
x86-64 code; they are not available in the VM or JIT.

[`grep.mika`](../../examples/native/grep.mika) uses these operations to search text incrementally while preserving original output bytes. It sends complete lines directly from the read buffer and saves a fragment only when a line spans reads. See [how to build and use the example](astra-utilities.md#standalone-grep-written-in-mikasa).

## Direct-native operating-system I/O (Linux and Windows)

The standalone Windows x86-64 PE accepts every operation in the table above,
including native_argc, native_arg_load and native_open_arg. At startup it
splits the Windows command line with the usual quoting rules and stores the
arguments as UTF-8. Without a selected file, reads come from inherited stdin.
The new APIs below are named built-in operations on the same checked byte bank,
not Rust-transpiled functions. No raw pointers or file/socket handles escape.

| Operation | Result |
| --- | --- |
| `native_buffer_fill(offset, len, byte)` | Fills the checked range with one byte (0..255), including a zero-size range at the end. |
| `native_env_get(name_offset, name_len, dest_offset, capacity)` | Copies a variable value into a checked destination range and returns its byte count (no NUL). Empty is zero, missing is -1, insufficient buffer is -2, invalid name/OS or encoding error is -3. |
| `native_process_run(path_offset, path_len)` | Synchronously starts an explicit executable path, no shell or PATH search, no user arguments, inherited environment. Returns a nonnegative exit status or negative OS error. Linux signal termination returns 256 + signal. |

Environment keys must be 1..255 bytes with no NUL or equals sign; process paths
must be 1..4095 bytes with no NUL. On Linux these are OS bytes; Windows converts
UTF-8 keys/paths to UTF-16 and values back to UTF-8, rejecting invalid encodings.
The environment get validates both complete ranges before lookup, preserves
the destination on insufficient capacity and distinguishes empty from missing.
The process waits for the OS child and checks launch errors separately from a
child's exit code; Linux uses a close-on-exec error pipe and wait4, while
Windows uses CreateProcessW, WaitForSingleObject and GetExitCodeProcess, closing
both child handles. There is no shell interpolation or child-argument API.
The process wait is intentionally synchronous and can block until the child exits.

### Connected IPv4 TCP and UDP

| Operation | Result |
| --- | --- |
| `native_tcp_connect(ipv4, port)` / `native_udp_connect(ipv4, port)` | Connect to numeric IPv4 address and port, returning 0 or negative OS error. A second connection of the same protocol requires closing the previous one. |
| `native_tcp_send(offset, len)` / `native_udp_send(offset, len)` | Send up to len bytes from the bank and return the actual number sent or negative error. TCP may send partially; callers must continue until all data is written. |
| `native_tcp_recv(offset, len)` / `native_udp_recv(offset, len)` | Receive up to len bytes into the bank; TCP zero means EOF for a nonzero request, UDP zero may be an empty datagram. An oversized UDP datagram is consumed and reported as a negative error rather than silently treated as a complete packet. |
| `native_tcp_close()` / `native_udp_close()` | Close the current socket and return 0 or negative OS error. An unopened or already closed socket reports an error. |

Use the unsigned IPv4 number in host arithmetic order (127.0.0.1 =
2130706433); valid addresses are 0..4294967295 and ports 1..65535. There is one
TCP and one UDP client per process. No DNS, TLS, listener, arbitrary file
descriptor or socket handle API. Connect/send/receive use nonblocking sockets
and an OS poll of up to five seconds per call. Negative socket errors are
platform OS codes (Linux errno or Winsock code), not portable enum numbers.
Linux emits socket/connect/poll/sendto/recvfrom/close syscalls directly with
close-on-exec and MSG_NOSIGNAL. Windows 8+ uses only a fixed Winsock API table
resolved from the System32 ws2_32.dll; no user-supplied DLL or symbols.

The native byte bank and OS I/O state remain process-private but shared among
functions. Programs that spawn native workers currently reject these stream
operations, and closed hosted protocols do not gain environment/process/socket
access. The new fill capability is io, environment lookup env+io, process run
process+env, socket connect/close net and socket data transfer net+io. These
are static effects, not a sandbox granting or denying operating-system access.
The old direct OS calls remain AOT-only. The four byte-bank helpers (get, set, move, fill) are now also available in VM and JIT. For multi-handle TCP/UDP, server sockets, DNS, file/process I/O, TLS, MQTT, QUIC and HTTP(S) using the shared service runtime across all Astra backends, see [shared native services](native-services.md). The Rust transpiler is separate.
