# Hosted native AOT: one bounded UTF-8 file

This is an explicit, read-only host profile, distinct from ordinary Astra VM
`fs.read_text_bounded` and the direct standalone `astra native` command. It
compiles a real Windows x64 PE or Linux x86-64 ELF with the existing instruction emitter. It
does not compile the guest through Rust, use the VM or JIT, or invoke an
external linker.

```sh
astra native-hosted-file tests/fixtures/hosted_file_main.mika --allow-read ./granted.txt --trace
# Windows x64 runs a PE by default; opt explicitly into an Ubuntu WSL ELF:
astra native-hosted-file tests/fixtures/hosted_file_main.mika --allow-read ./granted.txt --wsl --trace
```

The launcher opens exactly the explicit grant. If run from Windows with
`--wsl`, the path is a Windows host path, not chosen or read by the Linux
guest. The opened object must be a regular file; direct final symbolic
links and Windows reparse points are rejected. Normal OS permissions,
ancestor path lookup and mount behavior still apply. This is not an OS
sandbox or a general filesystem permission transfer.

The source declares named `hosted_file` imports and one exhaustive
`match read_text_limit(LITERAL)`. The integer limit is 0 through 65,536
UTF-8 bytes. The launcher validates UTF-8 and sends a five-byte header
(status and little-endian byte length), followed by exact bytes on success.
The adapter handles short reads and checks frame lengths before storing
in the private native bank. There is no truncated success. Successful empty
input has byte length zero.

`Ok(length)` has an integer byte length, not a dynamic `String`.
Within this arm the named operations run inside the ELF:

- `file_byte_at(index)` gives a 0–255 byte or `-1` out of range.
- `file_scalar_count()` counts Unicode scalars, not grapheme clusters.
- `file_matches("literal")` compares exact UTF-8 bytes, including NUL.

`Err(code)` is one of `-1` (missing), `-2` (nonregular/final redirect),
`-3` (byte limit), `-4` (invalid UTF-8), or `-5` (other I/O error).
The bounded source profile has no ambient filesystem API, guest paths,
listing, writing, network, arbitrary syscalls, or project/dependency
resolution. It has neither general `String` results nor the existing
`fs` module's full API. The child is started without a shell and its
output is capped and only delivered after a successful run; the child
deadline does not make host file I/O nonblocking on all mounts.

```sh
cargo test -p astra-vm --test hosted_native_file_cli
# Windows opt-in test (PowerShell):
$env:MIKASA_TEST_WSL_HOSTED_FILE = '1'
cargo test -p astra-vm --test hosted_native_file_cli
```

## Literal CSV cell profile

`astra native-hosted-csv tests/fixtures/hosted_csv_main.mika --trace` runs the
same native PE/ELF selection without any `--allow-read` option. Add `--wsl` on Windows
x64 when using Ubuntu WSL. The profile calls the existing bounded buffered
CSV parser on a literal from the explicit source. The source itself is
limited to 65,536 bytes, including CSV-literal syntax and the program.

Use a named `csv_cell("literal", row, column)` import from `hosted_csv`
with zero-based nonnegative integer literals and exhaustive `Ok`/`Err`.
The launcher sends only the selected unescaped UTF-8 cell to the native image. On
success `Ok(length)` is its UTF-8 byte length; the ELF can use named
`cell_byte_at(index)`, `cell_scalar_count()`, and `cell_matches("literal")`
for the same bounded operations as the file profile.

A present empty field is `Ok(0)`; a missing row or column is `Err(-2)`.
`null` is ordinary CSV text, not empty or missing. Malformed CSV returns
`Err(-1)` and a parser or transfer cap returns `Err(-3)`. No external file,
network request, dynamic string, or full row collection is granted. This
does not change the existing `csv_text.parse` and `csv_text.stringify`
APIs or the freestanding emitter.

Test `cargo test -p astra-vm --test hosted_native_csv_cli`. Set
`MIKASA_TEST_WSL_HOSTED_CSV=1` on Windows to exercise the WSL ELF.

## Bounded CSV tables

`astra native-hosted-csv tests/fixtures/hosted_csv_table.mika --trace`
also accepts a closed profile with one named import from `csv_text`.
It uses the same checked parser and writer as the VM and Rust route.
The normal Windows target is a generated x86-64 PE; Linux uses a generated
x86-64 ELF, also selectable on Windows with the explicit `--wsl` flag.
The guest runs natively and never falls back to the VM or a transpiler.

| Operation | Successful result |
| --- | --- |
| `parse(literal)` | Table, including an empty table for empty input. |
| `row_count(table)`, `row_len(table, row)` | Number of records or cells. |
| `cell(table, row, column)` | UTF-8 cell; empty text is not missing. |
| `set_cell(table, row, column, literal)` | A new table with one cell replaced. |
| `append_row(table, [literal, ...])` | A new table with a final row appended. Empty rows are rejected; use `[""]` for one empty field. |
| `remove_row(table, row)` | A new table without the selected row. |
| `stringify(table)` / `stringify([[literal, ...], ...])` | UTF-8 CSV with quoted fields, doubled quotes and CRLF record endings, including the last record. Existing LF or CRLF inside a cell is preserved. |

Consume each operation directly with an exhaustive unguarded `match` on
`Ok(value)` and `Err(code)`. Table values are immutable and scoped to
their successful match arms. Row and column indexes are zero-based and
may be guest-computed integers. The previous table remains unchanged
when an edit succeeds or fails. A text result within its success arm can
be consumed by the named imports `text_len(text)` (bytes),
`text_byte_at(text, index)` (or -1), `text_matches(text, literal)`,
and `write_text(text)` (exact bytes, no extra newline).

Errors are -1 for provider failures, -2 for absent indexes, -3 for limits,
-4 for an empty row, and `-100 - offset` for malformed CSV with a
zero-based UTF-8 input byte offset. This profile admits at most 64 KiB of
source, 16 operation sites and 65,527 bytes per returned text payload in
addition to the provider's independent size, row and field caps.
Trace reports `broker=csv-table`; the older single-cell fixture and
`hosted_csv` imports remain compatible.

The checked broker holds table snapshots and receives only fixed
operation slots and the native guest's integer indexes; the guest has
no paths, files, networking, general table allocation, arbitrary imports
or native host operations. Its text is a bounded native byte view, not a
general `String`; its match syntax is shared with ordinary `csv_text`,
but table accessor and edit operations belong to this profile. The
freestanding native emitter still does not provide the full buffered CSV
API.
