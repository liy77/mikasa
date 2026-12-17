# Empréstimos locais no Astra

Em um programa nativo, não é preciso abrir outro bloco apenas para encerrar
um empréstimo. O compilador verifica se ainda há algum caminho que use a
referência, inclusive na próxima iteração de um laço.

```mika
func main() {
    mut pontos = 10
    editar = &mut pontos;
    parcela = &mut *editar;
    *parcela += 2;
    *editar += 3;
    pontos += 1
    println(pontos)
}
```

O exemplo imprime `16`. A última escrita por `parcela` libera `editar`.
A última escrita por `editar` libera `pontos`. O ponto e vírgula antes de uma
linha que começa com `*` separa o novo comando de uma multiplicação.

- `ler = &pontos` permite ler com `*ler`. Leituras compartilhadas podem coexistir.
- `editar = &mut pontos` exige um local mutável e permissão exclusiva. Enquanto
  ainda houver um uso futuro de `editar`, não leia nem altere `pontos` diretamente.
- `outra = &*editar` empresta a mesma posição para leitura. Não é possível
  obter uma referência mutável a partir de um empréstimo somente de leitura.
  Uma referência compartilhada derivada de uma mutável ainda preserva a
  exclusividade da referência original em relação ao dono.
- A referência não pode ser retornada, passada como valor ou usada fora do
  bloco em que foi declarada. Ler seu valor com `*ler` é diferente de deixar
  a referência escapar.

## O que um laço muda

```mika
func main() {
    mut n = 3
    ler = &n;
    while *ler > 0 {
        n--
    }
}
```

O compilador rejeita a escrita em `n`: a próxima avaliação da condição ainda
precisa de `ler`. Usar `while n > 0 { n-- }` resolve o problema. Também é
possível criar uma referência **dentro** do laço e terminar de usá-la antes
de escrever no dono. `break`, `continue` e `return` têm destinos próprios na
análise de fluxo; cada ramo de um `if` pode ter um último uso diferente.

## Verificação e limites

```sh
astra check --native main.mika
cargo test --locked -p astra-vm --test native_contract --test cli_native
```

Os empréstimos são verificados e reduzidos a acessos ao local original.
Não há endereços expostos nem custo de contagem de referências no executável.
Os testes da CLI em Linux x86-64 comparam a aceitação e rejeição de programas
pareados com o verificador de Rust. O compilador Rust é usado como referência
no teste, não para compilar ou executar o programa nativo.

Essa verificação cobre locais do subconjunto nativo e os caminhos que usam
o mesmo verificador. Não equivale ao modelo geral de ownership do Rust:
não há aqui movimentação e destruição de objetos de heap, empréstimos de
campos independentes, retornos por referência ou lifetimes entre funções.
O interpretador comum não ganha essas garantias automaticamente.
