# Vetores tipados do Astra

O backend nativo Linux x86-64, o JIT e o modo verificado da VM do Astra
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
astra jit main.mika        # requer Astra instalado com o recurso JIT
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
- Tipos de elementos compostos e vetores como parâmetros ou retornos não
  fazem parte deste subconjunto. Não é uma implementação de toda a API
  `Vec<T>` ou do sistema de ownership de Rust.

## Limites e execução

Cada vetor pode ocupar até **8 MiB** incluindo o cabeçalho, o que permite
até 1.048.574 elementos. O limite agregado das alocações vivas de vetores é
**64 MiB**. As duas implementações contam os mesmos blocos de capacidade.
Ultrapassar um limite, acessar um índice inválido ou não conseguir alocar
memória gera erro em vez de retornar dados incompletos.

O executável AOT usa memória não executável concedida pelo kernel Linux
e libera a alocação do dono quando ela sai de escopo. Não precisa de Cargo,
rustc, VM ou bibliotecas externas na execução. O JIT usa uma tabela de
identificadores validados pelo runtime; nenhum endereço do host pode ser
feito a partir de um inteiro do programa. A VM verificada usa a mesma
tabela; esses dois modos limpam o heap entre execuções, inclusive quando
uma execução termina por erro. A VM normal continua com suas regras
anteriores; `--owned` requer o fonte e não aceita `.ast` ou imports
externos. O AOT Windows ainda não implementa estes vetores.
