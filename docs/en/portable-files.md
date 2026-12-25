# Bounded files and portable paths

[Português (Brasil)](../pt-br/portable-files.md)

These opt-in functions are available from **fs** in the Mikasa Rust transpiler, the Astra VM, direct native AOT, and the feature-enabled JIT. Existing fs APIs keep their behavior. Checked owned mode still does not provide these host filesystem functions. Native and JIT accept the four named imports below.

| Function | Result |
| --- | --- |
| join_path(base, relative, style) | Result<String,String> |
| read_text_bounded(path, max_bytes) | Result<String,String> |
| list_sorted(path, max_entries) | Result<Vec<String>,String> |
| write_text_atomic(path, text) | Result<(),String> |

- **join_path** uses the explicit posix, windows, or host separator rules and accepts only a relative child (no parent component or Windows drive/prefix in the child). It is a lexical helper, not canonicalization or a containment check. The base is kept as supplied except for Windows slash spelling. Windows alternate syntax and permissions remain the OS's concern.
- **read_text_bounded** reads a regular, non-redirected final path with a bound from 0 to 16 MiB inclusive. Empty text is a successful value; invalid UTF-8 and cap violations are distinct errors. It rejects a file already larger than the cap and reads at most cap + 1 bytes if it grows during the read. It does not claim a coherent snapshot under concurrent writes.
- **list_sorted** returns immediate UTF-8 names (not paths), sorted by ordinary string order. It either returns a complete list or an error; the caller cap is at most 4096 entries and the total name size is capped at 1 MiB. This is not a snapshot of a directory undergoing changes.
- **write_text_atomic** writes up to 16 MiB UTF-8 in a newly created scratch directory beside the target, fsyncs the staged file, then commits by one same-filesystem rename. If staging or rename fails, it never truncates the previous file or publishes a partial replacement. Scratch cleanup is best effort. It does not promise durability across power loss, serialize writers, or preserve target metadata such as mode/ACL or inode identity. Filesystems/OS sharing rules can refuse replacement.

Common stable errors include invalid_path, invalid_byte_limit, byte_limit_exceeded, invalid_entry_limit, entry_limit_exceeded, invalid_utf8, invalid_utf8_name, not_found, not_regular_file, not_directory, permission_denied and io_error. Error values avoid printing the input path or contents. Check the Result; do not rely on a successful write without examining it.

The last three operations require the fs effect in code annotated with needs; join_path is pure. The effect annotation is not an operating system grant. OS calls run with the process's ordinary authority. Checks on the final entry are not a defense against races in attacker-controlled ancestry or a replacement for OS isolation.

Relative paths follow the process working directory. Astra starts from the invocation directory; generated Rust launched by Mikasa normally starts under `dist/rust`. For matching host behavior, pass the same authorized absolute paths. Astra test fixtures keep their own virtual paths.


## Complete example: file operations

Use @fs shortcuts for basic operations in the Rust transpiler and ordinary VM. The complete example displayed on the library page creates a dedicated directory inside a disposable working directory, checks operations and removes only the files it created. Do not run it in a shared directory. Direct AOT and JIT accept the four named bounded operations below, not the entire legacy API.

In ordinary VM, read_lines is an alias of read; copy and rename perform the OS operations and return bool. The legacy list shortcut retains its historical backend-specific representation: newline-separated paths in Rust and a vector of names in the VM. For a bounded sorted list, use list_sorted.

This virtual-filesystem program uses all four checked operations; the test command below does not modify the original fixture files.

```mika
import { join_path, read_text_bounded, list_sorted, write_text_atomic } from @fs

#[needs()]
func String example_path() {
    return match join_path("C:/assets", "ui/inventory.mui", "windows") {
        Ok(path) => path,
        Err(code) => code
    }
}

#[needs(fs, io)]
func main() {
    println(example_path())
    println(match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => text,
        Err(code) => code
    })
    match read_text_bounded("fixture/z.txt", 1) {
        Ok(_) => { println("unexpected") },
        Err(code) => { println(code) }
    }
    match list_sorted("fixture", 2) {
        Ok(entries) => {
            println(entries[0])
            println(entries[1])
        },
        Err(code) => { println(code) }
    }
    match list_sorted("fixture", 1) {
        Ok(_) => { println("unexpected") },
        Err(code) => { println(code) }
    }
    match write_text_atomic("fixture/z.txt", "replacement") {
        Ok(_) => {},
        Err(code) => { println(code) }
    }
    println(match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => text,
        Err(code) => code
    })
}
```

## Try a virtual filesystem example

From the repository root, run:

    astra test examples/mikasa/portable-fs.mika --file fixture/a.txt=examples/mikasa/portable-fs-a.txt --file fixture/z.txt=examples/mikasa/portable-fs-z.txt

The sample lists a.txt before z.txt, reports both bounds, and replaces the virtual z.txt with replacement. The fixture files on disk are unchanged. Do not run the mutation in a real directory unless you intend to replace the file. The companion integration test exercises both real backends in disposable directories:

    python tests/portable_files_cli.py --mikasa path-to-mikasa --astra path-to-astra

## Explicitly granted read-only JIT profile

The ordinary feature-enabled JIT now runs the named `fs` functions above. Separately, with an
Astra binary built with the optional `jit` feature on Windows or Linux x86-64,
the separate closed `hosted_file` profile accepts exactly one host-selected
regular UTF-8 file:

```sh
astra jit-hosted-file tests/fixtures/hosted_file_main.mika --allow-read examples/mikasa/portable-fs-a.txt --trace
```

The launcher checks the source and compiles it to native Cranelift machine
code before reading the granted file. The source supplies a literal cap
from 0 to 65,536 bytes, never a path. The guest receives one invocation-local
snapshot and can count bytes/scalars, inspect indexed bytes or compare a
literal. It cannot open another file, list directories, write, or run other
programs. The UTF-8, size, and regular-file checks and numeric errors match the
native hosted file profile. Output is capped at 64 KiB and released only
after successful execution. No interpreter fallback or file contents in the
trace; this is not a general OS sandbox.

## Hosted AOT directory listing and replacement

`astra native-hosted-list FILE.mika --allow-list ABSOLUTE_DIR [--trace]`
lists **only** the named host directory. It does not recurse, read file contents,
or follow the listed names. `list_names_limit(LITERAL_0_TO_4096)` returns the
byte length of a UTF-8 JSON array of sorted names in its `Ok` arm. Import
`list_json` to emit the complete array from that arm. Encoded output is limited
to 64 KiB; any limit or invalid name rejects the whole listing.

```mikasa
import { list_names_limit, list_json } from hosted_file
func main() {
    match list_names_limit(128) {
        Ok(size) => list_json(),
        Err(code) => println("list failed: {}", code),
    }
}
```

`astra native-hosted-write FILE.mika --allow-write ABSOLUTE_FILE [--trace]`
allows exactly one UTF-8 replacement, using
`write_text_atomic("literal text")` in the one exhaustive match. The
`Ok` binding is the number of UTF-8 bytes; the input is bounded by the 64 KiB
source and payload limits. The host stages and syncs a sibling temporary file,
and replaces the exact granted name by a same-filesystem rename only after the
native guest completes its success branch. If replacement fails, the success
output is discarded and only the error branch runs. There is no truncate,
delete-first or copy fallback. This guarantees atomic visibility on supported
local filesystems, not crash durability. A missing destination can be created.

```mikasa
import { write_text_atomic } from hosted_file
func main() {
    match write_text_atomic("saved by Mikasa") {
        Ok(bytes) => println(bytes),
        Err(code) => println("write failed: {}", code),
    }
}
```

These are separate host-only grants. No source path, default grant, general
`fs` module, VM/JIT fallback, or default/configured entry point is accepted.
An absolute grant cannot contain parent/current-directory components, and
redirecting ancestors are refused. A write never follows its destination
symlink and refuses existing non-regular destinations. Use a trusted local
directory: these profiles do not sandbox other processes running with access
to the host filesystem, or provide a snapshot during concurrent directory
changes. Linux requires the ordinary `/proc/self/fd` directory. On Windows
the guest is native PE by default; explicit `--wsl` runs Linux ELF in WSL,
but the broker accesses the **Windows** grant. Linux x86-64 runs ELF.
Errors use the signed hosted-file codes: `-1` missing path, `-2` invalid
path/type, `-3` limit, `-4` invalid UTF-8, `-5` I/O error.

### Same-source ordinary fs spelling in hosted AOT

The existing `native-hosted-file`, `native-hosted-list`, and
`native-hosted-write` commands also accept one ordinary named `fs` import
and one exhaustive match in `main`, respectively:

| Import | Closed use in the hosted profile |
| --- | --- |
| `read_text_bounded` | Literal leaf plus byte limit of 0–65536; print the successful String |
| `list_sorted` | Literal leaf plus entry limit of 0–4096; print a successful Vec entry at a literal index |
| `write_text_atomic` | Literal leaf plus literal UTF-8 content; ignore the successful unit value |

```mikasa
import { read_text_bounded } from @fs
func main() {
    match read_text_bounded("notes.txt", 4096) {
        Ok(text) => println(text),
        Err(code) => println(code),
    }
}
```

```sh
astra native-hosted-file main.mika --allow-read /absolute/path/notes.txt --trace
```

The source path is exactly one filename component, not a path the native
guest can resolve. Its spelling must match the basename of the separately
granted absolute host path. A missing or wrong grant cannot be inferred from
the source. Ordinary VM execution resolves the same leaf normally; for a
comparison, run it from the directory containing that leaf. Hosted execution
still uses the previous bounds, symlink restrictions and native PE/ELF route.
The ordered listing is copied to a 64 KiB bounded internal table; an
out-of-range projected index fails instead of printing a partial result.
Supported arms print literal values, the whole read String, a single literal
list entry per call, or a named error String, with `print` or `println`. Host
I/O failures not distinguished by the broker return `io_error`. Dynamic paths,
general Vec or String operations, multiple filesystem operations, standalone
AOT and JIT are not supported by this spelling adapter.

## File: managed API

The @fs module also provides File for the shared native I/O service. Use File::openRead(path), File::open(path, flags), and readInto(Buffer), writeFrom(Buffer), seek, sync and close without raw offsets. This is the same File class as @io, not a change in the legacy @fs function return types. See the [File class API, error codes and two-instance example](native_services_io.md).

### Bounded read (2026-12-25)

Two independent 60-sample rounds on Linux x86-64, AMD EPYC 9V74, CPU 2, use the unchanged 101-read 4 KiB ASCII fixture and verify every output byte. Median / p95 in milliseconds:

| Program | First | Repeat | Executable |
|---|---:|---:|---:|
| Mikasa (SSE2) | 0.8573 / 1.1479 | 0.8738 / 1.1131 | 12.47 KiB |
| Mikasa (baseline) | 0.8693 / 1.2305 | 0.9031 / 1.1142 | 12.39 KiB |
| Blood | 0.9809 / 1.4688 | 1.0135 / 1.2924 | 149.05 KiB |
| Rust | 1.0398 / 1.4028 | 1.0687 / 1.2647 | 4.41 MiB |
| C | 0.9848 / 1.1881 | 1.0365 / 1.2700 | 15.95 KiB |

Mikasa had the lowest median in both rounds. The native runtime checks 64 ASCII bytes at a time with SSE2 and falls back to the existing UTF-8 validator for non-ASCII and the short tail. Fresh opens, byte limits and validation remain; no file content is cached. Python's timed child wait introduced a roughly 1 ms polling delay in some runs. The updated harness uses a blocking wait with an independent signal deadline for **all** competitors. The older polling runs and WSL2 receipts are retained; results from different hosts or wait methods must not be combined. C checks ASCII only, not general UTF-8; this is not a universal filesystem performance claim.

[First receipt](../benchmarks/fs-read-blocking-first-2026-12-25.json) · [Repeat](../benchmarks/fs-read-blocking-repeat-2026-12-25.json) · [Polling controls](../benchmarks/fs-read-polling-controls-2026-12-25.json) · [Previous WSL2 measurements](../benchmarks/fs-read-confirmation-2026-12-25.json) · [Reproduce](../../scripts/benchmarks/fs/README.md).

### Synced atomic replacement (Linux overlay, 2026-12-25)

The same ten 54-byte replacements were measured twice on Linux x86-64, AMD EPYC 9V74, CPU 2, on the cloud workspace's overlay filesystem. Three warmups and 60 interleaved samples per round; all final bytes checked. Median / p95 in milliseconds:

| Program | First | Repeat | Executable |
|---|---:|---:|---:|
| Mikasa (O_SYNC) | 4.4275 / 5.1455 | 4.3373 / 6.6920 | 12.34 KiB |
| Mikasa (baseline) | 4.4562 / 5.3387 | 4.4424 / 6.6342 | 12.27 KiB |
| Blood | 4.8694 / 6.5471 | 4.8126 / 6.5080 | 131.48 KiB |
| Rust | 4.8748 / 6.1937 | 5.0728 / 6.7441 | 4.40 MiB |
| C | 4.7931 / 5.8466 | 4.6459 / 7.9856 | 15.82 KiB |

Mikasa had the lowest median in both rounds. On Linux x86-64 the native backend uses [full file-integrity synchronized writes (O_SYNC)](https://man7.org/linux/man-pages/man2/open.2.html) for nonempty payloads up to 4 KiB, with explicit fsync for empty and larger payloads. Exclusive temporary creation, synchronization of file data and metadata, close before rename, and atomic replacement remain. Close failures prevent replacement. There is no parent-directory sync, just as in the original comparison. The baseline and rivals call fsync explicitly. This is not a durability or crash-consistency proof, and the cloud overlay result must not be treated as an ext4 or Windows measurement. The historical ext4 results and p95s remain visible.

[First receipt](../benchmarks/fs-write-osync-first-2026-12-25.json) · [Repeat](../benchmarks/fs-write-osync-repeat-2026-12-25.json) · [Reproduce](../../scripts/benchmarks/fs/README.md).

### Historical synced atomic replacement (WSL2 ext4, 2026-12-25)

On WSL2 Ryzen 7 5700G, CPU 2, ext4, each process replaced the same 54-byte file ten times via exclusive temporary file, write, file `fsync`, close and rename. The parent directory was not synced. Process startup is included; compilation and output checking are excluded. Output bytes were verified after every run. Three warmups preceded 30 samples; an independent repeat used 40 samples. Median / p95 in milliseconds:

| Program | Main | Repeat | Executable bytes |
|---|---:|---:|---:|
| Mikasa | 22.6915 / 60.9580 | 22.0751 / 26.6427 | 12483 |
| Blood | 23.0479 / 34.5499 | 22.2161 / 29.6582 | 220552 |
| Rust | 22.9269 / 31.3447 | 22.3723 / 27.2039 | 4503800 |
| C | 21.8690 / 30.3387 | 20.9171 / 25.7813 | 16216 |

C had the lowest median in both runs; the Mikasa/Blood differences are small relative to run-to-run variation. Mikasa calls its native library; the other fixtures perform the successful operations directly and differ in permissions, error handling, cleanup, retries and durability. This is not a crash-consistency test or a universal result. [Raw measurements](../benchmarks/fs-write-synced-2026-12-25.json), [repeat](../benchmarks/fs-write-synced-repeat-2026-12-25.json), [method and reproduction](../../scripts/benchmarks/fs/README.md).
