# Native CSV in Mikasa

[Portuguese edition](pt-br/astra-csv.md)

Astra compiles the CSV module and example CLI into a standalone Linux x86-64 ELF. Both reading and writing are implemented in [Mikasa](../std/native/csv.mika). The executable uses no VM, Cargo, rustc, shell, dynamic libraries or external CSV command.

```sh
astra native examples/native/csv_filter.mika --target linux-x86_64 -o ./mika-csv
./mika-csv dados.csv > normalizado.csv
printf 'nome,"cidade, uf"\n' | ./mika-csv
```

Fields are comma-separated. The reader accepts LF and CRLF record endings, empty or quoted fields, doubled quotes, line breaks inside quoted fields and an unterminated final record. Output **quotes every field**, doubles literal quotes and ends records with CRLF. Field bytes are preserved, including spaces, Unicode, NUL and embedded CRLF. The reader does not decode a character set, infer headers, convert types or require the same number of fields per row. Invalid quotes and a lone CR outside quotes are errors.

The CLI reads a file, or stdin if the path is absent or is `-`. Use `--` before a filename resembling an option and `--help` for usage. Exit codes: 0 for success, 2 for invalid CSV, usage or I/O errors, and 3 for an oversized record. Syntax and size errors may leave earlier valid records in the output, but never part of an invalid record. Diagnostics give zero-based byte offsets.

<a id="reutilizar-o-módulo"></a>

## Reusing the module

```mika
import { csv_rewrite } from @csv

func IO<void> main() {
    status = csv_rewrite(131072, true)
    if status == 1 { native_exit(2) }
    if status == 2 { native_exit(3) }
}
```

The signature of `csv_rewrite` is `func IO<IntRange<0,2>> csv_rewrite(maximum: IntRange<4,786432>, report: bool)`. It rewrites the active native input to stdout and returns 0, 1 or 2 for success, syntax error or size error respectively. `report` controls stderr diagnostics. The compiler checks the refined bound and rejects calls from a `Pure<T>` function. The limit applies to the **normalized** record, including quotes and CRLF. The CLI uses the maximum of 768 KiB; this does not limit the number of records. Input is read in 64 KiB blocks; the native buffer totals 1 MiB. Do not share this byte buffer with a concurrent operation. Neither the VM nor the Rust transpiler loads the module.

<a id="validar-e-medir"></a>

## Validation and measurement

```sh
cargo test --locked --release -p astra-vm --test native_csv
taskset -c 2 node scripts/bench_astra_csv.mjs target/release/astra
```

The benchmark generates 400,000 records containing quotes, commas, Unicode and multiline fields, checking every output byte against expected output generated directly from the fields. Timings use a warm cache and redirect stdout to `/dev/null`. They include ELF startup, reading, parsing and rewriting CSV, but not compilation. Three warmups and twelve samples yield the median, p90 and individual times.
