# @data: hashes, acordo de chaves, AEAD, assinaturas e codecs

[English](../en/native_services_data.md)

`@data` expõe algoritmos binários reais pelo [gateway nativo compartilhado](native-services.md), usando o mesmo [banco de bytes verificado](native_services_buffer.md) dos outros serviços. Utiliza implementações de produção de SHA-2, HMAC, HKDF e AES-GCM do AWS-LC, X25519 e XEdDSA do curve25519-dalek, aleatoriedade segura apoiada pelo sistema operacional e zlib do miniz. São as primitivas usadas por protocolos no estilo Signal e Noise (por exemplo o handshake do WhatsApp Web); não é uma API genérica do Rust.

## Classes Crypto e Binary (recomendadas)

Importe estas classes utilitárias estáticas de `@data`. Elas delegam às funções existentes de Buffer gerenciado e aos algoritmos nativos; não há uma segunda implementação criptográfica nem objeto global mutável.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    hex = Binary::hex_encode(digest)
    println(hex.to_string())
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
| `Crypto::hmac_sha256_into(key: Buffer, message: Buffer, output: Buffer) -> int` | 32 bytes de autenticação ou status negativo |
| `Crypto::x25519_public(private_key: Buffer) -> Buffer` | Buffer próprio com a chave pública Curve25519 de 32 bytes |
| `Crypto::x25519_shared(private_key: Buffer, public_key: Buffer) -> Buffer` | Buffer próprio com o segredo compartilhado de 32 bytes (vazio se os tamanhos forem inválidos) |
| `Crypto::hkdf_sha256(salt: Buffer, ikm: Buffer, info: Buffer, length: int) -> Buffer` | Buffer próprio com `length` bytes derivados (1..8160) |
| `Crypto::aes_gcm_seal(key: Buffer, nonce: Buffer, aad: Buffer, plain: Buffer) -> Buffer` | Buffer próprio com o texto cifrado seguido da etiqueta de 16 bytes |
| `Crypto::aes_gcm_open(key: Buffer, nonce: Buffer, aad: Buffer, sealed: Buffer) -> Buffer` | Buffer próprio com o texto claro; vazio se a autenticação falhar |
| `Crypto::aes_gcm_open_in_place(key: Buffer, nonce: Buffer, aad: Buffer, data: Buffer) -> int` | decifra `data` nele mesmo e o trunca; retorna o tamanho do texto claro, ou um erro negativo deixando `data` intacto. Uma mensagem grande ocupa só o próprio tamanho no pool de 31 MiB |
| `Crypto::xeddsa_sign(private_key: Buffer, message: Buffer) -> Buffer` | Buffer próprio com a assinatura XEdDSA de 64 bytes |
| `Crypto::xeddsa_verify(public_key: Buffer, message: Buffer, signature: Buffer) -> bool` | `true` apenas para assinatura válida |
| `Crypto::sha1(input: Buffer) -> Buffer` | Buffer próprio com o digest SHA-1 de 20 bytes (só para protocolos legados) |
| `Crypto::aes_ige_encrypt(key: Buffer, iv: Buffer, plain: Buffer) -> Buffer` | Buffer próprio com o texto cifrado AES-256-IGE (MTProto) |
| `Crypto::aes_ige_decrypt(key: Buffer, iv: Buffer, sealed: Buffer) -> Buffer` | Buffer próprio com o texto claro AES-256-IGE |
| `Crypto::mod_pow(base: Buffer, exponent: Buffer, modulus: Buffer) -> Buffer` | Buffer próprio big-endian com `base^exponent mod modulus`, no tamanho do módulo |
| `Crypto::pbkdf2_sha256(password: Buffer, salt: Buffer, iterations: int, length: int) -> Buffer` | Buffer próprio com a chave PBKDF2-HMAC-SHA256 de `length` bytes |
| `Crypto::aes_ctr(key: Buffer, iv: Buffer, data: Buffer) -> Buffer` | Buffer próprio com a saída AES-256-CTR (cifra e decifra) |
| `Crypto::aes_cbc_encrypt(key: Buffer, iv: Buffer, plain: Buffer) -> Buffer` | Buffer próprio com o texto cifrado AES-256-CBC com padding PKCS#7 |
| `Crypto::aes_cbc_decrypt_in_place(key: Buffer, iv: Buffer, data: Buffer) -> int` | decifra `data` nele mesmo e remove o padding; retorna o tamanho do texto claro, ou um erro negativo deixando `data` intacto |
| `Crypto::hkdf_sha256_each(salt: Buffer, items: Buffer, size: int, info: Buffer, length: int) -> Buffer` | HKDF-SHA256 de cada item de `size` bytes, `length` bytes cada, em um único pedido |
| `Crypto::aes_cbc_decrypt_each(key: Buffer, records: Buffer) -> Buffer` | abre registros com tamanho de 4 bytes little-endian, iv e dados; os textos claros voltam no mesmo formato, tamanho 0 quando um não abre |
| `Crypto::x3dh_seal_each(identity: Buffer, peers: Buffer, plain: Buffer) -> Buffer` | inicia uma sessão Signal (X3DH) com cada peer de 161 bytes e cifra `plain` para ele; tamanho 0 quando a assinatura não é válida |
| `Crypto::seal_file(key, iv, mac: Buffer, source: &str, target: &str) -> Buffer` | AES-256-CBC de um arquivo inteiro mais os 10 primeiros bytes de HMAC-SHA256(iv, cifra); devolve o SHA-256 do arquivo aberto e do cifrado |
| `Crypto::open_file(key, iv, mac: Buffer, source: &str, target: &str) -> Buffer` | abre o que `seal_file` fez; o destino só aparece se for autêntico |
| `Crypto::pqc_keygen() -> Buffer` | nova chave privada híbrida ML-KEM-768 + X25519 de 3649 bytes |
| `Crypto::pqc_public(private_key: Buffer) -> Buffer` | chave pública de 1216 bytes de uma chave privada híbrida |
| `Crypto::pqc_seal(public_key: Buffer, aad: Buffer, plain: Buffer) -> Buffer` | envelope híbrido pós-quântico, 1149 bytes maior que `plain` |
| `Crypto::pqc_open_into(private_key: Buffer, aad: Buffer, sealed: Buffer, output: Buffer) -> int` | abre um envelope e ajusta `output`; negativo quando não autentica |
| `Crypto::argon2id(password: Buffer, salt: Buffer, memory_kib: int, passes: int, lanes: int, length: int) -> Buffer` | hash de senha Argon2id |
| `Crypto::constant_time_equal(left: Buffer, right: Buffer) -> bool` | compara segredos sem revelar onde diferem |
| `Crypto::mldsa65_public(seed: Buffer) -> Buffer` | chave pública ML-DSA-65 de 1952 bytes a partir de uma semente de 32 bytes |
| `Crypto::mldsa65_sign(seed: Buffer, message: Buffer) -> Buffer` | assinatura ML-DSA-65 de 3309 bytes |
| `Crypto::mldsa65_verify(public_key: Buffer, message: Buffer, signature: Buffer) -> bool` | verifica uma assinatura ML-DSA-65 |
| `Binary::hex_encode(input: Buffer) -> Buffer` | Buffer próprio de hexadecimal minúsculo |
| `Binary::base64_encode(input: Buffer) -> Buffer` | Buffer próprio de Base64 canônico preenchido |
| `Binary::hex_decode_into(input: Buffer, output: Buffer) -> int` | quantidade de bytes decodificados ou status negativo |
| `Binary::base64_decode_into(input: Buffer, output: Buffer) -> int` | quantidade de bytes decodificados ou status negativo |
| `Binary::zlib_compress_into(input: Buffer, output: Buffer) -> int` | quantidade de bytes zlib portátil nível 1 ou status negativo |
| `Binary::zlib_decompress_into(input: Buffer, output: Buffer) -> int` | bytes zlib descompactados estritamente ou status negativo |
| `Binary::zlib_decompress_range_into(input: Buffer, offset: int, output: Buffer) -> int` | bytes descompactados a partir de `offset` (até o tamanho da saída); 0 depois do fim, então qualquer tamanho de resultado pode ser lido em partes |
| `Binary::gunzip_into(input: Buffer, output: Buffer) -> int` | bytes decodificados de gzip (RFC 1952) ou status negativo |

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
| 521 | `pbkdf2_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` bytes derivados |
| 522 | `aes_ctr(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho dos dados |
| 523 | `aes_cbc_encrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho com padding |
| 524 | `aes_cbc_decrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho do texto claro |
| 525 | `zlib_decompress_range(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes descompactados escritos a partir do offset |
| 526 | `hkdf_sha256_each(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes derivados de todos os itens |
| 527 | `aes_cbc_decrypt_each(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes de texto claro com os tamanhos |
| 528 | `x3dh_seal_each(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes dos registros com tamanho |
| 510 | `x25519(descriptor: int, length: int, output: int, capacity: int) -> int` | 32 bytes do segredo compartilhado |
| 511 | `aes_gcm_seal(descriptor: int, length: int, output: int, capacity: int) -> int` | comprimento dos dados + 16 bytes |
| 512 | `aes_gcm_open(descriptor: int, length: int, output: int, capacity: int) -> int` | comprimento dos dados − 16 bytes |
| 513 | `hkdf_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` bytes derivados |
| 514 | `xeddsa_sign(descriptor: int, length: int, output: int, capacity: int) -> int` | 64 bytes de assinatura |
| 515 | `xeddsa_verify(descriptor: int, length: int) -> int` | 1 válida, 0 inválida |
| 516 | `sha1(offset: int, length: int, output: int, capacity: int) -> int` | 20 bytes de digest |
| 517 | `aes_ige_encrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho dos dados |
| 518 | `aes_ige_decrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho dos dados |
| 519 | `mod_pow(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho do módulo |
| 520 | `gunzip(offset: int, length: int, output: int, capacity: int) -> int` | bytes descompactados |
| 521 | `pbkdf2_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` bytes derivados |
| 522 | `aes_ctr(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho dos dados |
| 523 | `aes_cbc_encrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho com padding |
| 524 | `aes_cbc_decrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho do texto claro |
| 525 | `zlib_decompress_range(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes descompactados escritos a partir do offset |
| 526 | `hkdf_sha256_each(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes derivados de todos os itens |
| 527 | `aes_cbc_decrypt_each(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes de texto claro com os tamanhos |
| 528 | `x3dh_seal_each(descriptor: int, length: int, output: int, capacity: int) -> int` | bytes dos registros com tamanho |
| 531 | `pqc_keygen(0, 0, output: int, capacity: int) -> int` | 3649 bytes da chave privada |
| 532 | `pqc_public(offset: int, length: int, output: int, capacity: int) -> int` | 1216 bytes da chave pública |
| 533 | `pqc_seal(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho dos dados + 1149 bytes |
| 534 | `pqc_open(descriptor: int, length: int, output: int, capacity: int) -> int` | tamanho do texto aberto |
| 535 | `argon2id(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` bytes derivados |
| 536 | `constant_time_equal(descriptor: int, length: int) -> int` | 1 igual, 0 diferente |
| 537 | `mldsa65_public(offset: int, length: int, output: int, capacity: int) -> int` | 1952 bytes da chave pública |
| 538 | `mldsa65_sign(descriptor: int, length: int, output: int, capacity: int) -> int` | 3309 bytes da assinatura |
| 539 | `mldsa65_verify(descriptor: int, length: int) -> int` | 1 válida, 0 inválida |

Exceto para geração aleatória, HMAC e as operações com descritor 510–515, 517–519 e 521–522, os argumentos descrevem o intervalo de bytes de entrada (offset, length) e o intervalo de saída (output, capacity). O retorno é o número real de bytes gravados ou um código negativo. Pode ser zero para uma carga decodificada vazia. Os intervalos de entrada e saída são verificados antes do uso; a saída é calculada separadamente primeiro, garantindo segurança mesmo com sobreposição entre entrada e saída. Apenas o número de bytes devolvido é gravado; os bytes seguintes permanecem inalterados.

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

## Acordo de chaves, derivação, AEAD e assinaturas

As operações 510–515, 517–519 e 521–522 recebem um descritor de pares `(offset, length)` em i64 little-endian, na ordem listada abaixo; `length` deve ser exatamente 16 bytes por par. Todo intervalo é verificado contra o banco antes do uso.

| Op | Pares do descritor | Regras |
| --- | --- | --- |
| 510 `x25519` | escalar (32), ponto (32) | X25519 da RFC 7748; o escalar é "clamped". Passe o ponto base (`9` seguido de 31 bytes zero) para derivar a chave pública. |
| 511 `aes_gcm_seal` | chave (16 ou 32), nonce (12), aad, texto claro | AES-128/256-GCM; a saída é o texto cifrado seguido da etiqueta de 16 bytes. |
| 512 `aes_gcm_open` | chave (16 ou 32), nonce (12), aad, selado | Retorna -3 e não altera a saída quando a etiqueta não autentica. |
| 513 `hkdf_sha256` | salt, ikm, info | Extract-and-expand da RFC 5869; preenche todo o intervalo de saída (1..8160 bytes). |
| 514 `xeddsa_sign` | chave privada (32), mensagem | XEdDSA sobre uma chave privada Curve25519 (Montgomery), com 64 bytes aleatórios novos por assinatura. |
| 515 `xeddsa_verify` | chave pública (32), mensagem, assinatura (64) | Retorna 1 ou 0; chaves ou assinaturas malformadas retornam 0. Como na libsignal, o bit mais alto do último byte da assinatura carrega o bit de sinal Edwards da chave, então assinaturas de clientes Signal e WhatsApp são verificadas. |
| 517/518 `aes_ige_encrypt`/`aes_ige_decrypt` | key (32), iv (32), data | AES-256 em modo IGE, como no MTProto do Telegram. `data` precisa ter blocos inteiros de 16 bytes; nenhum padding é adicionado. |
| 519 `mod_pow` | base, exponent, modulus | Inteiros sem sinal big-endian; o módulo precisa ser ímpar (RSA, Diffie-Hellman) e ter até 1024 bytes. O resultado é preenchido à esquerda até o tamanho do módulo. |
| 521 `pbkdf2_sha256` | password, salt, iterations (4 bytes, big-endian) | De 1 a 10.000.000 iterações; preenche todo o intervalo de saída (1..1024 bytes). |
| 522 `aes_ctr` | key (32), iv (16), data | AES-256 em modo CTR com contador big-endian de 128 bits começando em `iv`. Qualquer tamanho de dados; a mesma chamada cifra e decifra. |
| 523 / 524 `aes_cbc_encrypt` / `aes_cbc_decrypt` | key (32), iv (16), data | AES-256-CBC com padding PKCS#7 (mensagens Signal, mídia do WhatsApp). Decifrar exige blocos inteiros de 16 bytes e padding válido; o intervalo de saída pode ser o próprio intervalo dos dados. |
| 525 `zlib_decompress_range` | dados zlib, offset (8 bytes, little-endian) | Descompacta e guarda só a saída a partir de `offset`, até a capacidade da saída; 0 depois do fim. Lê em partes um resultado maior que o pool de Buffer de 31 MiB: `Binary::zlib_decompress_range_into(input, offset, output)`. |
| 526 `hkdf_sha256_each` | salt, itens, info, tamanho do item (8 bytes, little-endian) | HKDF-SHA256 de cada item; o intervalo de saída é dividido igualmente entre eles. |
| 527 `aes_cbc_decrypt_each` | chave (32), registros | AES-256-CBC com padding PKCS#7 por registro: tamanho de 4 bytes little-endian, iv, dados. A saída usa o mesmo formato; tamanho 0 marca um registro que não abre. |
| 528 `x3dh_seal_each` | chave de identidade privada (32), peers, texto | por peer: chave de identidade, prekey assinada, assinatura (64), prekey de uso único e um byte que diz se ela existe; a saída é tamanho de 4 bytes little-endian, chave efêmera pública, root key, chave privada do ratchet, próxima chave da cadeia e a SignalMessage |
| 529 `seal_file`, 530 `open_file` | chave (32), IV (16), chave do MAC, caminho de origem, caminho de destino | 64 bytes (SHA-256 aberto e cifrado) ou 32 bytes (SHA-256 aberto) |
| 533 `pqc_seal` | chave pública (1216), aad, texto | Os segredos ML-KEM-768 (FIPS 203) e X25519 efêmero são combinados com HKDF-SHA256 sobre um resumo SHA-256 do cabeçalho e da chave do destinatário. AES-256-GCM autentica esse resumo e `aad`. Formato: versão 1, texto cifrado ML-KEM (1088), chave pública X25519 (32), nonce (12), texto cifrado e tag. |
| 534 `pqc_open` | chave privada (3649), aad, envelope | Retorna -3 quando o envelope não autentica. A chave privada é versão 1, segredo ML-KEM (2400), segredo X25519 (32) e a chave pública. |
| 535 `argon2id` | senha, sal (8..1024), parâmetros (três i64 little-endian: memória KiB, passagens, faixas) | Argon2id v1.3. Memória 8..1048576 KiB, 1..64 passagens, 1..16 faixas, saída 16..1024 bytes. |
| 536 `constant_time_equal` | esquerda, direita | Comparação em tempo constante para entradas do mesmo tamanho. |
| 538 `mldsa65_sign` | semente (32), mensagem | ML-DSA-65 (FIPS 204). A semente é o segredo raiz. |
| 539 `mldsa65_verify` | chave pública (1952), mensagem, assinatura (3309) | Retorna 1 ou 0. |

SHA-1 e AES-IGE existem para protocolos que os exigem, como o MTProto; não os escolha para projetos novos. `mod_pow` não é de tempo constante: use-o só com valores públicos ou expoentes de protocolo gerados para uma sessão.

XEdDSA permite que uma mesma chave de identidade X25519 faça acordo de chaves e assine (a construção "XEdDSA" do Signal), então `xeddsa_verify` recebe a mesma chave pública Montgomery de 32 bytes devolvida por `x25519_public`. Nunca reutilize um nonce AES-GCM com a mesma chave; derive nonces por mensagem a partir de um contador ou use 12 bytes aleatórios novos.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    alice = Crypto::random(32)
    bob = Crypto::random(32)
    alice_pub = Crypto::x25519_public(alice)
    bob_pub = Crypto::x25519_public(bob)
    s1 = Crypto::x25519_shared(alice,bob_pub)
    s2 = Crypto::x25519_shared(bob,alice_pub)
    println(Binary::hex_encode(s1).to_string() == Binary::hex_encode(s2).to_string())

    key = Crypto::hkdf_sha256(Buffer::alloc(32),s1,Buffer::from("demo"),32)
    nonce = Buffer::alloc(12)
    sealed = Crypto::aes_gcm_seal(key,nonce,Buffer::alloc(0),Buffer::from("hello"))
    opened = Crypto::aes_gcm_open(key,nonce,Buffer::alloc(0),sealed)
    println(opened.to_string())

    msg = Buffer::from("signed")
    sig = Crypto::xeddsa_sign(alice,msg)
    println(Crypto::xeddsa_verify(alice_pub,msg,sig))
}
```

Arquivo executável: [data_curve_aead.mika](../../examples/native/data_curve_aead.mika). Compilado pelo backend nativo AOT padrão; execute com `mikasa run --services examples/native/data_curve_aead.mika`, que inicia o intermediário de serviços. Imprime `true`, `hello` e `true`.

## Codificação e compactação

**hex_encode** grava números hexadecimais ASCII minúsculos; **hex_decode** aceita dígitos hexadecimais maiúsculos ou minúsculos, exige comprimento de entrada par e rejeita separadores, prefixos e espaços em branco. **base64_encode** grava Base64 ASCII padrão com preenchimento, usando o alfabeto RFC 4648 A-Z, a-z, 0-9, + e /. **base64_decode** aceita apenas a forma canônica com preenchimento: comprimento múltiplo de quatro, alfabeto válido, preenchimento final quando necessário e bits não utilizados dos últimos sextetos iguais a zero. Rejeita variantes seguras para URL, espaços em branco e preenchimento não canônico.

**zlib_compress** grava um único fluxo DEFLATE encapsulado em zlib (não gzip, ZIP nem DEFLATE puro). A compactação utiliza nível 1; a saída compactada pode exceder o tamanho da entrada e não precisa coincidir byte por byte com outro codificador. **zlib_decompress** impõe a capacidade do destino antes de gravar e verifica todo o quadro; rejeita dados truncados, malformados ou seguidos de bytes excedentes. A área direta e a extensão gerenciada ativa limitam os intervalos codificados e decodificados, e o chamador precisa informar uma capacidade real de saída mesmo para dados altamente compactáveis. A API não possui estado de fluxo incremental nem nível de compactação configurável.

## Erros

| Retorno ou condição | Significado |
| --- | --- |
| >= 0 | Número real de bytes gravados |
| -1 | Falha do provedor de aleatoriedade segura; destino zerado |
| -3 | Codificação inválida, comprimento de descritor ou tamanho de chave/nonce inválido, falha de autenticação AES-GCM ou dados zlib inválidos |
| -6 | Capacidade de destino insuficiente, inclusive expansão zlib além do limite |
| Erro/interrupção de execução | Deslocamento ou comprimento negativo, estouro, intervalo fora do banco, operação ABI inválida |

Exceto pelo zeramento explícito na falha de aleatoriedade segura, códigos de retorno negativos deixam o destino inalterado. Sempre verifique o retorno antes de reutilizá-lo como comprimento. Os argumentos não usados do gateway de aleatoriedade segura são reservados e devem ser zero. O gateway possui efeitos conservadores (io, net, fs, env, process), inclusive para hashes e codecs; funções Pure e execuções protegidas não podem invocá-lo.

## Exemplo: Crypto e Binary com Buffer

Calcule SHA-256 de `abc`, codifique o digest como texto hexadecimal e faça round-trip Base64 com métodos de classe e alocação gerenciada. Sem posições arbitrárias do banco.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    text = Binary::hex_encode(digest)
    println(text.to_string())
    encoded = Binary::base64_encode(input)
    decoded = Buffer::alloc(input.length())
    n = Binary::base64_decode_into(encoded,decoded)
    if n >= 0 {
        decoded.truncate(n)
        println(decoded.to_string() == input.to_string())
    }
    decoded.free()
    encoded.free()
    text.free()
    digest.free()
    input.free()
}
```

Arquivo executável: [data_buffer_roundtrip.mika](../../examples/native/data_buffer_roundtrip.mika). Imprime o digest SHA-256 hexadecimal conhecido de 64 caracteres e `true` ao restaurar os bytes.

## Backends e limites

Disponível na VM Astra, na VM com ownership verificado, no JIT Cranelift (recurso jit) e no PE/ELF nativo com intermediário via `astra native-services`. O AOT emite código de máquina real e utiliza o intermediário do serviço compartilhado nessas operações; um executável dependente do serviço não é autônomo. O runtime não oferece acesso a ponteiros arbitrários, API de armazenamento arbitrário de chaves, cifras além de AES-GCM, KDF de senhas, objeto de hash incremental ou transpilação para Rust como alternativa. Execute programas locais confiáveis; o gateway geral de serviços não é uma sandbox.

Veja também [banco binário e descritores](native_services_buffer.md).

## Helpers procedurais com Buffer (compatibilidade)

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
- `x25519_public_buffer(private_key: Buffer) -> Buffer`
- `x25519_shared_buffer(private_key: Buffer, public_key: Buffer) -> Buffer`
- `hkdf_sha256_buffer(salt: Buffer, ikm: Buffer, info: Buffer, length: int) -> Buffer`
- `aes_gcm_seal_buffer(key: Buffer, nonce: Buffer, aad: Buffer, plain: Buffer) -> Buffer`
- `aes_gcm_open_buffer(key: Buffer, nonce: Buffer, aad: Buffer, sealed: Buffer) -> Buffer`
- `xeddsa_sign_buffer(private_key: Buffer, message: Buffer) -> Buffer`
- `xeddsa_verify_buffer(public_key: Buffer, message: Buffer, signature: Buffer) -> bool`
- `sha1_buffer(data: Buffer) -> Buffer`
- `aes_ige_encrypt_buffer(key: Buffer, iv: Buffer, plain: Buffer) -> Buffer`
- `aes_ige_decrypt_buffer(key: Buffer, iv: Buffer, sealed: Buffer) -> Buffer`
- `mod_pow_buffer(base: Buffer, exponent: Buffer, modulus: Buffer) -> Buffer`
- `gunzip_into(input: Buffer, output: Buffer) -> int`
- `pbkdf2_sha256_buffer(password: Buffer, salt: Buffer, iterations: int, length: int) -> Buffer`
- `hkdf_sha256_each_buffer(salt: Buffer, items: Buffer, size: int, info: Buffer, length: int) -> Buffer`
- `aes_cbc_decrypt_each_buffer(key: Buffer, records: Buffer) -> Buffer`
- `x3dh_seal_each_buffer(identity: Buffer, peers: Buffer, plain: Buffer) -> Buffer`
- `aes_ctr_buffer(key: Buffer, iv: Buffer, data: Buffer) -> Buffer`

```mika
import { Buffer } from @buffer
import { sha256_buffer, hex_buffer } from @data
func main() {
    data = Buffer::from("abc")
    digest = sha256_buffer(data)
    hex = hex_buffer(digest)
    println(hex.to_string())
    hex.free()
    digest.free()
    data.free()
}
```
