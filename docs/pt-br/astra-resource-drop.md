# Destrutores de recursos locais

[English](../en/astra-resource-drop.md)

Um recurso escalar pode declarar um destrutor real no subconjunto verificado
do Mikasa:

```mika
struct Resource { id: i64, ready: bool }

impl Drop for Resource {
    func void drop(&mut self) {
        println("fechando {} {}", self.id, self.ready)
    }
}

func main() {
    first = Resource { id: 1, ready: true }
    second = Resource { id: 2, ready: false }
    println(first.id)
    drop(second)
}
```

Nesse exemplo, `second` é destruído na chamada explícita e `first` na
saída de `main`. Cada destrutor roda uma vez. A saída léxica limpa os
recursos ainda vivos em ordem inversa à construção. `return`, `break`
e `continue` limpam os escopos que abandonam; uma expressão de retorno
é avaliada antes dessa limpeza. O exemplo
[`resource-drop.mika`](../../examples/mikasa/resource-drop.mika) também
exercita retorno antecipado e saídas de laço.

```sh
astra run --owned examples/mikasa/resource-drop.mika
astra native examples/mikasa/resource-drop.mika
astra jit examples/mikasa/resource-drop.mika
mikasa build --backend rust examples/mikasa/resource-drop.mika
```

A VM verificada, o AOT e o JIT representam o recurso em locais escalares
e emitem a chamada de limpeza. O Rust gerado usa o `Drop` real do Rust;
o compilador não deriva `Copy` nem `Clone` automaticamente quando vê o
`impl Drop` correspondente. Para a interoperabilidade mostrada, declare
a struct e seu impl no mesmo arquivo. A VM dinâmica sem `--owned`
rejeita esses programas em vez de omitir a limpeza.

## Limites intencionais

- A struct não pode ser genérica. Ela deve declarar de um a oito campos
  `int`/`i64` e/ou `bool`, inicializados em um único literal local.
  Nos backends verificados, campos são somente leitura e o corpo de
  `Drop` só pode chamar os builtins de saída do console.
- Não há transferência, cópia, empréstimo, captura, retorno, parâmetros,
  composição em outros tipos ou reatribuição de recursos nesse
  subconjunto. `drop(x)` só é aceito no escopo de declaração do dono;
  ler ou destruir de novo após essa chamada é erro.
- A garantia vale para fluxo de controle normal. Trap, aborto do processo,
  `native_exit` e unwind por pânico não são mecanismos de limpeza
  suportados pelos backends verificados.
- Até que efeitos implícitos sejam modelados, o verificador rejeita
  grafos com `#[needs(...)]` e `impl Drop`. As funções `Pure<T>` não
  podem esconder saída produzida por um destrutor.
