# First compiler written in Mikasa / Primeiro compilador escrito em Mikasa

`exitcc.mika` reads a small source program from **stdin**, parses it, checks
literal and exit-status ranges, folds the supported expressions at compile time and writes
a Linux ELF executable to **stdout**. No assembler, linker, subprocess, Rust
runtime, Cargo or Astra VM is required by the resulting compiler or its output.
The initial Astra executable (stage 0) is **still required to build exitcc**.
The subset cannot build exitcc itself, nor the full Mikasa compiler.

```sh
astra build --native bootstrap/exitcc.mika -o exitcc
printf 'func main() { native_exit(240 - 200 + 2) }\n' | ./exitcc > answer
chmod +x answer
./answer; echo "$?"  # 42
ASTRA="$(command -v astra)" sh bootstrap/test-exitcc.sh
```

Supported program: `func main() { STATEMENTS native_exit(EXPR) }`. A statement
is `mut NAME = EXPR` or `NAME = EXPR`, without semicolons. There are up to 256
ASCII scalar bindings in the function; each name must be declared once before
use. References resolve to the most recently assigned value of the binding.
Expressions support
decimal literals, unary minus, parentheses, multiplication, addition and
subtraction. Multiplication binds tighter than addition and subtraction.
All intermediates must fit ±2,147,483,647; the final status must fit 0..255.
Grouping and unary negation may nest at most 31 levels. The source must fit
65,536 bytes. ASCII spaces, tabs, CR/LF and line comments (`//`) are trivia.
The frontend matches complete identifier tokens. General Mikasa programs, block
comments, nested blocks, parameters and runtime calls are not supported. Up to 64
parameterless helpers may precede main: `func int NAME() { return EXPR }`.
Calls in helper bodies can only refer to earlier helpers, so recursion and
forward references are rejected. Helpers do not inherit main’s bindings and
are evaluated at compile time with a total budget of 4,096 calls. Pure local
statements are also evaluated at compile time; only the final exit operation
remains in the executable.
Errors exit 2, write a diagnostic to stderr and leave stdout empty.
Output is a position-independent ELF64 executable with one read/execute load segment, a non-executable
stack and no interpreter or dynamic dependencies. Binary size is exactly
188 bytes for every accepted program: constant folding makes output size independent of expression length. Small on-disk size
does not imply small runtime memory: stage 1 currently reserves the Astra byte
bank. This is not a speed comparison or a guarantee for arbitrary artifacts.

**PT-BR:** Este é um primeiro compilador escrito em Mikasa, não o compilador
completo compilando a si próprio. Ele lê o fonte na entrada padrão, valida a
expressão e gera um executável Linux x86-64. Os comandos acima compilam e
executam um programa que termina com o código 42. O teste compara os resultados
com o Astra original e verifica erros, limites e geração determinística.

For the staged compiler check and remaining work, see
[Self-hosting / Autocompilação](SELF-HOST.md).
