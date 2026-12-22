# Check a proof or inspect an open goal

[Português (Brasil)](../pt-br/mikasa-proof.md)

Use `mikasa proof` for a mathematical statement you write in a **.mproof** file.
Use `mikasa verify` for supported obligations in an actual **.mika** function.
They answer different questions.

## Check a dependent function

In [self-equality.mproof](../../examples/proof/self-equality.mproof), the first
theorem says that every natural number equals itself. The second applies that
theorem to one number:

```text
theorem self_eq : (Pi x Nat (Eq Nat x x)) = (lam x refl);
theorem three_eq : (Eq Nat 3 3) = (app self_eq 3);
```

`Pi` binds the input in the result type. `lam` supplies the function, and
`refl` proves equality when both sides are definitionally equal. Replacing
the second result type with `(Eq Nat 3 4)` makes the file fail.

```sh
mikasa proof examples/proof/self-equality.mproof
mikasa proof examples/proof/open-equality.mproof --format json
```

The second example deliberately replaces `refl` with `?step`. The report
lists the missing term's name, expected type and local context. An open theorem
cannot be used by a later declaration. Exit codes: **0** means all declarations
checked, **1** means an open hole, **2** means invalid input, a rejected term,
or an input/limit error. Files over 64 KiB are rejected. The checker also limits
nesting and work; rejection for a limit does not mean the statement is false.

## Inspect a program, not a theorem

```sh
mikasa verify examples/mikasa/verify_damage.mika --function damage_at --format goals --show-proved
```

Read each goal's status, target and facts. A safety goal concerns the modeled
operation; an analysis blocker means the verifier cannot analyze that piece of
code. Byte spans are half-open; IDs identify findings in this source revision,
not across edits. A displayed fact may depend on a function precondition. A
display limit never turns an open verdict into a verified one.

This small proof language was inspired by [Rattle's AnTT](https://github.com/anthropics/rattle/tree/main/antt).
It is not an implementation of full AnTT, has no cubical primitives and does
not parse upstream proof files. A successful standalone theorem cannot
discharge a program goal, turn off runtime checks, or certify any execution
backend. Keep the [source verifier](mikasa-verify.md), backend checks and
executable tests in the workflow.
