# Bounded text and integer data

[Português (Brasil)](../pt-br/text-data.md)

`text_data` is a pure module for Mikasa generated Rust, the Astra VM, and the JIT subset below. It reads no files, starts no processes, and needs no dependency of its own. Astra direct AOT does not provide this module; see [`std/utf8.mika`](../../std/utf8.mika) for portable byte operations.

| Function | Result |
| --- | --- |
| `scalar_count(text)` | Number of Unicode scalars, not grapheme clusters or UTF-8 bytes |
| `scalar_slice(text, start, end)` | A copied half-open interval of Unicode scalar indices |
| `utf8_to_bytes(text)` | UTF-8 bytes as `Vec<int>` |
| `utf8_from_bytes(bytes)` | A string, or an error for a number outside 0–255 or malformed UTF-8 |
| `stable_unique_ints(values)` | First occurrence of each integer in input order |

All functions return `Result<…, String>`. The input cap is 65,536 UTF-8 bytes
for strings or 65,536 items for vectors. Nonexistent, inverted, or negative
slice indices are errors; an empty interval at a valid index is allowed.
Decoding does not insert replacement characters. Its malformed UTF-8 error
includes the zero-based offset where decoding stopped.

See [the example](../../examples/mikasa/text_data.mika). To validate both CLIs
from the checkout after building them:

```sh
node scripts/check-text-data.mjs path/to/mikasa path/to/astra
```

## Checked Astra JIT

With Astra built using `--features jit`, all five functions support direct calls immediately followed by `.unwrap()` or consumed in a simple exhaustive `Ok`/`Err` match. The subset allows checked operations on the returned text or vector, not passing arbitrary `Result` values between functions. `.unwrap()` terminates on error; prefer a match for input that can fail. This does not enable the module in direct AOT or the `--owned` profile.

Each JIT invocation allows up to 2 MiB of aggregate generated UTF-8 string data and 4,096 owned string handles. Literals and vectors have separate limits.

```sh
astra jit tests/fixtures/jit_text_data.mika
cargo test --locked -p astra-vm --features jit --test jit_text_data_cli
```
