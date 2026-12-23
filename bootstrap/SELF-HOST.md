# Autocompilação do Mikasa / Mikasa self-hosting

## O resultado

O **runtimecc**, compilador de bootstrap escrito em Mikasa, já compila seu
próprio fonte no Linux x86-64. O Astra gera a primeira semente. Depois, o
estágio 1 gera o estágio 2; o estágio 2 lê o mesmo fonte e gera o estágio 3.
Os dois últimos executáveis são **idênticos byte a byte** e têm **39.454
bytes**. A partir da primeira semente o ciclo não invoca Astra, Rust, Cargo,
montador, linker nem VM.

A suíte também executa programas gerados pelo próprio estágio 2, compara a
saída com o Astra e altera uma mensagem no fonte para conferir que o
compilador produzido muda de comportamento. O antigo `exitcc` continua como
compilador de demonstração menor e não se autocompila.

## What this verifies

The self-hosted artifact is the small native **bootstrap compiler**, not the
entire Mikasa SDK. The fixed point verifies real source-to-native compilation
of the bootstrap's own source. It does not imply complete language or tooling
parity, nor support for another target. Porting module resolution, ownership,
extended types, standard libraries, other architectures, and the full
SDK/VM/JIT/transpiler is separate work.

## Reproduce

```sh
astra build --native bootstrap/runtimecc.mika --max-bytes 999999 -o runtimecc
sh bootstrap/check-self-host.sh ./runtimecc bootstrap/runtimecc.mika
```

After the first command, the runner needs a Linux x86-64 system and ordinary
shell utilities (including `readelf` and `timeout`), not the Astra compiler.
It clears the generated programs' executable search path, checks the ELF
architecture, rejects dynamic dependencies and enforces the **< 1,000,000
bytes** per-file budget. It compares stage 2 and stage 3, runs smoke programs
and verifies malformed source does not produce a partial ELF. This is a
trusted-input test harness, not a sandbox.

For the larger equivalence suite (which uses Astra solely as an oracle for
guest programs), run:

```sh
ASTRA="$(command -v astra)" sh bootstrap/test-self-host-gate.sh
```

[Runtime grammar, limits, and examples](RUNTIMECC.md)
