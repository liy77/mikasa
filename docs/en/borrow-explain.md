# Explain a scalar borrow conflict

Run `mikasa fix --explain path/to/file.mika` when a borrow error is too terse to act on. The command reads the source, does not run the program, and does not apply its suggestions. Standard output is JSON (`mikasa.fix.explain.v1`).

This first version supports standalone scalar diagnostics. It does not resolve imports, specialize `#[config]`, or guess source locations inside string interpolation.

| Exit | Status | What to do |
|---|---|---|
| 0 | `clear` | No conflict reported in the supported scope. Continue with normal checks and tests. |
| 1 | `borrow_conflict` | Inspect the named owner and loan, and compare the source locations. |
| 2 | `unsupported` | The analysis could not decide, for example because the source is invalid or unreadable. Do not treat this as success. |

In this [failing example](../../tests/fixtures/borrow-explain/live.mika), `shown = &score` creates a shared loan, `score += 1` would modify its owner, and the later `println(*shown)` still uses it. These are the `origin`, `conflict` and `live_use` locations. If no specific use is identified, `live_use` can be null. A line snippet is context, **not an edit**. To keep the original score for display, print it before the increment or explicitly copy the scalar value. To display the updated score, borrow it *after* the increment. Those choices have different behavior; the tool does not pick one automatically.

A shared reference also conflicts with a [live mutable reference](../../tests/fixtures/borrow-explain/competing.mika). In contrast, this [branch example](../../examples/mikasa/borrow-last-use.mika) reads the borrow on either branch and updates its owner *after* both uses. It does not need a lifetime annotation.

**Agent workflow:** read the compact JSON first. Use the locations and at most two suggestions to decide which lines you need. After an intentional edit, rerun the explanation and the tests for your target backend. A clear report is not a proof of program correctness, backend parity or memory safety for all Mikasa types.

To compare the report against reading a whole gameplay rules file, run `node scripts/bench-borrow-explain.mjs /path/to/mikasa`. It checks the exit status and diagnostic before measuring the original fixture bytes and actual stdout bytes, including the newline. This is a UTF-8 byte comparison on one fixture, not a token or latency benchmark.

With the default JSON output on that fixture, the source used 650 tokens and the report used 218 with the `o200k_base` tokenizer. This measures text presented to an agent, not total session tokens, repair success rates, or latency.
