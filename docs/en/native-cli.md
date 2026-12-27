# Native-first CLI and built-in tools

[Português (Brasil)](../pt-br/native-cli.md)

Mikasa is the main command for programs and tooling. Native AOT is the default for ordinary source on Windows/Linux x86-64. The native compiler emits actual machine code; it never silently retries unsupported source using the VM or Cargo. Existing specialized Astra commands remain compatibility entry points.

## One command per intent

| Intent | Command |
| --- | --- |
| Check syntax and imports | `mikasa check main.mika` |
| Check native target | `mikasa check --backend native main.mika` |
| Compile and run native | `mikasa run main.mika` |
| Run native with managed host services | `mikasa run --services main.mika` |
| Generate a standalone executable | `mikasa build main.mika -o app` |
| Cross-compile Windows PE | `mikasa build main.mika --target windows-x86_64 -o app.exe` |
| Interpret with VM | `mikasa run --backend vm main.mika` |
| Generate a VM artifact | `mikasa build --backend vm main.mika -o app.ast` |
| Run Rust/Cargo | `mikasa run --backend rust main.mika` |
| Generate Rust project | `mikasa build --backend rust main.mika` |
| Run JIT (feature-enabled) | `mikasa run --backend jit main.mika` |

A native service run uses the actual PE/ELF machine-code guest and an explicit host companion for managed I/O. It is not a freestanding artifact or sandbox. On other host architectures, select a supported execution backend. Use `--help` for options and [CLI reference](cli-reference.md) for complete help.

## Data from the terminal

The utilities run inside the compiled Mikasa host executable, with no separate external jq/awk/grep/FD executable, interpreter or Cargo subprocess. They implement documented subsets, not complete drop-in replacements for GNU tools.

```sh
mikasa jq -r '.items[] | .name' response.json
mikasa jq -r 'select(.level == "warn") | .message' events.jsonl
mikasa grep -F 'WARN' application.log
mikasa awk -F ',' '{print $2}' users.csv
mikasa fd -i --max-depth 2 log ./data
mikasa du ./data
```

Combine stages with ordinary shell pipes.

```sh
mikasa jq -r '.message' events.jsonl | mikasa grep -F 'timeout'
```

- JSON: streaming input, identity, field and index access, expansion, length, equality/inequality selection and pipelines. `-c` compact; `-r` raw strings. Full jq programs and modules are not supported.
- Search: literal text filtering by default; use -E for regex. The alias `mikasa rg` selects the same utility, not full ripgrep regex and traversal semantics.
- AWK: column projection, not a full AWK expression or programming language; CSV quoting is not parsed by this utility.
- FD: literal filename matching, type/depth/hidden options.
- DU: logical regular-file bytes per root; see help for allocated-block and hard-link behavior.

Use stdin by omitting the input path or passing `-` where supported. Always check the exit code before consuming an automation's results.

## Performance

[Benchmark dashboard](https://liy77.github.io/mikasa/docs/benchmarks/#cli-tools): actual whole-process timings with equivalent verified output, including jq, ripgrep and Blood utilities when available. Results are tied to workload, revision, release configuration and machine; they are not a claim that every Mikasa library is faster than Rust or every competitor.

## For agents

Prefer explicit paths and `--format json` / `--format compact` on inspect and verify. Use the selected backend for actual output checks, and do not bypass safety checks or switch backend to hide unsupported functionality. See [agent workflow](agent-workflow.md).

## Stream editing with sed

Run `mikasa sed 's/old/new/g' file.txt` or pipe records to `mikasa sed -n '/WARN/p'`. Use `/pattern/d` to remove matching lines. Add `-i` to write the result back to the files, as in `mikasa sed -i 's/old/new/' file.txt`. Substitution accepts an alternate delimiter, `i` for case-insensitive matching, `g` for all matches, `&` for the entire match and `\1` through `\9` for captures. Patterns use Rust regex syntax. The editor accepts one expression, preserves line endings and writes to stdout. In-place editing and shell execution are unsupported.

For standalone tools, build `cargo build --release --locked -p mikasa-tools`. Run `mikasa-tools grep`, `mikasa-tools awk` or `mikasa-tools sed` with the usual arguments. Copy the executable under the desired command name in a directory on PATH (for example `sed.exe` on Windows). Dispatch uses the executable name and needs no interpreter.
