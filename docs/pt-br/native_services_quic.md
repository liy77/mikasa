# Rede QUIC (@quic)

**API recomendada:** [Classes QUIC](native-quic-classes.md), com instâncias independentes e Buffers gerenciados.

[English](../en/native_services_quic.md)

O módulo `@quic` implementa QUIC v1 real sobre UDP usando Quinn e Rustls TLS 1.3. Oferece conexões criptografadas, fluxos independentes de bytes confiáveis e ordenados (bidirecionais e unidirecionais) e datagramas QUIC sem garantia de entrega. Não é UDP bruto, túnel TCP ou HTTP/3. Importe funções de `@quic` (alias `quic`) e use `@buffer` para dados binários e descritores.

## Backends

| Backend | Execução |
| --- | --- |
| Astra VM e VM com ownership | Implementação nativa compartilhada, sem transpilação para Rust. |
| Astra JIT | Mesma implementação; exige Astra compilado com a feature `jit`. |
| Astra AOT hospedado | Código de máquina x86-64 verificado em processo PE/ELF real, com runtime intermediário via `astra native-services`. |
| AOT independente | QUIC exige o runtime intermediário; o modo independente `astra native` não executa esses serviços. |

O AOT hospedado suporta Windows x64 e Linux x86-64. No Windows, `--wsl` executa um ELF, mas os sockets pertencem ao runtime no Windows. Execute apenas programas confiáveis: os serviços acessam a rede do host, não a sandbox protegida. Duas threads Tokio processam os pacotes; as chamadas de serviço são síncronas e limitadas por timeout, e workers nativos não compartilham o estado do serviço. Veja [serviços nativos compartilhados](native-services.md) e [sockets TCP/UDP](native_services_net.md).

## Primeiro exemplo: criar um endpoint cliente

Este programa completo vincula um cliente a uma porta efêmera de loopback, configura ALPN com as raízes WebPKI incorporadas e fecha o endpoint. Ainda não conecta nem realiza o handshake TLS.

```mika
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { quic_client, quic_local_addr, quic_endpoint_close } from @quic

func main() {
    bind_len = buffer_write_text(0,"127.0.0.1:0")
    alpn_len = buffer_write_text(32,"mika-quic/1")
    buffer_write_i64(64,0)
    buffer_write_i64(72,bind_len)
    buffer_write_i64(80,0)
    buffer_write_i64(88,0)
    buffer_write_i64(96,32)
    buffer_write_i64(104,alpn_len)
    endpoint = quic_client(64)
    println(endpoint > 0)
    n = quic_local_addr(endpoint,128,64)
    println(n > 0)
    println(buffer_get(128))
    println(quic_endpoint_close(endpoint,0,0,0) == 0)
}
```

Saída esperada: `true`, `true`, `49` (ASCII do primeiro byte do endereço IPv4), `true`. Para uma conexão validada e troca de dados, use o [exemplo de loopback testado](../../examples/native/service_quic_loopback.mika).

## Banco binário e descritores

Todos os parâmetros e retornos são `int` (64 bits com sinal). O banco binário privado tem 1.048.576 bytes e todos os acessos têm limites verificados. Offsets e comprimentos representam bytes, não índices de caracteres Unicode. `buffer_write_text(offset,value)` grava UTF-8 e retorna o comprimento em bytes; `buffer_set(offset,value)` grava um byte; `buffer_write_i64(offset,value)` grava uma palavra de oito bytes em little-endian. Mantenha descritores, dados de entrada e buffers de saída separados.

Endereços são strings UTF-8 numéricas, como `127.0.0.1:4433` ou `[::1]:4433`. No bind, a porta 0 solicita uma porta efêmera (consulte-a com `quic_local_addr`). O nome TLS no descritor de conexão é independente do endereço numérico. ALPN, DER, payloads e motivos de fechamento são dados binários. Os endereços de saída não têm NUL final.

Cada descritor consiste em palavras i64 little-endian consecutivas; os offsets da tabela são relativos ao início do descritor, que pode estar desalinhado.

### Descritor do cliente (48 bytes)

Passe o offset inicial no banco para `quic_client`.

| Offset relativo em bytes | Campo |
| ---: | --- |
| 0 | offset do endereço de bind |
| 8 | comprimento do endereço de bind |
| 16 | offset da lista de raízes confiáveis |
| 24 | comprimento da lista de raízes (0 seleciona as raízes WebPKI incorporadas) |
| 32 | offset do identificador ALPN |
| 40 | comprimento do ALPN (1–255 bytes) |

### Descritor do servidor (64 bytes)

Passe o offset inicial no banco para `quic_server`.

| Offset relativo em bytes | Campo |
| ---: | --- |
| 0 | offset do endereço de bind |
| 8 | comprimento do endereço de bind |
| 16 | offset da lista da cadeia de certificados |
| 24 | comprimento da lista da cadeia |
| 32 | offset da chave privada DER |
| 40 | comprimento da chave privada DER |
| 48 | offset do identificador ALPN |
| 56 | comprimento do ALPN (1–255 bytes) |

### Descritor de conexão (32 bytes)

Passe seu offset inicial no banco como segundo parâmetro de `quic_connect`.

| Offset relativo em bytes | Campo |
| ---: | --- |
| 0 | offset do endereço numérico remoto |
| 8 | comprimento do endereço remoto |
| 16 | offset do nome TLS do servidor |
| 24 | comprimento do nome TLS (1–253 bytes UTF-8) |

### TLS, certificados e ALPN

As listas de certificados contêm um ou mais registros, cada um com **comprimento DER de quatro bytes sem sinal em little-endian, seguido exatamente por essa quantidade de bytes DER**. Não há contador, separador, cabeçalho PEM, preenchimento ou NUL final. Máximo de 16 certificados e 1 MiB por lista. Para um certificado de N bytes, escreva o comprimento de quatro bytes no início da lista e o DER em offset+4; o comprimento da lista é N+4. Não use `buffer_write_i64` para esse cabeçalho de quatro bytes, pois ele pode sobrescrever os primeiros bytes do certificado.

A cadeia do servidor começa pelo certificado final, seguido dos intermediários opcionais; a chave privada é DER PKCS#8, SEC1 ou PKCS#1 aceita pelo Rustls (1–65.536 bytes). Uma lista de raízes do cliente não vazia substitui o repositório incorporado; uma lista vazia seleciona as raízes WebPKI públicas, não desativa a verificação. O cliente valida cadeia, validade e nome TLS do servidor. Ambos os lados devem negociar o mesmo identificador ALPN de 1 a 255 bytes. Apenas TLS 1.3, sem texto puro, opção de ignorar certificados ou 0-RTT. Há autenticação do servidor, mas não há certificados de cliente nem TLS mútuo nesta API. Use o certificado da CA privada como raiz confiável; nunca use a chave privada publicada para testes em produção.

## Referência completa da API

Todas as assinaturas abaixo recebem e retornam int. Op é o opcode `native_service` subjacente, não um parâmetro do wrapper; argumentos ABI não usados são zero. O parâmetro descriptor ou reason é um offset no banco. O handle deve ter o tipo adequado: endpoint, conexão ou stream. O timeout é de 1 a 60.000 ms.

| Op | Função | Retorno em caso de sucesso e finalidade |
| ---: | --- | --- |
| 400 | `quic_server(descriptor)` | handle positivo de endpoint servidor; bind com certificado/chave |
| 401 | `quic_client(descriptor)` | handle positivo de endpoint cliente; bind com configuração de confiança |
| 402 | `quic_local_addr(handle, offset, capacity)` | bytes escritos; endereço local do endpoint |
| 403 | `quic_connect(endpoint, descriptor, timeout_ms)` | handle positivo de conexão após TLS validado |
| 404 | `quic_accept(endpoint, timeout_ms)` | handle positivo de conexão após aceitar e concluir TLS |
| 405 | `quic_remote_addr(handle, offset, capacity)` | bytes escritos; endereço remoto da conexão |
| 406 | `quic_endpoint_close(handle, error_code, reason, length)` | 0; fecha o endpoint e invalida descendentes |
| 407 | `quic_connection_close(handle, error_code, reason, length)` | 0; fecha a conexão e invalida seus streams |
| 410 | `quic_open_bidi(handle, timeout_ms)` | handle positivo de stream bidirecional de uma conexão |
| 411 | `quic_accept_bidi(handle, timeout_ms)` | handle positivo de stream bidirecional recebido |
| 412 | `quic_open_uni(handle, timeout_ms)` | handle positivo de stream somente para envio |
| 413 | `quic_accept_uni(handle, timeout_ms)` | handle positivo de stream somente para recepção |
| 414 | `quic_write(handle, offset, length, timeout_ms)` | bytes aceitos, valor positivo; pode ser parcial |
| 415 | `quic_read(handle, offset, capacity, timeout_ms)` | bytes lidos; 0 = fim do stream |
| 416 | `quic_finish(handle)` | 0; finaliza o envio normalmente (FIN) |
| 417 | `quic_reset(handle, error_code)` | 0; aborta a metade de envio |
| 418 | `quic_stop(handle, error_code)` | 0; interrompe a metade de recepção |
| 419 | `quic_stream_close(handle)` | 0; libera o handle e aborta metades ainda abertas |
| 420 | `quic_datagram_send(handle, offset, length, timeout_ms)` | bytes enfileirados; datagrama sem garantia de entrega na conexão |
| 421 | `quic_datagram_read(handle, offset, capacity, timeout_ms)` | bytes lidos; 0 pode ser um datagrama vazio |
| 422 | `quic_datagram_max(handle)` | máximo de bytes do payload do datagrama; 0 = indisponível |

## Fluxos de cliente e servidor

**Cliente:** grave o descritor do cliente → `quic_client` → grave o descritor de conexão → `quic_connect` → abra/aceite streams ou troque datagramas. Só o handshake TLS concluído e validado retorna um handle de conexão.

**Servidor:** carregue a cadeia/chave → grave o descritor do servidor → `quic_server` → consulte o endereço de bind se necessário → `quic_accept` → abra/aceite streams ou troque datagramas. Um servidor pode aceitar múltiplas conexões. Use processos separados para cliente/servidor locais, evitando bloquear os dois lados em uma única instância síncrona de serviço.

**Streams bidirecionais:** quem abre chama `quic_open_bidi` e o outro lado chama `quic_accept_bidi`. O stream aberto só fica visível ao outro lado depois de enviar dados ou FIN. Repita escritas parciais até todos os bytes serem aceitos; repita leituras até montar a mensagem da aplicação ou encontrar EOF (0). Streams QUIC preservam a ordem dos bytes, não os limites de mensagens; defina seu enquadramento quando necessário.

**Streams unidirecionais:** quem abre chama `quic_open_uni` e só pode escrever/finalizar/abortar. Quem recebe chama `quic_accept_uni` e só pode ler/interromper. Uma resposta precisa de outro stream ou de um bidirecional.

Chame `quic_finish` após a última escrita para sinalizar FIN. Isso fecha a metade de envio, não a de recepção. `quic_reset` aborta o envio; `quic_stop` solicita ao lado remoto que pare de enviar. `quic_stream_close` libera o handle e aborta as metades inacabadas. Leituras/escritas exigem intervalos não vazios. Aceitação da escrita não prova que a aplicação remota recebeu os dados.

**Datagramas:** consulte `quic_datagram_max`, envie payload de até esse limite e receba um datagrama de cada vez. Não há garantia de entrega nem de ordem. Um datagrama vazio é válido (0 na recepção não é EOF). Buffer de recepção pequeno demais é rejeitado sem truncamento; um datagrama pendente fica retido internamente.

**Encerramento:** libere streams concluídos, feche a conexão com `quic_connection_close(connection,0,0,0)` e depois seu endpoint com `quic_endpoint_close(endpoint,0,0,0)`. Códigos de erro da aplicação são varints QUIC de 0..2^62−1; motivos têm até 1024 bytes. Fechar o pai invalida descendentes. O fechamento explícito do endpoint aguarda até dois segundos por uma tentativa de notificação, sem garantia de entrega. Destruir o estado da execução fecha endpoints e interrompe o runtime.

## Erros e limites

Erros QUIC (argumentos ou handles inválidos, falha de validação TLS, timeout e falhas de stream/rede) são erros de serviço explícitos. Propagam-se como falha de execução no gateway atual da VM/JIT/AOT: **não existe código de erro QUIC negativo de retorno nem status de timeout capturável pelo wrapper**. Zero em caso de sucesso só é significativo onde indicado acima. Leituras/escritas individuais de stream podem ser canceladas com segurança no nível do serviço, mas o gateway reporta seus erros em vez de permitir nova tentativa dentro do programa. Buffers pequenos nunca são truncados silenciosamente.

| Diagnóstico | O que verificar |
| --- | --- |
| QUIC byte-bank range / buffer too small | Offsets, comprimentos, descritores e capacidade de saída |
| QUIC connect/TLS verification | Endereço remoto, nome TLS, CA confiável, datas de validade, ALPN |
| QUIC timeout | Servidor/UDP acessível e o outro lado realmente enviando dados/FIN |
| QUIC invalid handle | Tipo correto de handle e ainda não fechado |
| QUIC stream has no writable/readable half | Direção e se finish/reset/stop já fechou a metade |
| Datagrama indisponível/grande demais | Consulte `quic_datagram_max` ou use um stream |

Cada instância de serviço suporta 32 endpoints, 256 conexões e 1024 handles ativos no total. IDs são positivos e não reciclados. O transporte anuncia limites de 64 streams bidirecionais e 64 unidirecionais recebidos por conexão; janela de recepção de 256 KiB por stream, janelas de recepção/envio de 1 MiB por conexão e filas de datagramas de 64 KiB. Handshakes e buffers pendentes do servidor são limitados.

## Execute o exemplo de loopback testado

O [cliente QUIC completo em Mikasa](../../examples/native/service_quic_loopback.mika) troca os bytes binários exatos `[0,255,1,0,128,32,9,10,13,0,42]` e imprime dez linhas true em caso de sucesso.

1. Crie um diretório de trabalho temporário novo e copie o [certificado da CA somente de teste](../../crates/astra-vm/tests/fixtures/quic/ca.der) como `ca.der`. Não instale essa CA no repositório de confiança do sistema.
2. Compile o servidor de teste com `cargo test --locked -p astra-vm --test native_quic_service --no-run`. Em outro terminal, configure a variável de ambiente `MIKASA_QUIC_ADDRESS_FILE` com o caminho absoluto de `peer.addr` no diretório temporário. A partir do repositório rode `cargo test --locked -p astra-vm --test native_quic_service -- --ignored --exact mikasa_quic_echo_peer`. Ele vincula 127.0.0.1 a uma porta efêmera, grava o endereço numérico no arquivo e espera 60 segundos pelo cliente. Aguarde até o arquivo não estar vazio.
3. A partir desse diretório temporário, use o caminho do código-fonte no repositório e Astra no PATH. Escolha um comando:

```sh
astra run /path/to/repo/examples/native/service_quic_loopback.mika
astra run --owned /path/to/repo/examples/native/service_quic_loopback.mika
astra jit /path/to/repo/examples/native/service_quic_loopback.mika
astra native-services /path/to/repo/examples/native/service_quic_loopback.mika
```

Inicie um novo servidor de teste e arquivo de endereço a cada backend. O teste exige que o cliente finalize o envio, leia o eco, libere o stream e feche a conexão/endpoint. Nenhuma rede externa ou credencial é necessária. Os testes Rust separados cobrem streams bidirecionais e unidirecionais, datagramas, entradas inválidas, handles fechados, timeouts, rejeição de CA desconhecida, nome TLS incorreto e ALPN incompatível.

Não implementados aqui: HTTP/3, WebTransport, resolução DNS, descoberta, TLS mútuo ou APIs assíncronas de tarefas de propósito geral.

## API de alto nível

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

- `quic_client_on(address: &str, alpn: &str, roots: Buffer) -> int`
- `quic_connect_to(endpoint: int, address: &str, name: &str, timeout_ms: int) -> int`
- `quic_local_into(handle: int, data: Buffer) -> int`
- `quic_read_into(handle: int, data: Buffer, timeout_ms: int) -> int`
- `quic_write_from(handle: int, data: Buffer, timeout_ms: int) -> int`
