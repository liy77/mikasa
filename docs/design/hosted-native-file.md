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
