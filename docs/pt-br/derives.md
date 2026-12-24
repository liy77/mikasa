# Derivações explícitas de traits

[English](../en/derives.md)

Use #[derive(Trait, ...)] em struct, class ou enum para solicitar os traits
reais do Rust. Os limites dos campos são verificados pela compilação Rust.

```mika
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Key { value: int }

func main() {
    key = Key::default()
    copied = key.clone()
    println(copied.value)
}
```

```mika
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Direction {
    #[default] North,
    South,
}
```

Derives explícitos substituem os derives automáticos do transpilador; liste
todos os traits necessários. Debug permite formatação de depuração; Clone e
Copy controlam clonagem/cópia; PartialEq e Eq definem igualdade; PartialOrd e
Ord definem ordenação; Hash gera hash compatível com igualdade; Default usa
valores padrão. Em enums, marque uma variante unit com #[default].
Copy precisa de Clone; Ord precisa de PartialOrd e Eq; strings não são Copy e
floats não são Eq/Ord. Derives personalizados qualificados precisam das macros
e dependências correspondentes. Em declarações codable, Serialize e Deserialize
são acrescentados apenas quando faltam.

O AOT direto do Astra aceita derives explícitos em structs com campos
nomeados, não genéricas, contendo int/bool e registros escalares aninhados
declarados e derivados explicitamente no mesmo arquivo. Todos os traits
dos campos e seus pré-requisitos são verificados mesmo sem usar as operações.
Atributos derive múltiplos são aceitos; traits duplicados, atributos
empilhados que não sejam derive e conflitos de método são rejeitados.

| Trait | Operação nativa |
|---|---|
| Default | Type::default() constrói zero/false recursivamente |
| Clone | valor.clone() copia o registro escalar por valor |
| Copy | valida a cópia por valor; operação nativa explícita valor.copy() |
| PartialEq / Eq | valor == outro, valor != outro, .eq(outro), .ne(outro) |
| PartialOrd | <, <=, >, >= ou .partial_cmp(outro), retornando -1/0/1 |
| Ord | .cmp(outro), retornando -1/0/1 na ordem dos campos declarados |
| Hash | .hash() retorna FNV-1a-32 determinístico como int não negativo |
| Debug | dbg(valor) escreve os campos em stderr e retorna a cópia; .debug() escreve uma linha |

Hash processa cada campo int/bool, inclusive aninhado, como oito bytes
little-endian em complemento de dois (bool vale 0 ou 1). Não é criptográfico
e pode colidir. Valores iguais produzem o mesmo hash; não é o protocolo
Hasher configurável do Rust. A ordenação é lexicográfica na ordem de
declaração, com inteiros com sinal e false antes de true. Registros escalares
do Astra já são copiados por valor; Copy valida os pré-requisitos dos
campos e Clone, não implementa o sistema de moves/traits genéricos do Rust.

Exemplo nativo:

```mika
#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Key { index: int, active: bool }

func main() {
    first = Key::default()
    mut second = first.clone()
    second.index = 42
    second.active = true
    println(first.index, second.index)
    println(first < second, first != second)
    println(first.cmp(second))
    println(second.hash())
    captured = dbg(second)
    println(captured.active)
}
```

O executável usa operações escalares verificadas e saída real, sem
transpilação Rust ou chamadas de host. Associe resultados de registros
a uma variável antes de usá-los como argumentos de outras funções.
A VM comum e VM com ownership rejeitam derives explícitos. Structs
genéricas, classes, enums, floats/strings/heap como campos, bounds
arbitrários, macros personalizadas e structs com invariantes ainda
não são suportados neste subconjunto nativo. O JIT com o recurso
ativado usa a mesma preparação da fonte; a interface completa de traits
do Rust (incluindo formatadores e hashers) continua separada.
