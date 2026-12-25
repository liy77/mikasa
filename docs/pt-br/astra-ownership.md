# Empréstimos locais no Astra

[English](../en/astra-ownership.md)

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
- Uma referência escalar local não pode ser retornada, usada como valor escalar ou levada
  para fora do bloco em que foi declarada. [Projeções de fatias compartilhadas](astra-slices.md) têm uma regra verificada própria para retornos emprestados. Use `*ler` para copiar o valor ou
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

Essa verificação de empréstimos cobre locais do subconjunto nativo e os
caminhos que usam o mesmo verificador. Não equivale ao modelo geral de
ownership do Rust: empréstimos arbitrários de campos independentes e retornos arbitrários por referência não são suportados. Nomes opcionais de lifetimes nas entradas, inferência e projeções de fatias compartilhadas são descritos em [lifetimes opcionais](astra-lifetimes.md). O interpretador comum não ganha
essas garantias de aliasing. Ele grava de volta um argumento `&mut int` ou `&mut bool` no local nomeado quando a chamada retorna, inclusive quando a chamada omitiu `&mut`.

## Emprestar um valor a uma função

Use `&int` ou `&bool` para leitura. Uma função que não retorna um valor
pode receber também **um** parâmetro exclusivo `&mut int` ou `&mut bool`.
Para um dono local nomeado, a assinatura determina o empréstimo: `ler(saldo)` ou `somar(saldo, 2)`. A forma explícita com `&` ou `&mut` continua válida. O compilador não cria temporários, não clona o valor e não corrige um operador explícito incompatível.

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
empréstimos. Este perfil escalar não suporta mais de um parâmetro exclusivo ou retornos arbitrários de referências escalares. Os parâmetros de referência a vetores suportados são descritos abaixo; nomes explícitos de lifetimes e inferência são explicados em [lifetimes opcionais](astra-lifetimes.md).

## Vetores com ownership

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
retornos ou argumentos por valor.

```sh
astra run --owned examples/mikasa/owned-vec.mika
mikasa vm run --owned examples/mikasa/owned-vec.mika
astra native examples/mikasa/owned-vec.mika
astra jit examples/mikasa/owned-vec.mika
```

O modo `run --owned` executa na VM com o mesmo verificador da compilação.
Ele aceita fontes ou [pacotes portáteis de fonte](astra-owned-artifact.md)
gerados com `build --owned`. Bytecode dinâmico comum continua recusado
nesse modo. O interpretador comum mantém a semântica anterior. O caminho
para Rust usa o borrow checker do próprio Rust.

O nativo com heap emite Linux x86-64 (ELF) e Windows x86-64 (PE). No PE,
a primeira inserção reserva espaço virtual, confirma apenas as páginas em
uso e libera a reserva inteira no descarte. As páginas são de leitura e
escrita, nunca executáveis. Os limites continuam em 8 MiB por vetor e 64 MiB
de páginas vivas no processo. Falhas de alocação encerram a execução sem
publicar um novo tamanho. A emissão PE foi validada por compilação e
inspeção; os testes de execução no Windows são habilitados no CI do alvo.

Nos pontos de retorno de laços, o estado dos donos externos precisa
permanecer igual; sombreamento de um dono visível também é rejeitado.

### Transferir um vetor a uma função

```mika
func Vec<int> adicionar(entrada: Vec<int>, item: int) {
    mut dados = entrada
    dados.push(item)
    return dados
}

func main() {
    mut dados: Vec<int> = [5, 8]
    dados = adicionar(dados, 13)
    println(dados[2])
}
```

Um parâmetro por valor passa a ser dono. Pode consumi-lo em outra
chamada, descartá-lo ou retorná-lo; para editá-lo, mova-o para um local
com `mut`. O chamador não pode continuar usando o vetor passado, exceto
se reinicializar o local. No exemplo, a atribuição instala o novo dono
somente depois da chamada. Retornos podem produzir um vetor diretamente
com `return [1, 2]` ou transferir um vetor existente.

Os argumentos são avaliados da esquerda para a direita. Se um argumento
move o dono, os seguintes não podem usar esse dono nem suas referências.
No retorno, um vetor transferido escapa da limpeza do callee; outros donos
vivos são descartados. O resultado de uma chamada usada como comando,
como `criar();`, também é descartado. Dentro de um bloco usado como valor,
`return`, `break` e `continue` não são permitidos no modo verificado.

Este ABI aceita `Vec<int>`, `Vec<bool>` e os pares escalares descritos
abaixo, por valor. Não inclui tipos de elemento com destrutor, endereços
expostos nem paridade geral com Rust.

### Emprestar um vetor para leitura

```mika
func int primeiro(dados: &Vec<int>) {
    return dados[0]
}

func main() {
    mut dados: Vec<int> = [5]
    println(primeiro(&dados))
    dados.push(8)
}
```

`&Vec<int>` e `&Vec<bool>` deixam o dono no chamador. A função pode ler
índices e encaminhar a referência, mas não pode alterar, mover, descartar
ou retornar o vetor emprestado. Passe o dono local diretamente, escreva `&dono` ou passe um empréstimo
existente. `&*emprestimo` cria um reempréstimo explícito, inclusive a partir
de um empréstimo mutável local.

O empréstimo de chamada fica vivo enquanto os demais argumentos são
avaliados. Em `ler(&dados, { dados.push(8); 0 })`, a alteração é rejeitada
antes da execução. Depois da chamada, outros usos do dono voltam a ser
possíveis desde que não haja um empréstimo local ainda vivo. Os alvos
nativos e o JIT passam apenas o identificador interno do armazenamento.
Não há cópia do conteúdo, ponteiro de usuário ou descarte no callee.

### Emprestar um vetor para edição

```mika
func acrescentar(dados: &mut Vec<int>, item: int) {
    dados.push(item)
}

func main() {
    mut dados: Vec<int> = []
    acrescentar(&mut dados, 42)
    println(dados[0])
}
```

Uma função sem resultado pode ter um parâmetro `&mut Vec<int>` ou
`&mut Vec<bool>`. Ela pode alterar elementos, crescer o vetor, reemprestá-lo
ou substituir o conteúdo com `*dados = [1, 2]`. A exclusividade começa na
avaliação desse argumento: `acrescentar(&mut dados, dados[0])` é rejeitado.
Calcule o segundo argumento antes da chamada se precisar ler o vetor.

O chamador recupera o mesmo lugar atualizado em todo retorno normal,
inclusive num `return` antecipado. Se o armazenamento mudar de endereço
ao crescer, o identificador atualizado volta ao chamador. Nenhum elemento
é copiado pela chamada. Para editar através de um empréstimo local, use
`&mut *emprestimo` ou encaminhe a referência mutável.

O subconjunto não inclui mais de um parâmetro exclusivo de vetor, combinar
um resultado separado com esse parâmetro, retorno por referência
nem mistura de empréstimos
de vetores e referências a escalares na mesma assinatura. Tipos de
elemento com destrutor e lifetimes gerais do Rust também ficam fora deste
subconjunto.

## Vetores de pares escalares

Assinaturas de função com empréstimos compartilhados ou exclusivos de vetores de pares preservam o tipo lógico exato. O empréstimo exclusivo ainda exige retorno Unit.

O modo verificado também aceita um vetor local de pares com campos `int` ou
`bool`, como `Vec<(int, bool)>` e `Vec<(bool, int)>`:

```mika
func main() {
    mut contas: Vec<(int, bool)> = [(40, true)]
    contas.push((42, false))
    contas[0] = (41, true)
    println(contas[0].0)
    println(contas[1].1)
    println(contas.len())
}
```

Use `.0` ou `.1` para ler um campo. `push` e a atribuição a um índice
recebem os dois campos. `pop()` em uma instrução descarta a última linha;
`pop().unwrap().0` ou `pop().unwrap().1` tira a linha e retorna o campo
escolhido. Movimentos, empréstimos locais e descarte seguem as regras dos
vetores escalares. Um parâmetro ou retorno por valor transfere o vetor
quando o formato do par coincide exatamente. Por exemplo,
`Vec<(int, bool)>` e `Vec<(bool, int)>` não são intercambiáveis, mesmo
usando o mesmo tamanho de armazenamento. Um empréstimo não pode ser
transferido como dono e um vetor de pares não pode virar vetor escalar.
Veja [o exemplo de transferência entre funções](../../examples/mikasa/tuple-vec-functions.mika).
Ainda não há aninhamento de vetores de pares, campos com destrutor ou
empréstimos independentes a cada campo.

A VM verificada, o JIT e o AOT usam um único vetor de armazenamento, com
dois slots de 64 bits por linha. Isso preserva todo o intervalo de `int`
e verifica os limites antes de ler ou gravar. Não há endereço ou slot bruto
na API. O transpiler usa o próprio `Vec<(i64, bool)>` do Rust.

```sh
astra run --owned examples/mikasa/tuple-vec.mika
astra native examples/mikasa/tuple-vec.mika --target linux-x86_64 -o tuple-vec
astra jit examples/mikasa/tuple-vec.mika
cargo test --locked -p astra-vm --test tuple_vectors
cargo test --locked -p astra-vm --features jit --test tuple_vectors
```
