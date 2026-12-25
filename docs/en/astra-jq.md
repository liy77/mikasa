# `mikasa jq`: streaming JSON in the Astra executable

[Português (Brasil)](../pt-br/astra-jq.md)

`mikasa jq` runs inside the compiled Mikasa executable. It does not start jq, the VM, Cargo, rustc or a shell to read or filter data. It is neither a freestanding Mikasa program nor a complete jq implementation.

```sh
mikasa jq -r '.items[] | .["display name"]' response.json
mikasa jq -c '.[-1] | length' arrays.jsonl
mikasa jq -r 'select(.level == "warn") | .message' events.jsonl
mikasa jq -ce '.ok' checks.json
mikasa jq -c '.status' first.json - second.json
```

Supported filters include identity (`.`), fields (`.name`, `.["display name"]`), integer indices (including negative ones), array and object iteration (`.[]`), `length` for strings, arrays, objects and null, and pipelines (`|`). `select(path == value)` and `select(path != value)` retain the entire document when the test passes. Paths use keys and indices without expansion; comparison values can be JSON strings, booleans or null. Missing fields and indices return null. Objects are iterated in sorted key order, not input order. General expressions, modules, variables, `--slurp` and full jq's other options are not supported.

Input: zero or more JSON values per file, including multiline JSON. With no file or with `-`, the command reads stdin. It processes documents separately without keeping a list of all documents or results in memory. The default limit is 16 MiB of input per value including leading whitespace; `--max-value-bytes` can raise it to 64 MiB. The parser also limits nesting depth. A value in memory may be larger than its JSON representation; the limit does not bound total process memory. Errors can occur after earlier results have been emitted.

Output: indented JSON by default. `-c` writes one compact result per line, `-r` writes strings without JSON quotes and `--unbuffered` flushes after every result for long pipelines. `-n` uses a single null input. Success normally returns 0. With `-e`, a final false or null returns 1, and no results returns 4. Error codes: 2 for usage or I/O, 3 for invalid filters, 4 for invalid JSON or an exceeded limit and 5 for an incompatible filter input type.
