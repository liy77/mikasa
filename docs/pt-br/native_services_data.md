# @data: hashes, autenticação, bytes aleatórios e codecs

[English](../en/native_services_data.md)

`@data` expõe algoritmos binários reais pelo [gateway nativo compartilhado](native-services.md), usando o mesmo [banco de bytes de 1 MiB](native_services_buffer.md) dos outros serviços. Utiliza implementações de produção de SHA-2, HMAC, aleatoriedade segura apoiada pelo sistema operacional e zlib do miniz; não é uma API de criptografia reversível nem uma API genérica do Rust.

## Classes Crypto e Binary (recomendadas)

Importe estas classes utilitárias estáticas de `@data`. Elas delegam às funções existentes de Buffer gerenciado e aos algoritmos nativos; não há uma segunda implementação criptográfica nem objeto global mutável.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    hex = Binary::hexEncode(digest)
    println(hex.toString())
    hex.free()
    digest.free()
    input.free()
}
```

Saída esperada: SHA-256 de abc em hexadecimal minúsculo (ba7816bf…15ad).

| Utilitário estático | Resultado |
| --- | --- |
| `Crypto::sha256(input: Buffer) -> Buffer` | Buffer próprio de digest de 32 bytes |
| `Crypto::sha512(input: Buffer) -> Buffer` | Buffer próprio de digest de 64 bytes |
| `Crypto::random(size: int) -> Buffer` | Buffer próprio de bytes aleatórios criptograficamente seguros |
| `Crypto::hmacSha256Into(key: Buffer, message: Buffer, output: Buffer) -> int` | 32 bytes de autenticação ou status negativo |
| `Binary::hexEncode(input: Buffer) -> Buffer` | Buffer próprio de hexadecimal minúsculo |
| `Binary::base64Encode(input: Buffer) -> Buffer` | Buffer próprio de Base64 canônico preenchido |
| `Binary::hexDecodeInto(input: Buffer, output: Buffer) -> int` | quantidade de bytes decodificados ou status negativo |
| `Binary::base64DecodeInto(input: Buffer, output: Buffer) -> int` | quantidade de bytes decodificados ou status negativo |
| `Binary::zlibCompressInto(input: Buffer, output: Buffer) -> int` | quantidade de bytes zlib portátil nível 1 ou status negativo |
| `Binary::zlibDecompressInto(input: Buffer, output: Buffer) -> int` | bytes zlib descompactados estritamente ou status negativo |

Utilitários estáticos que retornam Buffer alocam um Buffer independente, que o chamador deve liberar. Os utilitários Into gravam apenas no Buffer de saída existente e mantêm sua capacidade; trunque após sucesso quando necessário. Entradas pertencem ao chamador. O wrapper gerenciado HMAC `hmac_sha256_into(key,message,output)` também está disponível diretamente. As regras de erros e capacidade abaixo continuam válidas; falhas de alocação e handles de Buffer inválidos são diagnósticos de execução. Hashes e HMAC não são criptografia de dados nem hash de senha. Para níveis de compactação selecionáveis e DEFLATE bruto, veja as [classes Zlib/Deflate](native_services_zlib_fast.md).

## Referência da API

| Op | Assinatura | Retorno em caso de sucesso |
| --- | --- | --- |
| 500 | `sha256(offset: int, length: int, output: int, capacity: int) -> int` | 32 bytes do digest |
| 501 | `sha512(offset: int, length: int, output: int, capacity: int) -> int` | 64 bytes do digest |
| 502 | `secure_random(offset: int, length: int) -> int` | length bytes aleatórios |
| 503 | `hmac_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | 32 bytes da etiqueta de autenticação |
| 504 | `hex_encode(offset: int, length: int, output: int, capacity: int) -> int` | 2 × length bytes ASCII |
| 505 | `hex_decode(offset: int, length: int, output: int, capacity: int) -> int` | length / 2 bytes binários |
| 506 | `base64_encode(offset: int, length: int, output: int, capacity: int) -> int` | 4 × ceil(length / 3) bytes ASCII |
| 507 | `base64_decode(offset: int, length: int, output: int, capacity: int) -> int` | bytes decodificados |
| 508 | `zlib_compress(offset: int, length: int, output: int, capacity: int) -> int` | bytes compactados |
| 509 | `zlib_decompress(offset: int, length: int, output: int, capacity: int) -> int` | bytes descompactados |

Exceto para geração aleatória e HMAC, os argumentos descrevem o intervalo de bytes de entrada (offset, length) e o intervalo de saída (output, capacity). O retorno é o número real de bytes gravados ou um código negativo. Pode ser zero para uma carga decodificada vazia. Os intervalos de entrada e saída são verificados antes do uso; a saída é calculada separadamente primeiro, garantindo segurança mesmo com sobreposição entre entrada e saída. Apenas o número de bytes devolvido é gravado; os bytes seguintes permanecem inalterados.

## Hashes, HMAC e aleatoriedade segura

**sha256** e **sha512** gravam digests binários puros (32 e 64 bytes), não caracteres hexadecimais. Chame hex_encode para converter esses bytes em 64 ou 128 caracteres hexadecimais minúsculos. SHA-2 produz um resumo unidirecional, não é criptografia reversível, esquema de hash de senhas nem comprovação de autenticidade por si só.

**hmac_sha256** calcula uma etiqueta de autenticação com chave sobre dados binários. O descritor deve possuir exatamente 32 bytes (length = 32) e consistir em quatro palavras i64 com sinal em little-endian, gravadas com buffer_write_i64:

| Deslocamento no descritor | Campo |
| --- | --- |
| +0 | deslocamento da chave em bytes |
| +8 | comprimento da chave em bytes |
| +16 | deslocamento da mensagem em bytes |
| +24 | comprimento da mensagem em bytes |

Os quatro campos descrevem intervalos não negativos e verificados dentro do banco. A chave e a mensagem são binárias e podem conter bytes zero. A etiqueta ocupa 32 bytes em output. HMAC autentica a mensagem usando um segredo compartilhado; não criptografa a mensagem. Evite imprimir segredos ou manter chaves em um deslocamento compartilhado após o uso; buffer_fill pode sobrescrever uma região do banco, mas não garante a eliminação segura de todas as cópias feitas pelo runtime.

**secure_random** grava bytes criptograficamente seguros provenientes do provedor criptográfico do host (AWS-LC). Devolve o comprimento solicitado ou -1 em caso de falha do provedor; nessa falha o destino é zerado. Não possui semente fornecida pelo usuário, é intencionalmente não determinístico e não deve ser usado como gerador pseudoaleatório para testes reproduzíveis.

## Codificação e compactação

**hex_encode** grava números hexadecimais ASCII minúsculos; **hex_decode** aceita dígitos hexadecimais maiúsculos ou minúsculos, exige comprimento de entrada par e rejeita separadores, prefixos e espaços em branco. **base64_encode** grava Base64 ASCII padrão com preenchimento, usando o alfabeto RFC 4648 A-Z, a-z, 0-9, + e /. **base64_decode** aceita apenas a forma canônica com preenchimento: comprimento múltiplo de quatro, alfabeto válido, preenchimento final quando necessário e bits não utilizados dos últimos sextetos iguais a zero. Rejeita variantes seguras para URL, espaços em branco e preenchimento não canônico.

**zlib_compress** grava um único fluxo DEFLATE encapsulado em zlib (não gzip, ZIP nem DEFLATE puro). A compactação utiliza nível 1; a saída compactada pode exceder o tamanho da entrada e não precisa coincidir byte por byte com outro codificador. **zlib_decompress** impõe a capacidade do destino antes de gravar e verifica todo o quadro; rejeita dados truncados, malformados ou seguidos de bytes excedentes. O banco de 1 MiB limita os intervalos codificados e decodificados, e o chamador precisa informar uma capacidade real de saída mesmo para dados altamente compactáveis. A API não possui estado de fluxo incremental nem nível de compactação configurável.

## Erros

| Retorno ou condição | Significado |
| --- | --- |
| >= 0 | Número real de bytes gravados |
| -1 | Falha do provedor de aleatoriedade segura; destino zerado |
| -3 | Codificação inválida, comprimento inválido do descritor HMAC ou dados zlib inválidos |
| -6 | Capacidade de destino insuficiente, inclusive expansão zlib além do limite |
| Erro/interrupção de execução | Deslocamento ou comprimento negativo, estouro, intervalo fora do banco, operação ABI inválida |

Exceto pelo zeramento explícito na falha de aleatoriedade segura, códigos de retorno negativos deixam o destino inalterado. Sempre verifique o retorno antes de reutilizá-lo como comprimento. Os argumentos não usados do gateway de aleatoriedade segura são reservados e devem ser zero. O gateway possui efeitos conservadores (io, net, fs, env, process), inclusive para hashes e codecs; funções Pure e execuções protegidas não podem invocá-lo.

## Exemplo

```mika
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { sha256, hex_encode, base64_encode, base64_decode, zlib_compress, zlib_decompress, hmac_sha256, secure_random } from @data

func main() {
    n = buffer_write_text(0,"abc")
    digest = sha256(0,n,32,32)
    if digest == 32 {
        count = hex_encode(32,digest,96,64)
        println(count)
        println(buffer_get(96))
    }
    b64 = base64_encode(0,n,200,4)
    if b64 == 4 { println(base64_decode(200,b64,220,3)) }
    packed = zlib_compress(0,n,256,64)
    if packed > 0 { println(zlib_decompress(256,packed,320,3)) }
    key_len = buffer_write_text(400,"key")
    buffer_write_i64(448,400)
    buffer_write_i64(456,key_len)
    buffer_write_i64(464,0)
    buffer_write_i64(472,n)
    println(hmac_sha256(448,32,512,32))
    println(secure_random(600,16))
}
```

Saída esperada em caso de sucesso: 64, 98, 3, 3, 32, 16. O digest binário de abc tem 32 bytes; sua forma hexadecimal minúscula começa com b (ASCII 98). A saída aleatória não é impressa. Testes de resultados conhecidos, entrada malformada, saída sobreposta e descompactação limitada estão na implementação do serviço nativo de dados e em `examples/native/service_composition.mika`.

## Backends e limites

Disponível na VM Astra, na VM com ownership verificado, no JIT Cranelift (recurso jit) e no PE/ELF nativo com intermediário via `astra native-services`. O AOT emite código de máquina real e utiliza o intermediário do serviço compartilhado nessas operações; um executável dependente do serviço não é autônomo. O runtime não oferece acesso a ponteiros arbitrários, API de armazenamento arbitrário de chaves, conjunto genérico de cifras, KDF de senhas, objeto de hash incremental ou transpilação para Rust como alternativa. Execute programas locais confiáveis; o gateway geral de serviços não é uma sandbox.

Veja também [banco binário e descritores](native_services_buffer.md).

## API de alto nível

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo. Funções que retornam Buffer alocam resultado e interrompem em caso de erro. Variantes into devolvem status/quantidade.

- `sha256_buffer(data: Buffer) -> Buffer`
- `sha512_buffer(data: Buffer) -> Buffer`
- `hex_buffer(data: Buffer) -> Buffer`
- `base64_buffer(data: Buffer) -> Buffer`
- `random_buffer(size: int) -> Buffer`
- `hex_decode_into(input: Buffer, output: Buffer) -> int`
- `base64_decode_into(input: Buffer, output: Buffer) -> int`
- `zlib_compress_into(input: Buffer, output: Buffer) -> int`
- `zlib_decompress_into(input: Buffer, output: Buffer) -> int`

```mika
import { Buffer } from @buffer
import { sha256_buffer, hex_buffer } from @data
func main() {
    data = Buffer::from("abc")
    digest = sha256_buffer(data)
    hex = hex_buffer(digest)
    println(hex.toString())
    hex.free()
    digest.free()
    data.free()
}
```
