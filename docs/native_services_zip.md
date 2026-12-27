# ZIP archives (@zip)

[English](en/native_services_zip.md) · [Português (Brasil)](pt-br/native_services_zip.md)

`@zip` creates, enumerates, verifies and extracts real ZIP32 archives entirely in memory. It supports stored (method 0) and DEFLATE (method 8) members, UTF-8 names, nested relative paths, CRC-32 and standard 32-bit streaming data descriptors. Compression uses libdeflate 1.27.1 (levels 0–12); decoding uses strict zlib-rs 0.6.10. No filesystem paths are opened or followed by ZIP itself. Import `@buffer` for binary access and [native I/O](native_services_io.md) only if you want to save archive bytes.

This is a checked native service for Astra VM, owned VM, JIT and brokered AOT (`astra native-services FILE.mika`). AOT executes actual x86-64 PE/ELF machine code with the native runtime broker; this is not Rust transpilation or freestanding `astra native` archive execution. See [shared native services](native-services.md).

## ZipArchive class (recommended)

Import `ZipArchive` from `@zip` for an archive instance with its own managed memory. Create one member from text or bytes, or open an existing archive Buffer. No bank offset or descriptor is exposed in this class.

```mika
import { Buffer } from @buffer
import { ZipArchive } from @zip

func main() {
    archive = ZipArchive::create_text("hello.txt","Hello from Mikasa!",1024,12)
    if archive.valid() {
        println(archive.count())
        println(archive.verify())
        size = archive.size(0)
        if size >= 0 {
            contents = Buffer::alloc(size)
            written = archive.extract(0,contents)
            if written >= 0 {
                contents.truncate(written)
                println(contents.to_string())
            }
            contents.free()
        }
        archive.free()
    }
}
```

Expected: 1, 1, Hello from Mikasa! See the [multi-archive and codec class fixture](../examples/native/compression_archive_classes.mika) for independent archives, alias behavior and round-trip checks.

| Static factory | Purpose |
| --- | --- |
| `ZipArchive::create_single(name: &str, input: Buffer, capacity: int, level: int) -> ZipArchive` | create one binary member; owns an archive allocation limited by capacity |
| `ZipArchive::create_text(name: &str, text: &str, capacity: int, level: int) -> ZipArchive` | create one UTF-8 text member, levels 0–12 |
| `ZipArchive::from_buffer(input: Buffer) -> ZipArchive` | validate structure and clone exact input bytes into owned memory |
| `ZipArchive::open(input: Buffer) -> ZipArchive` | alias of from_buffer; opens memory, not a filesystem path |

| Instance method | Successful result / purpose |
| --- | --- |
| `valid() -> bool` | true after a successful factory while allocation is live (not CRC verification) |
| `status() -> int` | 0 if live, negative original ZIP failure or -4 for freed/invalid handle |
| `length() -> int` | exact ZIP byte length |
| `count() -> int` | structurally validated entry count |
| `verify() -> int` | entire archive verified, returns entry count |
| `name_length(index: int) -> int` | member name length in bytes |
| `size(index: int) -> int` | uncompressed member length |
| `name(index: int, output: Buffer) -> int` | exact name bytes written |
| `info(index: int, output: Buffer) -> int` | six i64 metadata words, returns 48 (capacity ≥48) |
| `extract(index: int, output: Buffer) -> int` | extracted bytes after exact-size and CRC verification |
| `copy_into(output: Buffer) -> int` | copies all archive bytes for saving/transferring, returns their count |
| `free() -> int` | 0 on release; negative status on an invalid/already released archive |

Factories return an invalid instance on ZIP format, path, level or capacity status failure; consult status() before accessing it. Allocation failures in the bounded Buffer pool remain runtime diagnostics. Each valid instance owns exactly one allocation. from_buffer/open **clone**, so freeing an archive never frees the caller's Buffer. Copying a ZipArchive value aliases its own allocation (not a second archive); freeing one alias invalidates all aliases, and subsequent methods return -4. To make another independent instance, copy archive bytes into a Buffer of length(), then open that Buffer and free the temporary as desired. No automatic finalizer: call free once per independent live archive. Input and output buffers passed to methods remain caller-owned; truncate output after a successful write when needed. The original procedural APIs below remain unchanged, including multi-member creation.

## Managed Buffer functions (procedural compatibility)

For a single file or text member, use the Buffer façade rather than constructing offsets and descriptors. Allocate archive capacity, then call `zip_create_single` with binary data or `zip_create_text` with a string. Check the result before truncating the archive to its actual length; all subsequent operations use Buffer.length().

```mika
import { Buffer } from @buffer
import { zip_create_text, zip_count_buffer, zip_verify_buffer, zip_entry_size, zip_extract_into } from @zip

func main() {
    archive = Buffer::alloc(1024)
    n = zip_create_text("hello.txt","Hello from Mikasa!",archive,12)
    if n > 0 {
        archive.truncate(n)
        println(zip_count_buffer(archive))
        println(zip_verify_buffer(archive))
        size = zip_entry_size(archive,0)
        if size >= 0 {
            contents = Buffer::alloc(size)
            written = zip_extract_into(archive,0,contents)
            if written >= 0 {
                contents.truncate(written)
                println(contents.to_string())
            }
            contents.free()
        }
    }
    archive.free()
}
```

Expected: 1, 1, Hello from Mikasa! To extract binary members, use Buffer.get or Buffer.to_bytes. The wrappers release temporary descriptors internally, but input and output buffers remain caller-owned; free each once. An output Buffer retains capacity until the caller truncates it, and cannot be grown by truncate. Invalid/freed handles or pool exhaustion are runtime diagnostics; ZIP negative statuses are returned normally.

| Function | Meaning / success |
| --- | --- |
| `zip_create_single(name: &str, input: Buffer, output: Buffer, level: int) -> int` | create one member from binary Buffer; returns archive size |
| `zip_create_text(name: &str, text: &str, output: Buffer, level: int) -> int` | create one UTF-8 text member; returns archive size |
| `zip_count_buffer(archive: Buffer) -> int` | structurally validated entry count |
| `zip_verify_buffer(archive: Buffer) -> int` | fully CRC-verified entry count |
| `zip_entry_info_into(archive: Buffer, index: int, output: Buffer) -> int` | write six i64 metadata words, requiring capacity ≥48; returns 48 |
| `zip_entry_name_length(archive: Buffer, index: int) -> int` | name byte length, suitable for allocating a Buffer |
| `zip_entry_size(archive: Buffer, index: int) -> int` | uncompressed member length, suitable for allocating an output Buffer |
| `zip_entry_name_into(archive: Buffer, index: int, output: Buffer) -> int` | write name bytes without terminator |
| `zip_extract_into(archive: Buffer, index: int, output: Buffer) -> int` | extract and verify CRC; returns actual bytes |

Use the size/name-length helpers to avoid decoding metadata words manually. The six words in `zip_entry_info_into` use the entry-information layout below, accessible through Buffer.read_int64_le. All archive limits, path validation and error codes are identical to the low-level API. For multiple members, use the low-level create table described below. See [managed compression and ZIP integration example](../examples/native/easy_compression_zip.mika).

## Tutorial: create and extract a ZIP with ZipArchive

Create and verify a member in memory. `ZipArchive` owns its managed archive bytes. Allocate the extraction Buffer from `archive.size`, then truncate it to the successful result.

```mika
import { Buffer } from @buffer
import { ZipArchive } from @zip

func main() {
    archive = ZipArchive::create_text("hello.txt","Hello from Mikasa!",1024,12)
    println(archive.valid())
    if archive.valid() {
        println(archive.count() == 1)
        println(archive.verify() == 1)
        length = archive.size(0)
        if length >= 0 {
            contents = Buffer::alloc(length)
            written = archive.extract(0,contents)
            println(written == length)
            if written >= 0 {
                contents.truncate(written)
                println(contents.to_string() == "Hello from Mikasa!")
            }
            contents.free()
        }
        archive.free()
    }
}
```

Runnable file: [zip_buffer_roundtrip.mika](../examples/native/zip_buffer_roundtrip.mika). Five checks print `true`.

To save the ZIP, use `archive.length()`, `archive.copy_into(buffer)` and `File::open_exclusive`/ `file.write_from(buffer)` in [I/O](native_services_io.md). To open already-read bytes use `ZipArchive::from_buffer`. The [raw ABI fixture](../examples/native/compression_zip.mika) remains, while [class fixture](../examples/native/compression_archive_classes.mika) checks independent codecs and archives.

## Descriptor formats

All words are 64-bit signed little-endian integers written by `buffer_write_i64`. All offsets are into the checked 1 MiB bank; lengths are byte counts.

### Create descriptor (24 bytes)

| Relative byte offset | Value |
| ---: | --- |
| 0 | entry table offset |
| 8 | entry count, 0–256 |
| 16 | compression level, 0–12 |

Each table entry is **32 bytes**:

| Relative byte offset | Value |
| ---: | --- |
| 0 | UTF-8 member name offset |
| 8 | member name length |
| 16 | raw member data offset |
| 24 | raw member data length |

Use a table stride of 32 bytes. Level 0 stores members; levels 1–12 use DEFLATE and fall back to stored if compression would expand the member. Levels 9–12 target stronger compression, not necessarily lower latency or universally smaller output. Empty directories are names ending in / with zero data length. A zero-entry archive is valid (22 bytes). Creation has no archive-time clock dependency: DOS epoch timestamps are deterministic.

### Entry information output (48 bytes)

`zip_entry_info` writes six i64 words at the supplied output offset. Reserve 48 bytes.

| Relative byte offset | Value |
| ---: | --- |
| 0 | name byte length |
| 8 | uncompressed size |
| 16 | compressed size |
| 24 | CRC-32 (unsigned value represented in int) |
| 32 | method (0 stored or 8 DEFLATE) |
| 40 | directory flag (0 file, 1 directory) |

### Name/extraction output descriptor (16 bytes)

Pass `[destination offset, destination capacity]` as two i64 words to `zip_entry_name` or `zip_extract`. The returned count is the exact bytes written. Names have no NUL terminator. A directory extraction returns zero bytes, not a filesystem object.

## Complete API reference

All functions take/return int. Op identifies the underlying service opcode, not a wrapper argument. Indices are zero-based in central-directory order.

| Op | Function | Successful return |
| ---: | --- | --- |
| 800 | `zip_create(descriptor,output,capacity)` | archive byte count |
| 801 | `zip_count(archive,length)` | number of validated directory entries |
| 802 | `zip_entry_info(archive,length,index,output)` | 48 bytes written |
| 803 | `zip_entry_name(archive,length,index,descriptor)` | name byte count |
| 804 | `zip_extract(archive,length,index,descriptor)` | decoded member byte count, CRC verified |
| 805 | `zip_verify(archive,length)` | number of verified entries, including CRC checks |

Counting and listing validate structural metadata, names, bounds and sizes; they do **not** decompress every member. Use `zip_verify` for full payload integrity and `zip_extract` to verify a chosen member before returning bytes. Input/output ranges may overlap because results are constructed separately before success; on error no output bytes are changed. A CRC-32 integrity check detects corruption, not malicious authenticators or cryptographic tampering.

| Negative status | Meaning |
| ---: | --- |
| -3 | malformed/truncated/unsupported archive, unsafe/duplicate name, or size mismatch |
| -4 | invalid caller argument, index, level or bank range |
| -6 | insufficient output capacity |
| -7 | resource limit exceeded |
| -8 | member CRC mismatch |

A valid empty archive/list or empty member may return zero. Always check negative results before using them as sizes or indexes.

## Safety and interoperability

- 256 members maximum; each member up to 1 MiB decoded; declared total expanded bytes at most 8 MiB. One archive must fit the 1 MiB byte bank. Extraction is bounded by both the declared member size and caller capacity, and checks decoded size and CRC before committing data. A false size cannot force an unbounded expansion. Verification decompresses one member at a time.
- Member paths must be UTF-8 (ASCII is allowed without the UTF-8 flag), relative and at most 1024 bytes. Absolute paths, parent/dot components, backslashes, drive/stream colons, control characters, unsafe Windows characters, reserved device names, trailing dots/spaces, duplicates (case-insensitive) and file/directory conflicts are rejected. Symlinks and special file types are rejected. ZIP never opens these names on disk, avoiding Zip Slip in the service itself. If building a filesystem extractor, additionally choose and enforce a trusted destination directory and protect against filesystem symlink races.
- Central/local records must agree; member intervals must be in-bounds and non-overlapping. Data descriptors must match declared CRC and sizes. Stored members require matching compressed/uncompressed sizes. Strict DEFLATE rejects incomplete or trailing streams.
- Supported: ordinary single-disk ZIP32, stored/DEFLATE data, UTF-8 or ASCII names, comments and validated 32-bit data descriptors. Unsupported: ZIP64, multi-disk archives, encrypted ZIP/AES, compression methods other than 0/8, ambiguous Unicode path extras, legacy non-UTF-8 names and arbitrary filesystem attributes.

The tests read independently produced Python ZIP archives including streamed descriptors, and Python independently reads and verifies generated archives. Fixtures also reject traversal, symlinks, duplicate paths, corrupted CRC, invalid record overlaps and overly large declared members. No network is required.

## Compression strength and speed

Use the highest level only when the size reduction justifies the CPU cost. In a local release benchmark on 373,846 bytes of JSON Lines, reused libdeflate level 12 produced 42,301 zlib bytes versus 54,568 at miniz level 9 (22.5% smaller), but at ~3.15 MiB/s versus ~16.07 MiB/s. Libdeflate level 9 produced 44,920 bytes. On mixed data, level 9 achieved ~106.9 MiB/s versus miniz ~12.45 MiB/s with nearly identical compressed size. These figures measure codec output (including a zlib wrapper), not complete ZIP archives and not universal performance. See [fast zlib benchmark and tutorial](native_services_zlib_fast.md) for methodology and system-zlib comparisons.


## Multi-member ZipBuilder

The managed builder uses the existing validated ZIP32 provider, not a second
codec or filesystem extraction engine. It owns one fixed-capacity allocation
containing a descriptor table and packed UTF-8 names and member bytes.
Member input is copied once by `add`, so changing or freeing the caller's
buffer cannot change the archive. Levels 0–12 remain available.

```mika
import { ZipBuilder, ZipArchive } from @zip

func main() {
    builder = ZipBuilder::new(4,4096)
    if builder.add_text("a.txt","hello") == 0 && builder.add_text("b.txt","world") == 0 {
        archive = builder.finish(8192,6)
        if archive.valid() {
            println(archive.verify())
            archive.free()
        }
    }
    builder.close()
    return
}
```

Expected output: 2. [Full test fixture](https://github.com/liy77/mikasa/blob/main/examples/native/zip_builder.mika).

| Method | Successful result / purpose |
| --- | --- |
| `ZipBuilder::new(max_entries,payload_capacity)` | Owned builder with reserved entries and combined name/member byte capacity |
| `valid(), status()` | Live managed state / 0 or negative status |
| `count(), remaining()` | Member count / remaining payload bytes |
| `add(name,input)`, `add_text(name,text)` | 0 on accepted member; input remains caller-owned |
| `finish_into(output,level)` | Writes verified-format archive bytes, returns length; caller truncates output |
| `finish(capacity,level)` | Independent owned ZipArchive with exact size; negative status on failure |
| `close()` | 0 on freeing builder; aliases become invalid, finished archive remains independent |

Up to 256 members, 1,024 UTF-8 name bytes, 1 MiB raw bytes per member,
8 MiB total raw data, and 1 MiB finished ZIP bytes. Payload capacity includes
all names and data. Add checks bounds before writing (-6 insufficient
capacity, -7 member limit, -4 invalid handle); the ZIP provider validates
relative path safety, duplicate names, directory contents and compression
when finishing. Thus an uploaded name can be accepted by add yet fail finish.
Finish errors leave caller output unchanged. Archive CRC is checked by
`archive.verify()` or extraction, not by the builder alone.
Buffer allocation exhaustion remains a runtime diagnostic. This is bounded
in-memory ZIP32, not streaming I/O or ZIP64, and it exposes no extraction to
disk. Close all independent builders and free archives explicitly.
