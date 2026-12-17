<p align="center">
  <img src="../../assets/astra-logo.png" alt="Astra" width="180">
</p>

<h1 align="center">Astra</h1>

<p align="center">
  <em>Interpretador e compilador nativo experimental do Mikasa.</em>
</p>

> **Alloy → Astra** (branding). O binário da VM é **`astra`**. O nome de crate
> `astra-vm` e o magic `ASTRABC` do artefato ficam como estão.
>
> Backlog: [`docs/TODO-astra.md`](../../docs/TODO-astra.md)

---

## O que é

**Astra** executa `.mika` **na hora**, sem transpile e sem `cargo`. Usa a mesma
AST do `mikasa-syntax` que o transpiler (`mikasa` / `cforge`) — o que roda aqui
é o mesmo Mikasa que vira Rust nativo.

| Ferramenta | Caminho | Uso |
| --- | --- | --- |
| `mikasa` / `cforge` | `.mika` → Rust → `cargo build` | release nativo |
| **`astra`** | `.mika` → AST → interpret | script, playground, CI leve |
| `mikasa vm run` | mesmo interpreter | via CLI Mikasa |
| `astra build --native` | `.mika` → AST compartilhada → código de máquina | executável autônomo experimental |

## Comandos

```sh
astra run program.mika          # interpreta
astra run program.mika -- detect foo   # argv → `import { args } from mika`
astra build program.mika -o out.ast   # artefato portável (.ast / .loy)
astra run out.ast               # roda artefato (magic ASTRABC)
astra check program.mika        # rustc + Miri (via mikasa/cforge)
mikasa vm run program.mika      # mesmo engine
```

Arquivos com `view` / `App()` são MocidaUI: o `astra` da VM tenta entregar ao
host GUI (`ASTRA_GUI_BIN` / `astra-gui`) com `ASTRA_MUI_PATH` apontando para o
arquivo. Sem host mocida, imprime o comando.

Exemplo:

```mika
func sum_to(n: int) -> int {
    mut total = 0
    for i in 1..n {
        total += i
    }
    return total
}

func main() {
    println("Astra VM")
    println("sum 1..5 = ${sum_to(5)}")
}
```

```sh
$ astra run examples/mikasa/astra-hello.mika
Astra VM
sum 1..5 = 10
```

## Compilação nativa experimental

Usa o parser Mikasa já usado pela VM, não passa pelo transpiler cforge e não
executa Rust, Cargo, linker ou outra ferramenta externa. O executável não
precisa de um processo Astra para rodar. A VM e o formato `.ast` continuam
disponíveis, sem mudança no comando padrão.

```sh
astra check --native examples/mikasa/astra-hello.mika
astra build --native examples/mikasa/astra-hello.mika -o hello.native
./hello.native
astra build --native --target windows-x86_64 examples/mikasa/astra-hello.mika -o hello.exe
mikasa vm build --native --target linux-x86_64 examples/mikasa/astra-hello.mika -o outra-copia
```

O alvo padrão é o host Linux ou Windows x86-64. Sem `-o`, o comando usa
`.native` no Linux e `.exe` no Windows. Por segurança, o caminho de saída
deve ser novo; o comando se recusa a truncar arquivos existentes.

O modo nativo tem um subconjunto independente: aceita os tipos e operações
implementados no backend e rejeita, em vez de interpretar silenciosamente,
recursos que ainda não consegue baixar para código de máquina. Imports Rust
e Wasm não são aceitos. Isso não é compilação geral de Rust nem exporta um
ABI Rust. Os novos módulos do backend proíbem `unsafe` no código Rust;
isso não torna os executáveis uma sandbox.

O checker nativo verifica chamadas e retornos com intervalos inclusivos,
efeitos de I/O na cadeia de chamadas e empréstimos de locais até o último
uso alcançável. Por exemplo:

```mika
func Pure<IntRange<1,11>> next(x: IntRange<0,10>) {
    return x + 1
}

func IO<void> main() {
    mut result = next(4)
    alias = &mut result;
    *alias = *alias + 1
    println(result)
}
```

`Pure<T>` não permite efeitos de I/O, nem por chamadas indiretas no grafo.
`IO<T>` declara que a função pode realizar I/O. Quando a anotação é
omitida, o checker propaga o efeito das chamadas. Empréstimos locais não
podem escapar e não são materializados como ponteiros. Isso não implementa
ownership de heap ou lifetimes entre funções. Veja os
[empréstimos e reempréstimos locais](../../docs/astra-ownership.md).

O **bootstrap do binário do compilador** neste repositório ainda usa o
toolchain Rust e Cargo. A independência vale para o uso de um Astra já
compilado e para os executáveis emitidos. `astra native` gera um executável
AOT. Já `astra jit`, com a feature opcional `jit`, compila dentro do
processo. Veja a [instalação e os limites do JIT](../../docs/astra-jit.md).

## Utilitários em Mikasa

Os módulos embutidos funcionam com `astra run` e nos artefatos `.ast` da VM.
Não executam utilitários externos. A geração nativa ainda não suporta as
coleções e as primitivas de arquivos e JSON que eles usam.

| Import | Operação |
| --- | --- |
| `import { grep, grep_select } from grep` | Filtro literal de linhas; opção de ignorar maiúsculas e inverter. |
| `import { awk, awk_field } from awk` | Seleção de campo por índice e separador; não interpreta scripts AWK. |
| `import { fd, fd_all } from fd` | Busca literal por nome em árvore; `fd_all` inclui nomes ocultos. |
| `import { du } from du` | Soma tamanhos lógicos de arquivos regulares; não mede blocos alocados. |
| `import { jq, jq_raw } from jq` | Seleção JSON por campos, índices e `[]`; não interpreta a linguagem jq completa. |

## Suporte da VM hoje

- Literais, interpolação `"${…}"`, `println` / `print`
- Controle de fluxo, funções, structs/classes/`impl`, enums, `match`, closures, tuples
- Checagem de tipo de retorno no interpreter
- Stdlib (`mika`/`cstd`, `fs`, `time`, `json`, `http`, …) e `reflect`
- Imports locais `.mika` (merge) e **`import("arquivo.mika")`**
- **`.rs` via wasm**, sem Miri (`wasmi`, cache `~/.astra/cache`): inteiros
  `i8`–`i64`/`u8`–`u64`, `isize`/`usize`, `bool`, `f32`/`f64`, `String`, `&str`,
  `&String`, vetores de inteiros, floats, bools e `String`, e referências a esses vetores,
  `Option<i64>` e `Result<i64, String>`. `pub fn` é envolvida automaticamente.
- Artefato `.ast`/`.loy` com wasm embutido (`astra build`)
- Erros de execução mostram linha de origem e pilha de chamadas; breakpoints
  entregam texto da linha ao hook.

O import Rust requer `rustc` e o alvo `wasm32-unknown-unknown` na máquina que
compila; o artefato `.ast` leva o wasm pronto. A ponte ainda não representa
structs, traits, outras combinações de `Option`/`Result` ou crates externas
com dependências Cargo.
Valores `u64` acima de `i64::MAX` não cabem no `int` do Astra.

`reflect::of(valor)` ou `valor.reflect()` expõe `type_name`, `keys`, `values`,
`fields`, `get`, `has`, `len`, `is_empty` e `show`. Campos de structs são
ordenados pelo nome no Astra, pois o ambiente armazena campos em `HashMap`.

Aritmética **checked** (overflow / div-by-zero → `RuntimeError`). Sem borrow-check
estático no interpretador. Use `mikasa` ou `astra check` para a checagem Rust
legada, ou `astra check --native` para as garantias do subconjunto nativo.

## Layout

```
crates/astra-vm/
├── src/
│   ├── lib.rs          re-exports
│   ├── interp.rs       Interpreter
│   ├── value.rs / env.rs / error.rs
│   ├── loader.rs       imports (.mika / .rs / import("…"))
│   ├── wasm.rs         Rust → wasm32 + wasmi
│   ├── bytecode.rs     .ast / .loy
│   ├── stdlib*.rs      nativos
│   └── bin/astra.rs    CLI
└── README.md           este arquivo
```

GUI nativa (playground): [`astra-gui/`](../../astra-gui/) — UI/backend em Mikasa,
host mocida fino em Rust.

## Roadmap (resumo)

1. ✅ Core tree-walk + tipos compostos + stdlib + return-check  
2. ✅ Artefato portável + `check` (Miri)  
3. ✅ Wasm escalar + wrap de `pub fn` + `import("…")`  
4. ✅ Wasm rica (strings / `Vec`) · short-circuit `&&`/`||`
5. `astra repl`, structs e tipos genéricos adicionais na ponte Wasm
6. JIT escalar com Cranelift; expandir cobertura tipada e bibliotecas

Lista completa: [`docs/TODO-astra.md`](../../docs/TODO-astra.md).
Spec: [`docs/superpowers/specs/2026-06-22-astra-vm-design.md`](../../docs/superpowers/specs/2026-06-22-astra-vm-design.md).

## Build

```sh
cargo build -p astra-vm --bin astra
# → target/debug/astra
```

A crate é isolada: `cforge` / `mui-*` não dependem dela no grafo principal de
forma que quebre CI cross-platform.
