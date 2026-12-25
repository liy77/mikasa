<p align="center">
  <img src="../../assets/astra-logo.png" alt="Astra" width="180">
</p>

<h1 align="center">Astra</h1>

<p align="center">
  <em>VM de iteração rápida do Mikasa — interpreter tree-walking.</em>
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

## Comandos

```sh
astra run program.mika          # interpreta
astra run program.mika -- detect foo   # argv → `import { args } from mika`
astra build program.mika -o out.ast   # artefato portável (.ast / .loy)
astra run out.ast               # roda artefato (magic ASTRABC)
astra check program.mika        # análise estática (via mikasa check)
astra check --miri program.mika # verificação com Rust e Miri
mikasa vm run program.mika      # mesmo engine
astra repl                      # sessão interativa
mikasa vm repl                  # a mesma sessão pela CLI Mikasa
astra run --max-steps 100000 program.mika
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
    println("soma 1..5 = ${sum_to(5)}")
}
```

```sh
$ astra run examples/mikasa/astra-hello.mika
Astra VM
soma 1..5 = 10
```

O REPL conserva variáveis, funções e imports entre entradas. Blocos abertos
continuam na linha seguinte. Use `:cancel` para descartar a entrada atual,
`:reset` para limpar a sessão e `:quit` para sair.

`--max-steps` limita as operações do interpretador em `run` e a cada entrada
do REPL. O limite abrange laços vazios. Chamadas a WebAssembly e operações
nativas podem realizar trabalho além dessa contagem.

## Suporte hoje

- Literais, interpolação `"${…}"`, `println` / `print`
- Controle de fluxo, funções, structs/classes/`impl`, enums, `match`, closures, tuplas
- `for` sobre vetores e intervalos inteiros, com limite inclusivo (`..=`) ou exclusivo (`..`)
- `?` extrai `Some`/`Ok` e retorna `None`/`Err` da função ou closure atual
- `defer` executa os blocos em ordem inversa à do registro ao sair do escopo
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

Aritmética **checked** (overflow e divisão por zero geram `RuntimeError`).
A VM limita a pilha a 32 chamadas ativas e 48 expressões aninhadas em avaliação.
A checagem estática de empréstimos continua no caminho nativo via `mikasa`.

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
5. ✅ REPL · propagação com `?` · limite de passos
6. Structs e tipos genéricos adicionais na ponte Wasm
7. (futuro) bytecode / Cranelift JIT

Lista completa: [`docs/TODO-astra.md`](../../docs/TODO-astra.md).
Spec: [`docs/superpowers/specs/2026-06-22-astra-vm-design.md`](../../docs/superpowers/specs/2026-06-22-astra-vm-design.md).

## Build

```sh
cargo build -p astra-vm --bin astra
# → target/debug/astra
```

Esse comando gera a CLI portátil do Astra. O playground gráfico tem um build
próprio em `astra-gui/`.
