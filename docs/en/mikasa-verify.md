# Experimental static checker

[Português (Brasil)](../pt-br/mikasa-verify.md)

Check selected straight-line integer operations without running the program. Unproved, unsupported or missing obligations are not reported as successes.

[Full guide, examples and backend limits](checked-programs.md).

```sh
mikasa verify examples/mikasa/verify_damage.mika --function damage_at
```

```mika
func int damage_at(index: int, divisor: int)
    requires { index >= 0 && index < 3 && divisor > 0 }
{
    damage = [12, 24, 36]
    return damage[index as usize] / divisor
}
```
