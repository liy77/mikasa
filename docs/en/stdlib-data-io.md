# Standard library: data, files and HTTP

[Português (Brasil)](../pt-br/stdlib-data-io.md)

## Run with Mikasa Native

Mikasa compiles to machine code by default. Start with `mikasa run main.mika`. Use `mikasa build main.mika` to produce the executable.

| Execution | Command | Use |
| --- | --- | --- |
| Mikasa Native (AOT) | `mikasa run main.mika` | Default native compilation |
| Astra VM | `astra run main.mika` | Interpretation and .ast artifacts |
| JIT | `mikasa jit main.mika` | Also available with `astra jit main.mika` |
| Mikasa · generated Rust | `mikasa run --backend rust main.mika` | Configured project with Cargo |

Keep the same import across the four paths. For example, `@asm` uses one implementation to assemble WAT and validate the binary. Save this example in `main.mika`. The result is 8, the size of an empty component.

```mikasa
import { assemble_component } from @asm

func main() {
    match assemble_component("(component)") {
        Ok(bytes) => { println(bytes.len()) }
        Err(code) => { println(0-code) }
    }
}
```

Native automatically loads local support for assembly, math, buffers, compression, formats and effects. Use `mikasa run --services main.mika` for trusted programs that need external access. Use `--no-services` to require standalone execution.

## Using the same services on all four backends

Keep your imports and program code when switching backends. The Rust generator compiles the same Mikasa interfaces and reuses the native service code. Modules share `@buffer`, so one can create the bytes another reads. These imports work without `@js`.

- System and state · `@cpu`, `@gpu`, `@io`, `@cell`
- Networking and transport · `@net`, `@quic`, `@tls`, `@http`, `@ws`, `@mqtt`
- Data and compression · `@data`, `@formats`, `@zip`, `@zlib_fast`

Copy the [services example](https://github.com/liy77/mikasa/blob/main/examples/native/services_parity.mika) into `main.mika` in a Mikasa project. It prints `true` 23 times. The example opens loopback sockets on system-assigned ports and closes the resources. It enumerates GPU adapters, checks an invalid index and invalid MQTT arguments and creates an HTTP request without sending it. Use `--services` only with trusted code.

```sh
mikasa run --services main.mika
astra run main.mika
mikasa jit main.mika
astra jit main.mika
mikasa run --backend rust main.mika
```

With `@json`, use `object_keys` to get sorted keys and check `len()` before indexing. The list is read-only. `as_float` reads numbers with a fraction or exponent and returns `json_type` for integers. Native converts decimals in Mikasa, rounding to the nearest 64-bit floating-point value. Both readers also run in standalone executables without services.

```mika
import { decode, as_float, object_keys } from @json

func main() {
    doc = decode("{\"z\":1,\"a\":2}").unwrap()
    keys = object_keys(&doc).unwrap()
    println(keys.len() == 2)
    println(keys[0] == "a")
    println(keys[1] == "z")
    value = decode("-1.25").unwrap()
    println(as_float(&value).unwrap() == -1.25)
}
```

## 1. Read typed data and complete UTF-8 characters

Choose the Result-returning JSON and CSV APIs when an invalid input must be reported rather than mistaken for a valid empty answer. These functions do not read files or make requests; pass them text you already have.

**JSON:** `json.decode` rejects malformed input. `json.lookup` takes a JSON Pointer: `""` selects the root, `/items/0` selects an array item, `~1` escapes a slash and `~0` escapes a tilde. `Ok(None)` means missing; `Ok(Some(node))` can still be the JSON value `null`. Inspect with `kind` or a typed reader such as `as_int`. A type error is not coerced into zero, false, or empty text. Keep older coercing helpers only where their behavior is deliberate.

```mika
import { decode, lookup, kind, as_int } from @json

func main() {
    match decode("{\"a/b\":null,\"items\":[7]}") {
        Ok(doc) => {
            match lookup(&doc, "/a~1b") {
                Ok(Some(node)) => { println("present: {}", kind(&node)) },
                Ok(None) => { println("unexpected missing key") },
                Err(code) => { println("lookup error: {}", code) },
            }
            match lookup(&doc, "/absent") {
                Ok(Some(_)) => { println("unexpected key") },
                Ok(None) => { println("absent: missing") },
                Err(code) => { println("lookup error: {}", code) },
            }
            match lookup(&doc, "/items/0") {
                Ok(Some(node)) => {
                    match as_int(&node) {
                        Ok(value) => { println("first item: {}", value) },
                        Err(code) => { println("type error: {}", code) },
                    }
                },
                Ok(None) => { println("unexpected missing index") },
                Err(code) => { println("lookup error: {}", code) },
            }
        },
        Err(code) => { println("parse error: {}", code) },
    }
}
```

[Full example: stdlib-typed-json.mika](../../examples/mikasa/stdlib-typed-json.mika)

A JSON document is capped at 256 KiB and each pointer at 4,096 bytes and 128 segments. `object_keys` returns sorted keys; `array_len` reports the length of an array. `as_float` does not coerce integers. Handle the returned error code: `json_invalid` is invalid syntax, `json_pointer` a malformed pointer, `json_index` invalid index notation, `json_type` a mismatched type, `json_integer_range` an integer outside the supported range, and `json_limit` a tripped limit.

**CSV:** `csv_text.parse` accepts comma-separated rows, quoted commas, doubled quotes and line breaks inside quoted fields. `csv_text.stringify` emits all fields quoted, doubles literal quotes and terminates rows with CRLF. It does not guess headers or convert field types. Both return `Err` for invalid or oversized requests instead of returning partial rows.

```mika
import { parse, stringify } from @csv_text

func main() {
    match parse("name,\"city,state\"\r\nAda,\"North, NE\"\r\n") {
        Ok(rows) => {
            match stringify(&rows) {
                Ok(encoded) => {
                    match parse(&encoded) {
                        Ok(reparsed) => { println("records after round trip: {}", reparsed.len()) },
                        Err(code) => { println("parse error: {}", code) },
                    }
                },
                Err(code) => { println("encode error: {}", code) },
            }
        },
        Err(code) => { println("parse error: {}", code) },
    }
}
```

[Full example: stdlib-csv.mika](../../examples/mikasa/stdlib-csv.mika)

The buffered module is `csv_text`. Empty input produces zero records; a blank line contains one empty field. Limits are 256 KiB of text, 4,096 records and 16,384 total fields. Errors include `csv_syntax:<offset>` (a zero-based byte position), `csv_limit` and `csv_empty_row` (trying to encode a record with no fields). The [native streaming CSV](https://github.com/liy77/mikasa/blob/main/docs/en/astra-csv.md) uses a different API.

**UTF-8:** A byte offset is not a character index. `utf8_bytes_first_invalid` returns the zero-based offset at which a malformed sequence begins (including when a continuation is missing or malformed), or `-1` for a valid vector. Empty input and NUL are valid. The existing append helper is unchanged: check appendability with `utf8_can_append_bytes` when you need a boolean, and keep the destination valid and distinct. A scalar count is not a count of user-visible characters.

**Buffered text:** `text_data` counts or slices Unicode scalars (start inclusive, end exclusive), converts between text and UTF-8 bytes, and removes duplicate integers in first-occurrence order. The limit is 65,536 bytes or items as applicable. UTF-8 decoding rejects integers outside 0–255 and reports malformed input by byte offset. For examples, see the [text and vectors reference](https://github.com/liy77/mikasa/blob/main/docs/en/text-data.md).

```sh
astra run examples/mikasa/stdlib-typed-json.mika
mikasa run --backend rust examples/mikasa/stdlib-typed-json.mika
astra run examples/mikasa/stdlib-csv.mika
mikasa run --backend rust examples/mikasa/stdlib-csv.mika
```

### Standalone AOT text

With `astra native`, import the five named `text_data` functions in the table. The executable needs no companion Astra process. Consume results in exhaustive `match` or an immediate `.unwrap()`. `scalar_slice` indexes Unicode scalars; native storage for newly created strings has a 1 MiB total budget per process. `utf8_from_bytes` produces a string independent of the consumed vector. It rejects vectors over 65,536 items and integers outside 0–255 before checking the encoding. Malformed UTF-8 reports the byte offset where the invalid sequence begins, without replacing characters.

### Buffered CSV in the JIT subset

Feature-enabled JIT admits the named `csv_text.parse` and `csv_text.stringify` calls with immediate `.unwrap()` or an unguarded `match` of `Ok` and `Err`. Parsed tables are read-only: check table and row `.len()`, index a parsed cell as `rows[i][j]`, and stringify a parsed table. This subset does not construct or mutate arbitrary nested vectors. Each invocation allows up to 16 tables and 1 MiB of aggregate input-byte weight, in addition to grammar limits and JIT fuel. [Executed fixture](https://github.com/liy77/mikasa/blob/main/tests/fixtures/jit_csv_text.mika).

```sh
cargo test --locked -p astra-vm --features jit --test jit_csv_cli
```

### Standalone AOT CSV normalization

`import { normalize } from @csv_text` accepts UTF-8 text and returns `Result<String, String>` in generated Rust, the VM, and the unlocked `astra native` profile (Windows/Linux x86-64). It parses the entire input, then emits canonical CSV: every field quoted, embedded quotes doubled, and CRLF record endings. Input and output each keep the 256 KiB CSV cap, independent of `text_data`. Invalid syntax returns `csv_syntax:<byte offset>`; limits return `csv_limit`. `astra native` also supports the local-table subset described below. It does not read files or stdin. Standalone AOT uses the existing 1 MiB cumulative budget for runtime-created text; ordinary JIT does not yet implement `normalize`. [Runnable example](../../examples/mikasa/csv_normalize.mika).

A parsed table stays in the function that consumes it. Bind `parse(text).unwrap()` to a local (use `mut` to edit) or inspect it with an exhaustive `Ok`/`Err` match. Supported uses are `rows.len()`, `rows[i].len()`, `rows[i][j]`, plain assignment to a cell of a mutable local, and `stringify(&rows)`. The native compiler does not expose a general `Vec<Vec<String>>` ABI: passing or returning tables, binding individual rows, inserting rows, and stringifying arbitrary nested vectors are not supported in this profile. Edits must fit the native bounded table storage. [Read, edit and serialize example](../../examples/mikasa/csv_edit.mika).

### Standalone AOT CSV tables

Import a project-local copy of `portable_csv_table.mika` to materialize a table, inspect and replace cells, append or remove rows, and serialize CSV bytes. The executable does this independently. Its representation is a framed `Vec<int>` of bytes, not the ordinary `csv_text` `Vec<Vec<String>>`. See [API, limits and example](../design/standalone-csv-table.md).

### Hosted CSV tables

The `astra native-hosted-csv` profile also accepts `csv_text` to parse tables, inspect cells, replace values and append or remove rows. `stringify` emits CRLF record endings and preserves line breaks within cells. The PE/ELF child executes the program logic; a separate Astra process maintains the tables. This is not the freestanding AOT CSV API. [Example and limits](../design/hosted-native-file.md#bounded-csv-tables).

### Hosted lookup of one literal CSV cell

The separate `astra native-hosted-csv` profile checks literal CSV with the buffered parser and gives one cell to the native x86-64 child. `hosted_csv.csv_cell` takes three literals: the CSV, a nonnegative zero-based row and a nonnegative zero-based column. Success returns its byte length: zero is a valid empty cell, and `null` remains ordinary text.

Inside the `Ok` branch, the native program can index bytes, count Unicode scalars, or compare the cell to literal text. Errors distinguish malformed CSV (`-1`), an absent cell (`-2`) and a limit (`-3`). It does not read files or return nested rows or a `String`. Windows x86-64 defaults to native PE; `--wsl` selects the ELF in Ubuntu WSL. Linux x86-64 defaults to ELF. Neither enables complete `csv_text` in standalone AOT. [Limits and tests](https://github.com/liy77/mikasa/blob/main/docs/design/hosted-native-file.md#literal-csv-cell-profile).

```sh
astra native-hosted-csv tests/fixtures/hosted_csv_main.mika --trace
```

### Typed JSON in the JIT subset

Feature-enabled JIT accepts `decode`, `lookup`, `kind`, `as_int`, `as_float`, `as_bool`, `as_string`, `array_len`, `object_keys` and `encode` from `json`. The document is opaque and belongs to one execution. `as_float(&doc).unwrap()` returns a floating-point number and rejects JSON integers. Use `object_keys(&doc).unwrap()` on an object, then `keys.len()` or `keys[0]` to read its sorted keys. Check the length before indexing. The list is read-only; this profile does not expose general-purpose `Vec<String>`, `Result` or `Option` values.

Consume `decode` and fallible projections with an immediate `.unwrap()` or simple exhaustive `Ok`/`Err` match. For `lookup`, use `.unwrap().unwrap()` when a value is known to exist, or an unguarded `match` with `Ok(Some(x))`, `Ok(None)` and `Err(e)`. Each invocation retains up to 32 documents and 32 key lists under a shared 1 MiB input-weight budget, conservatively charging root size for subtrees. This is not a measurement of allocations. Parsing and copying also charge guest fuel. [Executed fixture](https://github.com/liy77/mikasa/blob/main/tests/fixtures/jit_json.mika). [Float and keys example](https://github.com/liy77/mikasa/blob/main/tests/fixtures/jit_json_projections.mika).

```sh
cargo test --locked -p astra-vm --features jit --test jit_json_cli
```

### Portable data checks, not the full buffered APIs

The count and validation helpers in `portable_data` take UTF-8 text and return `Result<int,int>`. They do not validate arbitrary byte buffers or allocate CSV fields, files, or new strings. Use them for counting or validation; keep `json`, `csv_text`, `text_data` and `fs` for richer values on the backends that provide them.

- `portable_scalar_count(text)` counts Unicode scalar values, not bytes or grapheme clusters. `Err(-1)` means the input exceeded 65,536 UTF-8 bytes.
- `portable_csv_row_count(text)` validates the buffered CSV grammar and counts records, without returning their fields. `Err(-1)` means the 256 KiB, 4,096-record or 16,384-field bound was exceeded. Other errors report the zero-based UTF-8 byte offset, including EOF for an unclosed quote.
- `portable_relative_segments(path, windows)` counts relative path components, ignoring empty and `.` segments. Its `Err` codes are `-1` for more than 4,096 bytes, `-2` for an empty/rooted path, no components, or a Windows-style colon, `-3` for `..`, and `-4` for a NUL byte. `windows: true` recognizes both slashes. This is not a path join, file read, OS filename validator, or containment check.

The x86-64 Windows PE and the x86-64 Linux ELF (Ubuntu on WSL) were executed and matched the reference output.

Use `from @portable_data` with explicit names in ordinary programs. For locked AOT builds or to serialize an owned artifact, copy `std/portable_data.mika` into the project and use `import("portable_data.mika")` so the source is recorded. The feature-enabled Windows JIT also executed the same output with the named import.

### Portable UTF-8 byte extraction

Import `portable_utf8_to_bytes` and `portable_scalar_slice_bytes` from `portable_data`. Both return `Result<Vec<int>,int>`: each integer from 0 to 255 represents a byte. The first returns all bytes; the second takes a half-open Unicode scalar range `[start, end)`, not byte or grapheme indices. Inputs over 65,536 UTF-8 bytes return `Err(-1)`; invalid ranges return `Err(-2)`. A valid empty range returns `Ok([])`.

Direct AOT now also accepts the checked `Result<Vec<int>, int|bool>` shape; it does not add owned strings, nested CSV rows or JSON objects. Use an explicit `match` for the result in the ordinary VM. [Executed fixture](https://github.com/liy77/mikasa/blob/main/tests/fixtures/owned_vector_result.mika).

```sh
cargo test --locked -p astra-vm --features jit --test owned_vector_result_cli
```

### Portable JSON scalar slice

`std/portable_json.mika` is an explicit local source import. It checks a whole input containing only JSON `null`, a boolean or a signed 64-bit integer. `portable_json_atom_kind` returns `Ok(0)` for null, `Ok(1)` for booleans and `Ok(2)` for integers. `portable_json_integer` and `portable_json_bool` return their corresponding typed values.

Codes are `Err(-1)` for invalid input or a value outside this subset, `Err(-2)` for the wrong supported type, `Err(-3)` for an integer out of range, and `Err(-4)` for input over 4,096 UTF-8 bytes. A string, array, object, decimal, or exponent can be valid JSON and still be rejected here. This is not a JSON document parser or a substitute for `json.decode` and `lookup`.

Copy `std/portable_json.mika` alongside the program and use `import("portable_json.mika")`. The checks compared VM, release Rust, Windows PE, Linux ELF in WSL, and feature-enabled JIT. The JIT repeated all 24 results, including 4,096/4,097 bytes and the limits of `i64`. On Windows with Ubuntu WSL, add `--wsl` to the Python test to run the ELF; this is not implied by a successful cross-build.

Repeat the portable subset checks

```sh
cargo test --locked -p astra-vm --features jit --test portable_data_cli
python tests/portable_json_cli.py --mikasa path-to-mikasa --astra path-to-astra --jit-astra path-to-enabled-astra
```

### Standalone AOT JSON lookup

`portable_json_locate` validates the entire document and applies an RFC 6901 JSON Pointer to objects and arrays up to 64 KiB. It returns the value kind and its byte range in the original input. A JSON null is distinct from absence or error. The executable needs no companion process, but the result is not the ordinary `json` API's `JsonDocument`. See [limits and examples](../design/standalone-json-document.md).

### Hosted JSON documents

The experimental `astra native-hosted-json` profile runs a Windows PE or Linux ELF child (x86-64), not the VM or JIT. Use the separate `hosted_json` imports to parse a document, navigate objects and arrays with literal JSON Pointers, read sorted keys, or produce canonical JSON. Exhaustive matches distinguish a missing path, a present `null`, and an invalid pointer. The child inspects returned text and keys through bounded accessors; floats expose their exact bits, not AOT float arithmetic. This is not the ordinary `json` API or a generic `String`/`Vec<String>` runtime.

Windows x86-64 defaults to native PE and Linux x86-64 to ELF. From Windows, add `--wsl` only to launch the ELF in Ubuntu WSL. This does not add `json.decode` to standalone AOT, produce a self-contained program, or sandbox arbitrary native code. [Profile limits and errors](https://github.com/liy77/mikasa/blob/main/docs/design/hosted-native-json.md).

```sh
astra native-hosted-json tests/fixtures/hosted_json_objects.mika --trace
```

## 2. Bound file operations and replace a complete file

Import `join_path`, `read_text_bounded`, `list_sorted` and `write_text_atomic` from `fs`. Use these Result-returning forms where an empty file, an empty directory and a failed read must stay distinct. Legacy convenience APIs keep their earlier behavior.

`join_path(base, child, style)` joins text for `posix`, `windows` or `host`. A rooted child, drive prefix or `..` is rejected. This is lexical only: it does not resolve symlinks or prove confinement to a directory. Authorize real filesystem paths separately.

`read_text_bounded(path, max_bytes)` requires a limit from 0 through 16 MiB and rejects invalid UTF-8 or over-limit content without returning partial text. `list_sorted(path, max_entries)` returns sorted immediate UTF-8 names, not a recursive listing, with limits on entries and total names. A failed listing is not treated as an empty directory.

`write_text_atomic(path, text)` creates a unique scratch directory beside the target, writes and syncs the staged file inside it, then replaces the destination in one operation on the same filesystem. A failure before replacement leaves the prior destination alone. This is not an interprocess lock, a promise that metadata is preserved, or a guarantee that the directory entry survives sudden power loss.

A listing is limited to 4,096 entries and 1 MiB total name bytes. Distinguish failures such as `not_found`, `byte_limit_exceeded`, `entry_limit_exceeded` and `invalid_utf8`. Try the [read, list and replace example](https://github.com/liy77/mikasa/blob/main/docs/en/portable-files.md) using virtual files.

Track reads and writes with `#[needs(fs)]` when declaring effects; printing requires `io` too. The annotation does not grant OS permissions or isolate filesystem access. Use a disposable directory for a real write and `astra test` for supported virtual file fixtures.

```mika
import { join_path } from @fs

func main() {
    match join_path("examples/mikasa", "notes.txt", "posix") {
        Ok(path) => { println("path: {}", path) },
        Err(code) => { println("path error: {}", code) },
    }
    match join_path("examples/mikasa", "../notes.txt", "posix") {
        Ok(_) => { println("unexpected unsafe child") },
        Err(code) => { println("rejected: {}", code) },
    }
}
```

[Full example: stdlib-paths.mika](../../examples/mikasa/stdlib-paths.mika)

Relative paths follow the process working directory. Astra starts from the invocation directory; generated Rust launched by Mikasa normally starts under `dist/rust`. For matching host behavior, pass the same authorized absolute paths. Astra test fixtures keep their own virtual paths.

The path example only joins text. It does not create, read or replace a real file.

```sh
astra run examples/mikasa/stdlib-paths.mika
mikasa run --backend rust examples/mikasa/stdlib-paths.mika
```

### Hosted read of one UTF-8 file

The separate `astra native-hosted-file` profile reads one regular file chosen by the host with `--allow-read`. The program does not choose the path. On Windows x86-64 it runs a native PE by default or a Linux ELF using `--wsl`; either way, the path belongs to the Windows filesystem. On Linux x86-64 it runs an ELF. This profile is not an OS sandbox.

`hosted_file.read_text_limit` takes a literal limit up to 65,536 UTF-8 bytes and returns a byte length or an error code. The native program can index bytes, count Unicode scalars and compare literal text, but receives no `String` and does not open files itself. It does not list or write and does not replace `fs`. To try the fixture, create `granted.txt` with up to five UTF-8 bytes. [Limits, permissions and errors](https://github.com/liy77/mikasa/blob/main/docs/design/hosted-native-file.md).

```sh
astra native-hosted-file tests/fixtures/hosted_file_main.mika --allow-read ./granted.txt --trace
```

With the `jit` feature, `astra jit-hosted-file` runs the same closed profile as Cranelift machine code. The host checks and compiles the source before reading its one granted path. The guest receives fixed UTF-8 bytes for that invocation and cannot open more files, list or write. Output is capped at 64 KiB and released only on success. It does not use the VM or WSL, extend ordinary JIT filesystems, or provide an OS sandbox.

```sh
astra jit-hosted-file tests/fixtures/hosted_file_main.mika --allow-read examples/mikasa/portable-fs-a.txt --trace
cargo test --locked -p astra-vm --features jit --test jit_hosted_file_cli
```

## 3. Make an HTTP request only with an explicit grant

Use `http_guarded.get_text(url, timeout_ms, max_bytes)` through the Astra VM's `run-guarded` entry point. This is a separate client from the legacy `http` module, not a global permission toggle. It starts denied; grant only the origin required by an authorized request.

Use `astra run-guarded` for the VM. The separate `mikasa run-guarded-rust` route compiles only a closed one-request example with a literal URL and limits, then brokers the request through the same guarded launcher. It is not ordinary `mikasa run --backend rust`, general Rust transpilation, standalone Mikasa Native or ordinary JIT, a standalone HTTP executable, or an OS sandbox. The launcher retains the grant; the compiled example receives only the bounded result. Use a trusted Rust compiler and linker for this route.

For JIT, use `mikasa jit-guarded` with the `jit` feature enabled. The Rust and JIT profiles accept the same closed subset: one call with a literal URL and limits. The JIT compiles to Wasm and executes Cranelift machine code, with the grant and network held by the host. It does not use an interpreter, Cargo, or a Rust compiler, and does not change ordinary `mikasa jit` or standalone AOT. Without a grant it returns `http_denied` without connecting.

For AOT, the experimental `mikasa aot-guarded` profile compiles the same closed source into a Windows PE or Linux ELF (x86-64). The Mikasa launcher owns the grant, makes the request, and gives the native child only the bounded result. Windows x86-64 defaults to a native PE; `--wsl` explicitly launches the Linux ELF under Ubuntu, with the test server still on Windows. Linux x86-64 defaults to ELF. This never grants network access to the child or changes standalone AOT.

Use a local loopback test server for the example. Grant its exact origin (scheme, host and port), set an explicit deadline and limit, and handle both `Err(code)` and a completed HTTP response. On success `status` is the HTTP code, `ok` indicates 2xx, and `body` is text. An HTTP 404 is not itself a transport error.

Only GET is supported. Plain HTTP accepts only numeric loopback; an HTTPS hostname requires a host-selected IP via `--http-connect-ip`. TLS validation stays enabled. A grant permits up to 16 started requests, and each call needs 1–30,000 ms and 1–1,048,576 bytes. The deadline covers connection, TLS, headers and body. A 3xx response is rejected as `http_redirect`; only uncompressed UTF-8 bodies are accepted.

No implicit redirects, cookies, credentials, proxies or DNS. The guarded CLI is not a process sandbox; filters and host limits apply to its supported routes. A returned deadline or cancellation error does not imply the remote server never received the request.

Without a valid grant the call returns `http_denied`. Other failures include `http_deadline`, `http_body_limit`, `http_invalid_utf8` and `http_cancelled`. A trusted embedding host can set a cancellation flag during I/O; the loop checks it periodically. Interrupting the CLI stops the process, not actions already performed by the server.

```mika
import { get_text } from @http_guarded

func main() {
    match get_text("http://127.0.0.1:8089/", 1500, 4096) {
        Ok(response) => { println("{} {}", response.status, response.body) },
        Err(code) => { println("request error: {}", code) },
    }
}
```

[Full example: stdlib-http-guarded.mika](../../examples/mikasa/stdlib-http-guarded.mika)

The example leaves the response-printing function unannotated because member access is outside the current static `needs` subset. The explicit host grant is still required.

The guarded launcher reads one bounded source entry. It does not follow local source imports or load a native/GUI bridge or VM artifact. Only its allowlisted named imports and the granted HTTP client are available; the legacy network and process APIs are not a fallback.

In one terminal, run this disposable loopback responder. In another, run the guarded client. Stop the responder with Ctrl+C when finished.

```sh
node -e "require('node:http').createServer((_req, res) => { res.setHeader('Content-Type', 'text/plain'); res.end('hello'); }).listen(8089, '127.0.0.1')"
astra run-guarded --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
mikasa run-guarded-rust --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
mikasa jit-guarded --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
mikasa aot-guarded --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
```

## Hosted ML-KEM-768, closed profile

The optional `astra jit-pqc` profile runs a closed local example with explicit authorization for the ML-KEM-768 provider. Private keys and secrets stay in the host; the example does not read or print those values. The profile does not accept external key or ciphertext bytes, enable `pqc` in ordinary `astra jit`, or run under standalone AOT. Use the ordinary VM/Rust API for public bytes and ciphertext interoperability. [Profile restrictions](https://github.com/liy77/mikasa/blob/main/docs/en/astra-jit-pqc.md).

```sh
astra jit-pqc --allow-ml-kem768 examples/mikasa/ml-kem-768-jit.mika
```

The separate `astra native-hosted-pqc` profile uses Astra's direct emitter to produce a Windows PE or Linux ELF (x86-64), while the provider and all key material stay in the host. Windows defaults to native PE and Linux to ELF; on Windows, `--wsl` explicitly chooses the Linux ELF in Ubuntu WSL. The profile does not accept external wire bytes or enable `pqc` in standalone AOT. [Hosted native profile](https://github.com/liy77/mikasa/blob/main/docs/en/astra-hosted-native-pqc.md).

```sh
astra native-hosted-pqc --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
```

### Listing and writing with explicit grants

The hosted modes also accept a subset of the ordinary `fs.read_text_bounded`, `fs.list_sorted` and `fs.write_text_atomic` spellings. The literal relative leaf in source must match the last component of the separately granted absolute path. The same source can run on the VM, but AOT still authorizes access through the Astra launcher. It does not grant ambient filesystem access.

Use `astra native-hosted-list FILE.mika --allow-list ABSOLUTE_DIRECTORY` for names or `astra native-hosted-write FILE.mika --allow-write ABSOLUTE_FILE` for atomic replacement. The host grants the path; the source does not select it. Failures are not treated as empty lists or a successful write. See [examples and limits](../portable-files.md#hosted-aot-directory-listing-and-replacement).

### Standalone Unicode codecs and CSV shape

The following named `@portable_data` helpers do not require the host broker.
Unicode conversions return `Result<Vec<int>,int>`: UTF-8 byte vectors, UTF-16
code-unit vectors (not endian-dependent binary strings), or Unicode scalar
vectors as indicated. They preserve NUL and supplementary-plane codepoints.
No BOM is inserted or removed. They do not implement Unicode normalization
or grapheme segmentation.

| Function | Result on success |
| --- | --- |
| `portable_utf8_to_scalars(text)` | Unicode scalar values |
| `portable_scalars_to_utf8(&scalars)` | UTF-8 byte values |
| `portable_utf8_to_utf16(text)` | UTF-16 code units, including surrogate pairs |
| `portable_utf16_to_scalars(&units)` | Unicode scalar values |
| `portable_utf16_to_utf8(&units)` | UTF-8 byte values |
| `portable_csv_column_counts(text)` | Number of fields in each record |
| `portable_csv_is_rectangular(text)` | True if all records have the same number of fields (including empty input) |

Unicode errors are -1 for input/output above 65,536 bytes/items, -2 for
invalid scalar values or malformed UTF-16 code units. A UTF-8 input is a
language string; to validate unknown bytes use the existing strict
`utf8_from_bytes` operation. CSV uses the same 256 KiB, 4,096-record and
16,384-field boundaries and syntax-byte error offsets as `portable_csv_row_count`.
CSV shape validates the entire document without creating nested record
strings or silently accepting malformed quotes.

```mika
import { portable_utf8_to_scalars, portable_csv_column_counts } from @portable_data
func main() {
    match portable_utf8_to_scalars("é🦀") {
        Ok(values) => println(values[1]),
        Err(code) => println(code),
    }
    match portable_csv_column_counts("a,b\n1,2") {
        Ok(columns) => println(columns[1]),
        Err(code) => println(code),
    }
}
```

Output: `129408`, then `2`. Full example:
[portable_unicode_csv.mika](https://github.com/liy77/mikasa/blob/main/examples/native/portable_unicode_csv.mika).

The full fixture executed 22 assertions on ordinary VM, ownership-checked
VM, standalone Linux ELF (empty PATH), and generated Rust. Both x86-64
artifacts were emitted: ELF 30,088 bytes (29.38 KiB), PE 31,232 bytes
(30.50 KiB). This is executable file size, not RAM or timing; the PE was
not executed in this Linux verification.

## Coverage by operation

| API family | Mikasa Native (AOT) | Astra VM | JIT | Mikasa · generated Rust |
| --- | --- | --- | --- | --- |
| @asm · WAT, Component Model | assemble_wat | assemble_wat | assemble_wat | assemble_wat |
| Native OS byte-bank I/O, env/process, IPv4 TCP/UDP | Windows x86-64 PE and Linux ELF; bounded byte bank and client sockets [limits](astra-native-streams.md) | Not this API | Not this API | Not this API |
| Time · `@time` | Duration, Instant, SystemTime | Duration, Instant, SystemTime | Duration, Instant, SystemTime | Duration, Instant, SystemTime |
| Generic collections | Open-addressed HashMap/HashSet, circular VecDeque and scalar iterators [limits](native-collections.md) | int/bool scalar lanes | Not verified for this expansion | Rust companion module |
| Native numeric and collection helpers | Windows PE and Linux ELF executed | Named portable modules | Not verified for this expansion | Seven portable modules |
| Atomics and synchronization | 21 atomic operations, threads, channels and locks | 21 atomic operations, threads, channels and locks | 21 atomic operations, threads, channels and locks | 21 atomic operations, threads, channels and locks |
| Streams and compression | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress |
| Typed JSON · `json.decode`, `lookup` | `decode`, `lookup`, `kind`, `as_int`, `as_float`, `as_bool`, `as_string`, `array_len`, `object_keys`, `encode` | Ordinary source VM and ordinary VM artifact | Named read operations, including `as_float` and `object_keys` | Supported |
| CSV in memory · `csv_text` | `parse`, `stringify`, and `normalize` | Ordinary source VM and ordinary VM artifact | Parses and stringifies read-only tables; no matrix construction | Supported |
| Hosted lookup of one literal CSV cell · `hosted_csv` | Hosted Windows x86-64 PE and Linux x86-64 ELF | Not this profile | Not this profile | Not this profile |
| Hosted CSV tables · `csv_text` profile | PE and ELF: edit cells/rows and stringify | Not this profile | Not this profile | Not this profile |
| Portable byte-based CSV table · `portable_csv_table.mika` | Executed in PE and ELF without a host | Verified | Not verified in this matrix | Fixture verified |
| Owned text and collection helpers · `text_data` | `scalar_count`, `scalar_slice`, `utf8_to_bytes`, `utf8_from_bytes`, `stable_unique_ints` | Ordinary VM | Five functions; direct call with `.unwrap()` or restricted `match` | Supported |
| Portable text, CSV and path checks · `portable_data` | Windows PE and Linux ELF executed | Ordinary VM verified | Feature-enabled Windows JIT executed | Verified |
| Portable UTF-8 byte extraction · `portable_data` | Windows PE and Linux ELF executed | Ordinary VM, with explicit `match` | Feature-enabled Windows JIT executed | Verified |
| Bounded JSON atoms · `portable_json.mika` file | Windows PE and Linux ELF executed | Ordinary VM verified | Feature-enabled Windows JIT executed | Verified |
| Hosted JSON documents · `hosted_json` | Hosted Windows x86-64 PE and Linux x86-64 ELF | Not available | Not available | Not available |
| Portable JSON lookup · `portable_json_locate` | Executed in PE and ELF without a host | Verified | Fixture verified | Fixture verified |
| Portable UTF-8 slice · `std/utf8.mika` source import | See [portable subset and target limits](https://github.com/liy77/mikasa/blob/main/docs/en/portable-utf8-map.md) | Ordinary VM | See [checked JIT subset](https://github.com/liy77/mikasa/blob/main/docs/en/astra-jit.md); do not assume every buffer helper | Supported |
| Bounded files · `fs` | Named `join_path`, `read_text_bounded`, `list_sorted`, and `write_text_atomic` on Windows PE and Linux ELF | Ordinary VM; supported virtual cases via `astra test` | Named bounded functions on the feature-enabled JIT | Supported with real host paths |
| Hosted read of one UTF-8 file · `hosted_file` | Hosted Windows x86-64 PE and Linux x86-64 ELF | Not this profile | Feature-enabled `astra jit-hosted-file` only | Not this profile |
| Hosted listing and atomic write · `hosted_file` | PE/ELF with separate grants and no fallback | Not this profile | Not available | Not this profile |
| Guarded HTTP · `http_guarded` | Hosted Windows PE and Linux ELF; `mikasa aot-guarded` only | Only `astra run-guarded` with an origin grant | Feature-enabled `mikasa jit-guarded` only | Restricted `mikasa run-guarded-rust` only |
| ML-KEM-768 · `pqc` | Not supported | Ordinary source VM only | Not supported | Supported via the provider |
| Hosted ML-KEM-768, closed profile | Windows PE and Linux ELF; authorized `native-hosted-pqc` | Not this profile | Explicitly authorized `astra jit-pqc` only | Not this profile |

## System services and memory

Use [@system](native_services_system.md) to query the environment or request a permission. Use `@buffer` to share bytes between calls. Use `mikasa run --services main.mika` for Native host access. Permission queries share the host implementation with VM, JIT and generated Rust.

### Checking parity

The test runs the same Mikasa file with each command. It compares expected `@atomic`, `@sync` and `@time` values as well as Base64, CSV and zlib bytes. Use JIT-enabled binaries. Thread tests use named functions.

```sh
node scripts/test-system-backends.mjs target/debug/mikasa target/debug/astra
```

### Text and bytes with @crypto

The [crypto_parity.mika](https://github.com/liy77/mikasa/blob/main/examples/native/crypto_parity.mika) example uses the byte services from `@data`. Import the functions by name. `hex_decode` and `base64_decode` return UTF-8 text. Invalid input, non-UTF-8 output and empty input all produce an empty string. Use padded Base64. For arbitrary bytes or distinct errors use `@data` with `@buffer`.

The test accepts example names to run a subset. The first case below checks encodings, digests and HMAC. The second sends a vector to a worker and reuses resources after the last `drop`.

```sh
node scripts/test-system-backends.mjs target/debug/mikasa target/debug/astra crypto_parity arc_vectors
```

### Extract one field with @awk

Import `awk_field` by name to read one field. The first field is 1. Field 0 returns the entire record. A space separator groups spaces and tabs. Other separators are literal and can contain multiple characters. A negative index, empty separator or missing field returns empty text in this function. The `awk` function that returns a list of rows still requires text vector support.

```mikasa
import { awk_field } from @awk

func main() {
    println(awk_field("um::dois::três", 2, "::") == "dois")
    println(awk_field("  a\t b   c", 2, " ") == "b")
    println(awk_field("um→ação", 2, "→") == "ação")
    println(awk_field("a,,b", 2, ",") == "")
    println(awk_field("x,y", 0, ",") == "x,y")
    println(awk_field("x,y", 3, ",") == "")
}
```
