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
- A referência não pode ser retornada, usada como valor escalar ou levada
  para fora do bloco em que foi declarada. Use `*ler` para copiar o valor ou
  `&*ler` para reemprestar a posição a um parâmetro de referência explícito.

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

## Emprestar um valor a uma função

Use `&int` ou `&bool` para leitura. Uma função que não retorna um valor
pode receber também **um** parâmetro exclusivo `&mut int` ou `&mut bool`.
Escreva `&` ou `&mut` na chamada para deixar o empréstimo explícito.

```mika
func mostrar(pontos: &int) {
    println(*pontos)
}

func somar(pontos: &mut int, extra: int) {
    *pontos += extra
}

func main() {
    mut saldo = 40
    mostrar(&saldo)
    somar(&mut saldo, 2)
    println(saldo)
}
```

O programa imprime `40` e `42`. Um empréstimo que já existe pode ser
emprestado de novo, como em `somar(&mut *editar, 2)`. Os argumentos são
avaliados da esquerda para a direita. As referências são mantidas até
o fim da chamada: não se pode emprestar o mesmo local de modo exclusivo
e compartilhado na mesma chamada, nem alterar o dono ao calcular um
argumento posterior.

No nativo e no JIT, referências compartilhadas de escalares são reduzidas
a leituras. Uma referência mutável carrega o valor na entrada e grava o
resultado no local original no retorno, inclusive em retornos antecipados.
A análise rejeita referências que escapam, sem criar ponteiros para esses
empréstimos. Ainda não há parâmetros de referência a objetos de heap,
mais de um parâmetro exclusivo, retorno por referência ou lifetimes
expressos em assinaturas.

## Vetores locais com ownership

Uma anotação `Vec<int>` ou `Vec<bool>` cria um dono no heap. O vetor cresce
com `push`, verifica os limites de índices e é descartado quando o escopo
termina, inclusive em saídas por `return`, `break` e `continue`.

```mika
func main() {
    mut dados: Vec<int> = [5, 8]
    vista = &mut dados;
    vista.push(13)
    println(vista[2])
    outro = dados
    println(outro.len())
    drop(outro)
}
```

A última utilização de `vista` libera `dados`. A atribuição
`outro = dados` transfere o ownership; usar `dados` depois é erro até
reinicializar o local mutável. Um empréstimo compartilhado permite ler,
mas não escrever nem mover o dono enquanto ainda houver usos da
referência. Uma referência não substitui um vetor dono em atribuições,
retornos ou argumentos.

```sh
astra run --owned examples/mikasa/owned-vec.mika
mikasa vm run --owned examples/mikasa/owned-vec.mika
astra native examples/mikasa/owned-vec.mika
astra jit examples/mikasa/owned-vec.mika
```

O modo `run --owned` executa na VM com o mesmo verificador da compilação.
Ele aceita fontes, não artefatos `.ast`, inclusive quando estes são
renomeados. O interpretador comum continua com a semântica dinâmica
anterior. O caminho para Rust usa o borrow checker do próprio Rust.

O nativo com heap emite Linux x86-64 (ELF) e Windows x86-64 (PE). No PE,
a primeira inserção reserva espaço virtual, confirma apenas as páginas em
uso e libera a reserva inteira no descarte. As páginas são de leitura e
escrita, nunca executáveis. Os limites continuam em 8 MiB por vetor e 64 MiB
de páginas vivas no processo. Falhas de alocação encerram a execução sem
publicar um novo tamanho. A emissão PE foi validada por compilação e
inspeção; os testes de execução no Windows são habilitados no CI do alvo.

Este primeiro modelo
cobre vetores locais homogêneos, empréstimos que não escapam e descartes
automáticos. Nos pontos de retorno de laços, o estado dos donos externos
precisa permanecer igual; sombreamento de um dono visível também é
rejeitado. Não há vetores no ABI de funções, elementos com destrutor,
endereços expostos, ou equivalência geral com ownership do Rust.
