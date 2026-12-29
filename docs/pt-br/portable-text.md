# Texto, caracteres e somas de verificação portáteis

[English](../en/portable-text.md)

Estas bibliotecas são implementadas em código Mikasa e efetuam cálculos puros,
sem serviços externos, arquivos, rede ou ponteiros inseguros. As importações
nomeadas destinam-se à VM, ao Rust gerado e ao subconjunto escalar AOT
independente x86-64. Não são equivalentes às traits genéricas do Rust,
ao String mutável, à normalização Unicode, à segmentação de grafemas ou
ao hash criptográfico.

| Importação | Funções |
| --- | --- |
| `@ascii` | `is_ascii`, `is_ascii_digit`, `is_ascii_uppercase`, `is_ascii_lowercase`, `is_ascii_alphabetic`, `is_ascii_alphanumeric`, `is_ascii_hexdigit`, `is_ascii_whitespace`, `is_ascii_control`, `is_ascii_graphic`, `is_ascii_punctuation`, `to_ascii_uppercase`, `to_ascii_lowercase` |
| `@char` | `is_scalar`, `len_utf8`, `len_utf16`, `to_digit`, `from_digit` |
| `@str`, `@string` | `byte_count`, `char_count`, `is_ascii_text`, `starts_with`, `ends_with`, `find_byte`, `compare_bytes`, `parse_int` |
| `@hash` | `adler32`, `djb2_32` |

As funções ASCII recebem um inteiro que representa um byte ou escalar.
Predicados retornam bool; conversões de maiúsculas/minúsculas preservam
valores fora das letras ASCII. Espaço em branco segue a definição ASCII
do Rust: tabulação, nova linha, avanço de página, retorno de carro e espaço,
excluindo tabulação vertical.

Caracteres são representados por inteiros escalares Unicode (0 a U+10FFFF,
sem substitutos UTF-16), não por um tipo char separado. Comprimentos retornam
`Result<int,int>`. Conversões de dígitos aceitam bases de 2 a 36. Erro 1:
escalar/base inválidos; erro 2: dígito inválido. `from_digit` produz ASCII
minúsculo.

As funções de texto recebem strings UTF-8 imutáveis de até 65.536 bytes
cada. `char_count` conta escalares, não caracteres exibidos. `find_byte`
retorna índice em bytes ou -1 quando ausente; `compare_bytes` retorna -1/0/1
por ordem lexicográfica dos bytes. Erros: 1 limite de tamanho, 2 byte ou sintaxe
decimal inválidos, 3 overflow decimal de inteiro de 64 bits com sinal.
`parse_int` aceita sinal opcional e dígitos decimais ASCII, sem espaços ou
separadores. As somas de verificação operam sobre os bytes UTF-8 exatos,
incluindo NUL, com o mesmo limite de tamanho, e produzem valor de 32 bits
não negativo em int ou Err(1). **Não são hashes seguros**; para segurança,
use a biblioteca criptográfica documentada.

Use match explícito de Result para portabilidade nativa. O
[programa de teste compartilhado](../../examples/mikasa/portable-text.mika)
exercita Unicode, ASCII, limites, sinais e vetores de checksum conhecidos.
Consulte também [números e coleções](stdlib-numeric.md) e
[importações diretas do Rust](precise-stdlib.md), o dialeto distinto do compilador Rust.

## Texto portátil avançado e hashing incremental

Os exports seguintes usam a biblioteca portátil standalone em código Mikasa.
Offsets de texto são **bytes** UTF-8, não índices de escalares Unicode. As
operações que produzem texto retornam `Result<Vec<int>,int>` de bytes UTF-8
(use `utf8_from_bytes` de `@text_data` para decodificar). O limite permanece
65.536 bytes por entrada/saída: `Err(1)` indica excesso e `Err(2)` parâmetro
inválido, sem truncamento silencioso.

- `@str` / `@string`: `find_text(text,pattern)` (busca linear com tabela
  de prefixos, -1 quando ausente, 0 para padrão vazio),
  `count_text(text,pattern)` e `replace_text_bytes(text,pattern,replacement)`
  (sem sobreposição; rejeitam padrão vazio), `repeat_text_bytes(text,count)`,
  `trim_ascii_bytes(text)`, `uppercase_ascii_bytes(text)`,
  `lowercase_ascii_bytes(text)`. Trim remove espaço e U+0009–U+000D das
  extremidades. Conversões de caixa ASCII preservam os demais bytes UTF-8,
  não são case folding Unicode.
- `@char`: `is_unicode_whitespace`, `is_unicode_control`,
  `encode_utf8_scalar`, `encode_utf16_scalar`. A codificação rejeita
  escalares inválidos (incluindo surrogates) com `Err(1)`. UTF-16 retorna
  unidades de código, não bytes serializados; não há BOM.
- `@ascii`: `eq_ignore_ascii_case` para escalares e
  `ascii_equal_text` para texto, ignorando apenas caixa ASCII.
- `@hash`: `adler32_update(state,text)`, `djb2_32_update(state,text)`,
  `fnv1a32(text)` e `fnv1a32_update(seed,text)`. Inicie com 1, 5381 e
  2166136261 respectivamente, passando o resultado anterior a cada bloco.
  O checksum u32 é representado como int; estados inválidos retornam
  `Err(2)`. São algoritmos **não criptográficos**.

```mika
import { find_text, replace_text_bytes } from @str
import { utf8_from_bytes } from @text_data
func main() {
    match find_text("café","é") { Ok(index) => println(index), Err(code) => println(code) }
    match replace_text_bytes("hello hello","hello","oi") {
        Ok(bytes) => println(utf8_from_bytes(bytes).unwrap()),
        Err(code) => println(code),
    }
}
```

Saída esperada: `3` e `oi oi`.

O [exemplo de conformidade UTF-8](../../examples/mikasa/utf8-scalar-boundaries.mika)
distingue bytes e valores escalares Unicode: ação precomposto (6/4), ação decomposto
(8/6), 👩🏽‍💻 (15/4) e a-NUL-b (3/3). Não são contagens de grafemas nem normalização.
