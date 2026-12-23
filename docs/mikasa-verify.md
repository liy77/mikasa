# Mikasa: experimental static verification

[Português (Brasil)](pt-br/mikasa-verify.md)

To check integer operations in a small function without running the program:

```sh
mikasa verify examples/mikasa/verify_damage.mika --function damage_at
```

The verifier uses Mikasa's syntax tree. It tries to show that divisors cannot be zero, that indices into array literals of known size fall between zero and size minus one, and that integer arithmetic does not overflow under the conservative model below. For example, the same precondition that protects indexing at runtime can constrain the verified range:

```mika
func int damage_at(index: int, divisor: int)
    requires { index >= 0 && index < 3 && divisor > 0 }
{
    damage = [12, 24, 36]
    return damage[index as usize] / divisor
}
```

The tool checks **only the selected operations**, not program correctness, callers' validity, or `ensures` clauses. Simple `requires` conditions are assumed on entry to the function; runtime contracts and checks remain enabled. Calls, imported modules, UI logic, fields, loops, branches, effects, and mutations are not verified. The command does not generate code, download dependencies, or change the project.

The subset accepts nongeneric free functions, `int` / `i64` parameters, immutable bindings, and direct returns. To infer results of addition, subtraction, multiplication, and negation, it uses the safe signed 32-bit integer range even if the actual operation may be wider. An out-of-range interval remains open, without treating a potentially truncated value as valid. Division and remainder also consider the `MIN / -1` overflow case.

- **0**: At least one obligation was found and all checks in this subset passed, with no open findings.
- **1**: An obligation remains unproven, some code is outside the subset, or no obligation was found.
- **2**: Invalid usage, a read error, function-selection error, syntax error, or input limit.

Without `--function`, the command targets free functions in the selected file. Without a file argument, it uses the entry point from `mikasa.toml` or `main.mika`. The first version accepts one file up to 256 KiB, 2,048 relevant tokens, and 96 delimiter levels. When the diagnostic locates an open obligation, it reports the file, line, column, and function.

Inspired by explicit obligations in the [Rattle guide](https://github.com/anthropics/rattle/blob/main/rattle/docs/GUIDE.md#operators-need-proofs). This command does not integrate AnTT or replace type checking, compilation, or testing.
