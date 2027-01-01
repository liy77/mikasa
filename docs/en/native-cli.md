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
| Object for an iPhone app | `mikasa build main.mika --target ios-arm64 -o main.o` |
| Interpret with VM | `mikasa run --backend vm main.mika` |
| Generate a VM artifact | `mikasa build --backend vm main.mika -o app.ast` |
| Run Rust/Cargo | `mikasa run --backend rust main.mika` |
| Generate Rust project | `mikasa build --backend rust main.mika` |
| Run JIT (feature-enabled) | `mikasa run --backend jit main.mika` |

A native service run uses the actual PE/ELF machine-code guest and an explicit host companion for managed I/O. It is not a freestanding artifact or sandbox. On other host architectures, select a supported execution backend. Use `--help` for options and [CLI reference](cli-reference.md) for complete help.

## arm64 objects for iOS, macOS and Linux

`--target ios-arm64`, `ios-simulator-arm64`, `macos-arm64` and `linux-arm64` give an object file instead of an executable, on any host. The platform's own linker finishes it, so an iPhone app is still linked and signed on a Mac.

```mika
#[link(name = "host", kind = "static")]
extern "C" {
    func i64 host_add(a: i64, b: i32);
    func str host_name(text: str);
    func void host_show(text: str);
}
func main() { host_show(host_name("Mikasa")) }
```

```sh
mikasa build main.mika --target ios-arm64 -o main.o
xcrun --sdk iphoneos clang -target arm64-apple-ios16.0 main.o mikasa_aot_rt.c host.m -framework UIKit -o App
```

- `mikasa_aot_rt.c`, written next to the object, has `int mikasa_run(void)`, which runs `main`. Call it from a thread with at least 4 MiB of stack, or compile the file with `-DMIKASA_AOT_MAIN` for a command line program.
- `kind = "static"` names functions that the linker finds. They take up to eight `i32`, `i64`, `f32`, `f64`, `bool` or `str` values and return one of them or nothing. Text is UTF-8 that ends in zero: C must not keep the pointer it receives, and Mikasa copies the one it gets.
- Contracts, bounds, division and overflow stop the program as on the other native targets. Services, Rust and WebAssembly imports, source locks and MocidaUI documents are refused.
- `#[cfg(target_os = "ios")]` and `#[cfg(target_arch = "aarch64")]` choose code for them.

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
- FD: literal filename matching; `-e json` (repeatable) keeps an extension; type/depth/hidden options.
- DU: logical regular-file bytes per root; see help for allocated-block and hard-link behavior.

Use stdin by omitting the input path or passing `-` where supported. Always check the exit code before consuming an automation's results.

## Performance

[Benchmark dashboard](https://liy77.github.io/mikasa/docs/benchmarks/#cli-tools): actual whole-process timings with equivalent verified output, including jq, ripgrep and Blood utilities when available. Results are tied to workload, revision, release configuration and machine; they are not a claim that every Mikasa library is faster than Rust or every competitor.

## For agents

Prefer explicit paths and `--format json` / `--format compact` on inspect and verify. Use the selected backend for actual output checks, and do not bypass safety checks or switch backend to hide unsupported functionality. See [agent workflow](agent-workflow.md).

## Stream editing with sed

Run `mikasa sed 's/old/new/g' file.txt` or pipe records to `mikasa sed -n '/WARN/p'`. Use `/pattern/d` to remove matching lines. Add `-i` to write the result back to the files, as in `mikasa sed -i 's/old/new/' file.txt`. Substitution accepts an alternate delimiter, `i` for case-insensitive matching, `g` for all matches, `&` for the entire match and `\1` through `\9` for captures. Patterns use Rust regex syntax, so `-E` (or `-r`) is accepted and changes nothing. Put `;` between commands to run several on each line: `mikasa sed 's/a/b/; /c/d' file.txt`. The editor preserves line endings and writes to stdout unless `-i` is given. Shell execution is unsupported.

For standalone tools, download `mikasa-tools-<platform>` from a [release](https://github.com/liy77/mikasa/releases) made after v0.26.12, or build `cargo build --release --locked -p mikasa-tools`. Run `mikasa-tools grep`, `mikasa-tools awk` or `mikasa-tools sed` with the usual arguments. Copy the executable under the desired command name in a directory on PATH (for example `sed.exe` on Windows). Dispatch uses the executable name and needs no interpreter.

## On an Apple silicon Mac

`mikasa run`, `build` and `check` compile for the Mac itself: the `macos-arm64` object is linked with `mikasa_aot_rt.c` by `cc`, so the Xcode command line tools must be installed. Programs that need `--services` are not supported there.

## Compressed executables

`mikasa build --compress` writes a single file that holds the whole program, runtime included, compressed with xz behind a small launcher. The first start unpacks it into the user's cache (`%LOCALAPPDATA%\mikasa\run` on Windows, `~/.cache/mikasa/run` elsewhere) and later starts run that copy, so the file is about a quarter of the size and only the first start is slower. The program sees the cached copy as its own path; `MIKASA_LAUNCHER` holds the path of the file that was started. It applies to programs with an embedded runtime and needs `mikasa-unpack` beside `mikasa`, or `MIKASA_UNPACK` pointing at it. A tool that rewrites the executable's resources must be applied to the launcher before the build, not to the finished file.
