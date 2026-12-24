# Serviços nativos compartilhados

As bibliotecas de serviços compartilham uma implementação nativa entre o interpretador Astra, o JIT Cranelift e código de máquina x86-64 compilado Ahead-of-Time (AOT). Não convertem Mikasa em Rust nem substituem execução nativa pelo interpretador.

## Execução

```sh
astra run examples/native/service_composition.mika
astra run --owned examples/native/service_composition.mika
astra jit examples/native/service_composition.mika
astra native-services examples/native/service_composition.mika
```

O JIT requer a ferramenta compilada com a feature jit. O último comando verifica o código, emite e executa um PE real (Windows) ou ELF real (Linux), com um processo de runtime nativo acompanhante. Programas que não usam os serviços continuam com o modo AOT independente existente. Imagens AOT que usam serviços precisam do runtime acompanhante; não são executáveis independentes. O runtime possui os recursos do SO, não interpreta a linguagem do programa. Nesse modo o stdin é reservado ao canal privado do runtime.

Execute apenas programas confiáveis. Esses serviços têm acesso intencional à rede, arquivos e processos do host, com limites de recursos; não são um sandbox. O modo de execução protegido não concede essas operações. O banco de bytes é privado por execução e os handles são verificados na biblioteca proprietária. A API atualmente não oferece estado de serviços compartilhado entre workers nativos nem ponteiros arbitrários. As capacidades estáticas são conservadoras.

## Banco binário e resultados

O banco contém 1.048.576 bytes. Offsets e comprimentos são bytes, não caracteres Unicode. Todo acesso físico ao banco é verificado; a API não expõe ponteiros ou descritores do SO. Texto usa UTF-8. As funções retornam inteiros: tamanhos, status ou handles positivos da biblioteca, com valores negativos para falhas previstas. Chamadas inválidas do ABI podem causar erro de execução. Cada biblioteca documenta seus códigos. Verifique o handle ou comprimento antes de usá-lo. A capacidade de saída é explícita, sem NUL final.

Use native_buffer para ler e escrever bytes, preencher e copiar intervalos, escrever texto UTF-8 e codificar/decodificar campos i64 little-endian de descritores. Não sobreponha descritores ativos de entrada/saída salvo quando a referência permitir. Handles de bibliotecas diferentes não são intercambiáveis e devem ser fechados.

## Bibliotecas

| Módulo | APIs |
| --- | --- |
| `native_buffer` | banco binário verificado, UTF-8 e descritores |
| `native_net` | TCP cliente e servidor, accept, leitura/escrita parcial, shutdown, UDP bind/connect, datagramas, DNS, IPv4/IPv6, opções |
| `native_io` | handles de arquivo, leitura/escrita/seek, metadados, diretórios, ambiente isolado, processos explícitos com captura de saída |
| `native_mqtt` | conexão MQTT, assinatura, remoção de assinatura, publicação, polling, QoS e TLS |
| `native_quic` | endpoints QUIC cliente/servidor, TLS validado, conexão, streams bidi/uni, datagramas |
| `native_data` | SHA-256/SHA-512, HMAC-SHA256, CSPRNG, hex, base64 e zlib limitado |
| `native_tls` | configuração cliente/servidor TLS, certificados validados, streams TLS, ALPN e parâmetros negociados |
| `native_system` | relógio Unix, monotônico por execução, sleep, PID, paralelismo e caminhos do host |

TCP/UDP e I/O usam APIs do sistema operacional; MQTT usa uma implementação real do protocolo e QUIC uma biblioteca de QUIC com TLS. Nenhuma criptografia ou transporte é simulado. Consulte os ABIs detalhados no repositório: [TCP/UDP](../native_services_net.md), [I/O](../native_services_io.md), [MQTT](../native_services_mqtt.md), [QUIC](../native_services_quic.md), [TLS](../native_services_tls.md), [sistema](../native_services_system.md).

## Exemplo: hash de bytes

```mika
import { buffer_write_text, buffer_get } from native_buffer
import { sha256, hex_encode } from native_data

func main() {
    count = buffer_write_text(0,"abc")
    digest = sha256(0,count,64,32)
    if digest == 32 {
        written = hex_encode(64,digest,128,64)
        println(written)
        println(buffer_get(128))
    }
}
```

São 64 caracteres hexadecimais; o primeiro byte é 98 ('b').

## Representação de dados

`sha256` e `sha512` escrevem digests binários de 32 e 64 bytes. `hmac_sha256` recebe um descritor de 32 bytes com quatro campos signed i64 little-endian: offset da chave, comprimento da chave, offset da mensagem e comprimento da mensagem.

Os codecs hex/base64 usam hexadecimal minúsculo e base64 RFC 4648 canônica com padding. A decodificação rejeita dados inválidos, padding não canônico e caracteres inválidos. A descompressão zlib respeita a capacidade da saída e verifica o frame inteiro. `secure_random` usa um provedor criptográfico do SO; não é geração pseudoaleatória reproduzível para testes.

São APIs de serviços compartilhados, não uma declaração de paridade completa com a linguagem/traits de Rust ou tipos genéricos arbitrários. As APIs freestanding nativas e hospedadas/protegidas existentes permanecem distintas. Consulte o [guia de streams nativos](astra-native-streams.md) para o ABI standalone original.
