# native_buffer: memória binária verificada

[English](../en/native_services_buffer.md)

`native_buffer` é uma biblioteca-fonte sobre as primitivas do banco de bytes do Astra. Use importações por nome; nenhum endereço devolvido pela biblioteca é um ponteiro. É a memória binária compartilhada usada por [native_data](native_services_data.md), [native_net](native_services_net.md), [native_io](native_services_io.md) e pelos demais [serviços nativos](native-services.md).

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

O banco privado contém 1.048.576 bytes, numerados de 0 a 1.048.575, e começa zerado a cada execução. Um intervalo só é válido quando o deslocamento e o comprimento são não negativos e sua soma não excede 1.048.576; o deslocamento imediatamente após o último byte só é permitido para um intervalo vazio. Um byte isolado exige um deslocamento anterior ao fim. Estouro de inteiro com sinal, acessos fora dos limites e valores fora de 0 a 255 são erros de execução (a execução nativa é interrompida); essas falhas não devolvem um código negativo. Não há acesso a memória arbitrária, descritores do sistema operacional ou ponteiros emprestados.

Use deslocamentos explícitos e sem sobreposição para registros ativos e reserve capacidade de saída antes de chamar outra biblioteca. Gravar um i64 em 16 ocupa os bytes 16 a 23. O valor 72623859790382856 (0x0102030405060708) é armazenado como 08 07 06 05 04 03 02 01. Descritores são compostos dessas palavras de oito bytes na ordem especificada por cada serviço. O armazenamento do banco não tem tipos nem alocação automática; o programador escolhe os deslocamentos e controla os comprimentos.

## Exemplo

```mika
import { buffer_get, buffer_set, buffer_fill, buffer_copy, buffer_write_text, buffer_write_i64, buffer_read_i64 } from native_buffer

func main() {
    buffer_fill(0,8,0)
    buffer_set(0,255)
    buffer_set(1,128)
    buffer_copy(4,0,2)
    println(buffer_get(4))
    println(buffer_get(5))
    buffer_write_i64(16,-9223372036854775807 - 1)
    println(buffer_read_i64(16))
    println(buffer_write_text(32,"é"))
    println(buffer_get(32))
    println(buffer_get(33))
}
```

Saída esperada, um valor por linha: 255, 128, -9223372036854775808, 2, 195, 169. Os três últimos valores mostram que é ocupa dois bytes UTF-8. As primitivas verificadas e a ida e volta de todos os bits do inteiro com sinal são cobertas por `native_service_vmjit.rs` nos testes de integração do Astra.

## Backends e limites

Disponível em `astra run`, `astra run --owned`, `astra jit` (recurso Cranelift) e AOT direto (`astra native`, PE/ELF real). Quando combinado com outros serviços que usam o gateway, use `astra native-services` com o intermediário de execução. O comando de serviços rejeita um programa que usa apenas buffers, pois ele não precisa do gateway. As execuções VM/JIT reiniciam o banco entre invocações; programas autônomos começam com um novo banco no processo. Essas operações possuem o efeito io mesmo quando apenas leem memória e não são permitidas em Pure ou em execução protegida. O banco não é uma abstração de memória compartilhada segura entre threads, não cresce e não utiliza transpilação para Rust como alternativa.

Próximo: [processamento de dados binários](native_services_data.md).
