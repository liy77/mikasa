# Representações de tipos (repr)

[English](../en/repr.md)

Consulte [tipos do Mikasa](types.md) para nomes, larguras e suporte por backend.

Use `#[repr(...)]` em um tipo nomeado quando a representação binária for relevante. No backend Rust, o atributo é preservado de verdade: o Rust determina o layout da memória, a ABI e valida as regras de campos e variantes. O Mikasa reconhece a anotação e informa combinações, argumentos ou posições inválidas durante o `check` e no editor.

## Perfil portável para registros escalares

Na VM Astra, VM com ownership e AOT nativo direto x86-64, o perfil portável implementa **serialização de bytes no layout C**, sem prometer que os slots internos de execução têm ABI C. Ele aceita structs comuns, nomeadas e não genéricas com campos `bool`, `int`/`i64`, `f64`:

- `#[repr(C)]`: ordem da declaração, alinhamento e padding C.
- `#[repr(C, packed)]` ou `#[repr(C, packed(N))]`: limita o alinhamento de campos a N (1 por padrão).
- `#[repr(C, align(N))]`: alinhamento mínimo N; arredonda o padding final.
- `#[repr(transparent)]`: exatamente um campo escalar suportado.

O perfil usa o layout C little-endian x86-64 (bool tamanho/alinhamento 1, int assinado 8/8, f64 8/8). O alinhamento deve ser potência de dois positiva, até 256 para o perfil; o layout de bytes está limitado a 4096 bytes. Não implica endereços de memória de campos, empréstimos desalinhados, unions, registros aninhados, tipos polimórficos, referências ou structs recebidas por valor em ABI C. Representações não suportadas são rejeitadas no Astra; a anotação não é apagada silenciosamente.

O compilador gera métodos automaticamente:

```mikasa
#[repr(C)]
struct Header {
    active: bool
    count: int
    done: bool
}

func main() {
    header = Header { active: true, count: 258, done: false }
    println(Header::repr_size())           // 24
    println(Header::repr_align())          // 8
    println(Header::repr_offset("count"))  // 8
    bytes = header.repr_bytes()
    println(bytes[8])                     // 2
    println(bytes[9])                     // 1
}
```

`repr_bytes()` devolve um `Vec<int>` de bytes 0–255, com padding zero determinístico. Inteiros usam complemento de dois e little-endian; floats preservam bits IEEE. `repr_offset(nome)` devolve -1 quando não existe campo. O vetor não altera a origem. Para um buffer binário no Astra, use `Buffer::from_bytes(header.repr_bytes())` com [@buffer](native_services_buffer.md); não trate os elementos internos do vetor como ponteiro C.

```sh
mikasa run examples/native/repr_layout.mika
mikasa run --backend vm examples/native/repr_layout.mika
mikasa run --backend rust examples/native/repr_layout.mika
```

O backend Rust também gera os métodos do mesmo perfil de registros escalares, usando o layout Rust real do alvo (a paridade de bytes é definida para x86-64). Os testes conferem o layout com `size_of`, `align_of`, `offset_of!` do Rust e bytes reais.

## Representações específicas do Rust

```mikasa
#[repr(u8)]
enum State {
    Ready = 7,
    Running = 200
}
```

Representações inteiras de enum (`u8/u16/u32/u64/u128/usize` e tipos assinados) e outros layouts válidos do Rust são emitidos como atributos reais Rust. Use `mikasa build --backend rust` ou `mikasa run --backend rust`. O compilador Rust confere discriminantes, campos, variantes, alinhamento e outras regras da ABI. `repr(Rust)` seleciona explicitamente sua representação.

O perfil portável Astra não admite repr inteira de enum, layouts padrão Rust, tipos genéricos ou heap, nem estruturas FFI arbitrárias. Consulte [interoperabilidade C e C++](mikasa-c-interop.md) para a fronteira de símbolos escalares; passagem de structs por valor e aliasing de referências não fazem parte dela. O JIT opcional depende do suporte existente a expressões e vetores, sem promessa de ABI independente.

## Segurança de tipos packed

A representação packed controla a fronteira binária. No Astra, o acesso aos campos continua sendo acesso verificado a valores da linguagem, não a ponteiro desalinhado. O Rust aplica suas restrições próprias a referências de campos packed. Copie um escalar antes de passar por referência; a serialização gerada copia os valores. Nunca exponha padding não inicializado.
