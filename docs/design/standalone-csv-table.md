# Standalone CSV byte tables

`std/portable_csv_table.mika` implements bounded CSV parse, validation,
cell lookup, replacement, row append/removal and serialization as pure Mikasa functions.
Copy it next to the application and use `import("portable_csv_table.mika")`.
This profile needs no file or network grants or host broker. Select
`astra native --target windows-x86_64 main.mika -o app.exe` or the
`linux-x86_64` target. The same file import also works in the Astra VM
and `astra run --owned`.

The table is an owned `Vec<int>`, not the ordinary
`csv_text.parse` result `Vec<Vec<String>>`. Each cell holds its exact
UTF-8 bytes in 0 through 255 and ends in -1. Each record ends in -2.
An empty table is `[]`; a blank record with one empty cell is
`[-1, -2]`. Rows can have different widths. The existing `csv_text`
module, named imports and hosted profiles are unchanged.

- `portable_csv_parse_table(text: &str)` materializes all rows and cells.
- `portable_csv_validate_table(table: &Vec<int>)` reports record count
  or a negative error. It rejects malformed sentinels, empty records
  with no fields, non-byte values, incomplete UTF-8, overlong encodings
  and surrogate encodings.
- `portable_csv_table_cell(table, row, column)` copies one cell's UTF-8
  bytes. Indexes are zero-based; empty success differs from a missing cell.
- `portable_csv_set_table_cell(table, row, column, replacement)` copies
  the table with one cell replaced by the supplied UTF-8 byte vector.
  It never changes the caller's input, even if validation fails. To turn
  text into bytes, see `portable_utf8_to_bytes` in `std/portable_data.mika`.
  Replacement takes bytes because standalone native functions do not yet
  mix vector-borrow and scalar-reference parameters.
- `portable_csv_single_cell_row(bytes)` builds one record from a UTF-8
  byte vector. An empty vector creates one empty cell, not a missing row.
- `portable_csv_append_table_row(table, row)` adds one record. The second
  vector must contain exactly one well-formed record, including markers;
  zero records and multiple records are rejected. It does not mutate inputs.
- `portable_csv_remove_table_row(table, row)` removes a zero-based record
  and returns a new table. Missing rows yield -2.
- `portable_csv_stringify_table(table)` returns owned UTF-8 bytes,
  quotes every field, doubles quote bytes, preserves embedded LF/CRLF,
  and emits CRLF after every record, including the final one.

The `Result` functions use numeric errors: -1 for exceeding a limit,
-2 for a missing cell, and -3 for a malformed caller-supplied vector.
The parser reports malformed input at its nonnegative UTF-8 byte offset
(including EOF for an unclosed quote). Caps are 256 KiB of input or
serialized CSV, 4,096 rows, and 16,384 cells. Framed tables reserve
up to 282,624 integers including terminators. APIs do not return
partially parsed or serialized data. Quoting and row break rules match
the ordinary buffered provider.

The regression test compiles actual PE and ELF images, runs the host
image with external tools removed from PATH, compares to VM and owned
VM output, and compares the serialized bytes against the ordinary
buffered writer and an exact UTF-8/CRLF fixture. To also execute the ELF
from Windows, set `MIKASA_TEST_WSL_PORTABLE_CSV=1` with Ubuntu WSL:

```sh
cargo test --locked -p astra-vm --test portable_csv_table_cli
```

The CSV output cap is independent of the 65,536-item input cap of
`text_data.utf8_from_bytes`. A valid serialized CSV vector can exceed that
decoder limit, even when the unquoted source fits. Keep the CSV output as
bytes or use a consumer sized for the CSV output contract.
