# Astra utility libraries

[Portuguese edition](pt-br/astra-utilities.md)

<a id="comandos-do-executável"></a>

## Executable commands

In addition to the libraries below, `mikasa jq`, `mikasa fd` and `mikasa du` are commands compiled into the Mikasa executable. They do not invoke the VM, a shell or the external tools of the same names. For the supported filters, limits and exit codes, see [`mikasa jq`](astra-jq.md).

```sh
mikasa jq -r '.items[] | .name' events.json
mikasa fd -i --max-depth 2 log ./dados
mikasa fd --type dir --hidden cache .
mikasa du ./dados
```

- **`fd`** looks for a literal substring in the name. Select files, directories or both with `--type`. Use `--hidden` to include dot-prefixed entries and `-0` for NUL-separated paths. Unix preserves original filename bytes. Results follow filesystem order.
- **`du`** prints logical regular-file bytes per root (excluding the directory's own size). On Unix, it deduplicates hard links within each root by default; `--count-links` counts each path and `--allocated` measures regular-file blocks. On Windows, paths are counted separately. `-0` separates records with NUL.

Both traverse one tree at a time without loading the entire path list. They skip symbolic links encountered during traversal and report read failures. They do not isolate traversal from concurrent tree changes.

<a id="grep-independente-escrito-em-mikasa"></a>

## Standalone grep written in Mikasa

On Linux x86-64, Astra compiles [`grep.mika`](../examples/native/grep.mika) into a standalone ELF. The executable uses bounded native read and write operations without a VM, Cargo, rustc or subprocesses:

```sh
astra native examples/native/grep.mika -o /tmp/mikasa-grep
/tmp/mikasa-grep -Fi 'alerta' arquivo.log
cat arquivo.log | /tmp/mikasa-grep 'ALERTA'
```

This is a literal byte search, not a regex engine. It supports a single file or stdin, `-i` for ASCII case-insensitive matching and `-v` to invert selection. It preserves selected lines byte for byte, including a missing final newline. Limits are 4 KiB per search pattern and 948 KiB per line including its line break. Exit codes 0, 1 and 2 mean match, no match and error respectively.

The [pipeline test](../scripts/check-astra-data-pipeline.sh) passes JSONL through `mikasa jq` and this grep and checks every output line. On Linux x86-64 the test read 240,000 records (33,008,895 bytes) and verified 60,000 selected lines using both file input and stdin.

<a id="csv-independente-escrito-em-mikasa"></a>

## Standalone CSV written in Mikasa

On Linux x86-64, `astra native examples/native/csv_filter.mika -o mika-csv` compiles the CLI for validating and normalizing files or stdin. A native program can also import the [`csv` module](astra-csv.md) directly without a VM or external command.

<a id="módulos-embutidos-na-vm"></a>

## Modules embedded in the VM

These Mikasa modules are built into Astra. They do not open a shell or invoke programs of the same names. Use named imports or `import *`. A local module of the same name takes precedence. The loader includes the code in the program tree and portable artifact. These are in-memory APIs, not complete Unix CLI implementations. Native AOT compiles the same functions; see [AOT coverage](en/aot-stdlib-coverage.md) for its limits.

```sh
astra run examples/mikasa/astra-utilities.mika
astra build examples/mikasa/astra-utilities.mika -o demo.ast
astra run demo.ast
```

- **grep**: `grep(text, pattern)` returns lines containing literal text (not a regex). `grep_select(text, pattern, ignore_case, invert)` compares Unicode lowercase forms when requested and preserves the original spelling.
- **awk**: `awk(text, column, separator)` returns one column per line; `awk_field(line, column, separator)` returns one field. Column 0 returns the whole line, 1 is the first field and missing fields become empty strings. A space separator groups spaces and tabs; other separators are literal. Negative columns and empty separators are errors. It does not interpret scripts or CSV.
- **fd**: `fd(root, pattern)` looks for a literal substring in regular filenames and returns sorted paths. An empty pattern selects all. Dot-prefixed entries are skipped by default; `fd_all` includes them.
- **du**: `du(root)` sums logical bytes, not allocated blocks. It includes dot-prefixed entries and counts each hard-link path separately. Both `fd` and `du` accept a file or directory. Traversal is iterative, skips symbolic links and special files and reports read failures, including paths not representable in UTF-8. It does not isolate traversal from concurrent tree changes.
- **jq**: `jq(document, selector)` returns a vector of compact JSON fragments; `jq_raw` unquotes string results and decodes their escapes. It supports identity (`.`), fields with ASCII letters, digits and underscores, nonnegative indices (`.[0]`) and object or array expansion (`.items[].id`). Missing fields or indices produce `null`. Invalid JSON, invalid selectors and incompatible types are errors. The bridge uses the VM's JSON reader. Arbitrary filters are not supported.

The algorithms live in `std/*.mika`. The existing Rust-built VM provides basic filesystem operations and the JSON codec. Once the updated Astra binary is installed, no external toolchain is needed to run these modules.
