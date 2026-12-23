# Named tests

[Português (Brasil)](../pt-br/named-tests.md)

Mikasa tests follow the same shape as Blood: a name in quotes, a body, and `assert`. The runner is part of the language tools, so a failing check stops that test and the command exits with an error.

```mika
func int add(a: int, b: int) {
    return a + b
}

test "adds two integers" {
    assert add(2, 3) == 5
}
```

```sh
astra test examples/mikasa/named_tests.mika
mikasa test examples/mikasa/named_tests.mika
astra test examples/mikasa/named_tests.mika --list
astra test examples/mikasa/named_tests.mika adds
```

`--list` prints the names and does not run the bodies. A filter keeps tests whose name contains that text. `astra run` ignores `test` blocks and runs `main`.

## Assertions

`assert condition` fails when the condition is false. Add a message with a comma:

```mika
test "the balance stays positive" {
    assert 40 > 0, "balance should stay positive"
}
```

A failed assertion prints `FAILED` and the message. Other tests still run.

## Property tests

A test can take an integer seed, like Blood's property tests. The runner tries several seeds and, on failure, prints the seed that failed.

```mika
test "a seed stays positive" (seed: int) {
    assert seed >= 1
}
```

`--cases 16` is the default. This is a fixed set of integer seeds. It does not shrink a failing input to a smaller case.

## Virtual files

`astra test` still runs a program with in-memory files and a fixed clock when the file has no `test` block. See [developer tools](https://liy77.github.io/mikasa/docs/tooling/).

[Runnable example](../../examples/mikasa/named_tests.mika).
