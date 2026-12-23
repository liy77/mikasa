# Vetores tipados do Astra

[English](../en/astra-collections.md)

O backend nativo x86-64 (Linux ELF e Windows PE), o JIT e o modo
verificado da VM do Astra
suportam vetores dinâmicos locais de `int` e `bool`. Os vetores crescem
conforme os elementos são inseridos, sem comprimento fixo na compilação.
O mesmo código pode ser transpilado para Rust, que usa seu próprio `Vec`
e aplica suas regras de empréstimo e movimento.

```mikasa
func main() {
    mut valores: Vec<int> = [7, 11]
    valores.push(42)
    valores[0] = 8
    first = valores[0]
    last = valores.pop().unwrap()
    println(first, last, valores.len())
}
```

```sh
astra native main.mika -o ./demo
./demo                     # 8 42 2
astra jit main.mika
astra run --owned main.mika
mikasa vm run --owned main.mika
```

- Use `[]` ou `Vec::new()` para um vetor vazio com tipo anotado.
- `v[i]` e `v[i] = valor` verificam índices, inclusive índices negativos.
- `v.len()` e `v.is_empty()` não modificam o vetor.
- `v.pop();` descarta o último elemento, se existir. Para obter o elemento,
  use `v.pop().unwrap()`: um vetor vazio encerra a execução com diagnóstico.
  O backend nativo ainda não materializa o tipo genérico `Option<T>`.
- Mover um vetor para outro dono transfere a alocação, sem copiar os elementos.
  Use `drop(v)` para liberar a alocação antes do fim do escopo. Depois do
  movimento ou do `drop`, o dono antigo não pode ser usado.
- `Vec<int>` e `Vec<bool>` podem passar por valor para funções e ser
  retornados. O dono antigo deixa de poder acessar o vetor. Nas funções
  auxiliares, `return` entrega a alocação ao chamador; os outros vetores
  saem de escopo normalmente. A função `main` não recebe nem retorna vetores.
- `&Vec<int>` e `&Vec<bool>` podem atravessar funções para leitura, sem
  copiar dados nem transferir a alocação. Para acesso exclusivo, use um parâmetro
  do tipo `&mut Vec<int>` ou `&mut Vec<bool>`. Veja [ownership](astra-ownership.md#emprestar-um-vetor-para-leitura).
- [`clear`, `truncate` e `swap_remove`](astra-vec-mutations.md) são
  suportados nos vetores homogêneos. Ainda não é todo o `Vec<T>` do Rust.

```mikasa
func Vec<int> acrescente(entrada: Vec<int>, valor: int) {
    mut resultado = entrada
    resultado.push(valor)
    return resultado
}
```

## Limites e execução

Cada vetor pode ocupar até **8 MiB** incluindo o cabeçalho, o que permite
até 1.048.574 elementos. O limite agregado das alocações vivas de vetores é
**64 MiB**. As duas implementações contam os mesmos blocos de capacidade.
Ultrapassar um limite, acessar um índice inválido ou não conseguir alocar
memória gera erro em vez de retornar dados incompletos.

O executável AOT usa memória do sistema marcada como não executável e
libera a alocação do dono quando ela sai de escopo. O ELF usa os recursos
de memória do Linux; o PE usa `VirtualAlloc` e `VirtualFree` do Windows.
Nenhum deles precisa de Cargo, rustc ou da VM na execução. O JIT usa uma tabela de
identificadores validados pelo runtime; nenhum endereço do host pode ser
feito a partir de um inteiro do programa. A VM verificada usa a mesma
tabela; esses dois modos limpam o heap entre execuções, inclusive quando
uma execução termina por erro. A VM normal continua com suas regras
anteriores. Com `--owned`, execute o fonte ou um
[pacote de fonte verificado](astra-owned-artifact.md) criado com
`build --owned`; bytecode dinâmico e imports externos não são aceitos.
A execução do ELF foi testada no Linux. A geração e a estrutura do PE foram
validadas no Linux; executar o PE exige Windows x86-64.

## Vetores com dois níveis

`Vec<Vec<int>>` e `Vec<Vec<bool>>` armazenam vetores filhos reais, com
alocações e comprimentos independentes. Veja
[`nested-vectors.mika`](../../examples/mikasa/nested-vectors.mika).

```mikasa
mut rows: Vec<Vec<int>> = [[1, 2], [3]]
rows.push([4, 5])
println(rows[0][1], rows[2].len())
mut last = rows.pop().unwrap()
last.push(6)
```

- `rows.push(row)` e `rows[i] = row` transferem a propriedade de `row`.
  A substituição libera o filho anterior.
- `rows.pop().unwrap()` e `rows.swap_remove(i)` devolvem um filho próprio.
  `rows[i][j]` e `rows[i].len()` leem sem copiar um filho. Um simples
  `rows[i]` não pode ser usado para mover ou guardar o filho.
- `rows.pop();`, `rows.clear()` e `rows.truncate(n)` liberam as alocações
  dos filhos removidos. Ao sair de escopo ou chamar `drop(rows)`, o
  vetor pai e os filhos que ainda lhe pertencem são liberados.
- Vetores de dois níveis cruzam funções por valor. O limite total de
  **64 MiB** inclui tanto pais quanto filhos. Mais de dois níveis,
  referências para um filho e métodos que mutam um filho no lugar não
  fazem parte deste subconjunto.

## VM comum: percorrer um vetor

`for valor in [2, 3] { println(valor) }` funciona tanto no fonte quanto no `.ast` comum independente. O Astra avalia a expressão do vetor uma vez e copia seus elementos antes da primeira iteração: acrescentar itens ao vetor original não prolonga o laço. A cópia é rasa (coleções internas não são duplicadas). Use um nome ou `_` na variável do laço. Esse suporte não se estende automaticamente aos perfis de ownership verificado, JIT ou AOT nativo.
