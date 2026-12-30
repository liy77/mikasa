# @buffer: memória binária verificada

[English](../en/native_services_buffer.md)

`@buffer` é uma biblioteca-fonte sobre as primitivas do banco de bytes do Astra. Use importações por nome; nenhum endereço devolvido pela biblioteca é um ponteiro. É a memória binária compartilhada usada por [@data](native_services_data.md), [@net](native_services_net.md), [@io](native_services_io.md) e pelos demais [serviços nativos](native-services.md).

## Buffer gerenciado (recomendado)

`Buffer` encapsula memória binária sem offsets manuais. `Buffer::alloc` cria bytes zerados; `Buffer::from` recebe texto UTF-8 e `Buffer::from_bytes` recebe `Vec<int>` (0..255).

```mika
import { Buffer } from @buffer
func main() {
    message = Buffer::from("olá")
    println(message.length())
    println(message.to_string())
    values = Buffer::alloc(8)
    values.write_int64_le(0,-42)
    println(values.read_int64_le(0))
    values.free()
    message.free()
}
```

### Métodos
- `valid()`: consulta se o handle ainda está vivo, sem lançar erro em aliases liberados ou IDs desconhecidos.
- `is_utf8()`: valida toda a sequência UTF-8 sem lançar erro; retorna true para Buffer vazio válido e false para bytes inválidos ou handle vencido.
- `length()`, `get(index)`, `set(index,value)`: tamanho e acesso verificado a bytes.
- `fill(value)`, `write(text,index)`: preenche e escreve texto.
- `wipe(index,count)`: zera parte de um Buffer.
- `write_range(text,first,after,index)`: escreve parte de um texto.
- `read_int64_le(index)`, `write_int64_le(index,value)`: inteiro assinado de 64 bits.
- `to_string()`, `to_bytes()`: converte para UTF-8 estrito de qualquer tamanho de Buffer ou vetor copiado. Programas nativos com serviços têm uma arena de texto de 128 MiB.
- `text_range(first,after)`: UTF-8 estrito de parte de um Buffer, sem nova alocação.
- `slice(first,after)`, `copy_to(target,target_index,source_index,count)`: fatia independente e cópia com sobreposição.
- `truncate(size)`, `free()`: reduz tamanho, ou libera e zera; todos os aliases ficam inválidos após liberação.
O pool gerenciado tem 31 MiB no total e até 4.096 alocações vivas. Identificadores não são reutilizados. As alocações restantes são descartadas ao encerrar. Ao misturar chamadas com offsets manuais, mantenha os offsets brutos abaixo de 1.048.576. A API bruta tem um banco físico de 32 MiB e suporta AOT independente; chamadas de serviço só podem acessar o primeiro MiB e a extensão gerenciada ativa; Buffer gerenciado usa `astra native-services` no PE/ELF. A biblioteca não é compartilhada entre threads. Programas com serviços nativos no Windows e no Linux compartilham o banco de bytes com o lançador e resolvem tamanho, posição e validade dos buffers vivos sem chamá-lo.

## Referência da API

| Assinatura | Retorno |
| --- | --- |
| `buffer_get(offset: int) -> int` | 0..255 |
| `buffer_set(offset: int, value: int) -> void` | Unit (sem valor) |
| `buffer_fill(offset: int, length: int, value: int) -> void` | Unit (sem valor) |
| `buffer_copy(dest: int, src: int, length: int) -> void` | Unit (sem valor) |
| `buffer_write_text(offset: int, value: &str) -> int` | bytes UTF-8 |
| `buffer_write_i64(offset: int, value: int) -> void` | Unit (sem valor) |
| `buffer_read_i64(offset: int) -> int` | i64 com sinal |

- **buffer_get** lê um byte sem sinal e o devolve como inteiro; **buffer_set** substitui exatamente um byte. Os valores devem estar entre 0 e 255.
- **buffer_fill** preenche cada byte do intervalo semiaberto [offset, offset + length) com o valor fornecido. Um comprimento zero não altera nada, mas o deslocamento e o valor do byte ainda precisam ser válidos.
- **buffer_copy** copia exatamente length bytes de src para dest. Ambos os intervalos são validados antes da cópia. A semântica é de memmove: regiões sobrepostas funcionam nas duas direções, inclusive quando são iguais.
- **buffer_write_text** copia os bytes UTF-8 da string, inclusive NUL incorporado, se houver, e devolve sua quantidade. Não acrescenta um terminador nem conta caracteres. O intervalo inteiro é verificado antes da escrita.
- **buffer_write_i64** grava exatamente oito bytes em complemento de dois, na ordem little-endian. **buffer_read_i64** reverte esse formato e preserva todos os inteiros de 64 bits com sinal, inclusive -9223372036854775808 e 9223372036854775807. Deslocamentos desalinhados funcionam.

## Memória e descritores

O banco privado contém 33.554.432 bytes, numerados de 0 a 33.554.431, e começa zerado a cada execução. Um intervalo só é válido quando o deslocamento e o comprimento são não negativos e sua soma não excede 33.554.432; o deslocamento imediatamente após o último byte só é permitido para um intervalo vazio. Um byte isolado exige um deslocamento anterior ao fim. Estouro de inteiro com sinal, acessos fora dos limites e valores fora de 0 a 255 são erros de execução (a execução nativa é interrompida); essas falhas não devolvem um código negativo. Não há acesso a memória arbitrária, descritores do sistema operacional ou ponteiros emprestados.

Use deslocamentos explícitos e sem sobreposição para registros ativos e reserve capacidade de saída antes de chamar outra biblioteca. Gravar um i64 em 16 ocupa os bytes 16 a 23. O valor 72623859790382856 (0x0102030405060708) é armazenado como 08 07 06 05 04 03 02 01. Descritores são compostos dessas palavras de oito bytes na ordem especificada por cada serviço. O armazenamento do banco não tem tipos nem alocação automática; o programador escolhe os deslocamentos e controla os comprimentos.

## Exemplo com classes gerenciadas

Saída esperada: 255, 128, -9223372036854775808, 2, 195, 169. Cada Buffer possui sua própria alocação. A cópia via slice é independente; a regressão bruta `native_service_vmjit.rs` ainda cobre primitivas diretas.

```mika
import { Buffer } from @buffer

func main() {
    bytes = Buffer::from_bytes([255,128])
    copy = bytes.slice(0,bytes.length())
    println(copy.get(0))
    println(copy.get(1))
    signed = Buffer::alloc(8)
    signed.write_int64_le(0,-9223372036854775807 - 1)
    println(signed.read_int64_le(0))
    encoded = Buffer::from("é")
    println(encoded.length())
    println(encoded.get(0))
    println(encoded.get(1))
    encoded.free()
    signed.free()
    copy.free()
    bytes.free()
}
```

Arquivo executável: [buffer_class_values.mika](../../examples/native/buffer_class_values.mika).

## Backends e limites

Disponível em `astra run`, `astra run --owned`, `astra jit` (recurso Cranelift) e AOT direto (`astra native`, PE/ELF real). Quando combinado com outros serviços que usam o gateway, use `astra native-services` com o intermediário de execução. O comando de serviços rejeita um programa que usa apenas buffers, pois ele não precisa do gateway. As execuções VM/JIT reiniciam o banco entre invocações; programas autônomos começam com um novo banco no processo. Essas operações possuem o efeito io mesmo quando apenas leem memória e não são permitidas em Pure ou em execução protegida. O banco não é uma abstração de memória compartilhada segura entre threads, não cresce e não utiliza transpilação para Rust como alternativa.

Próximo: [processamento de dados binários](native_services_data.md).
