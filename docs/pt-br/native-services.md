# Serviços nativos compartilhados

[English](../en/native-services.md)

As bibliotecas de serviços compartilham uma implementação nativa entre o interpretador Astra, o JIT Cranelift e código de máquina x86-64 compilado Ahead-of-Time (AOT). Não convertem Mikasa em Rust nem substituem execução nativa pelo interpretador.

Os imports reservados de bibliotecas Mikasa usam `@`: `@std`, `@quic`, `@mqtt`, `@tcp`, `@udp`, `@io`, `@http`, `@buffer`, `@data`, `@system`, `@tls`, `@net` e os demais módulos nomeados (por exemplo `@time`, `@sync`, `@atomic`). Nomes sem `@`, como `from fs` ou `from mika`, são erros de compilação; `@http_legacy` e `@net_legacy` selecionam as APIs antigas `http` e `net`. `@std` é a biblioteca Mikasa (`mika`/`cstd`), não o `std` do Rust. `dbg` e derives fazem parte da sintaxe, sem import; os módulos de arquivo continuam usando caminhos explícitos.

## Execução

```sh
astra run examples/native/data_buffer_roundtrip.mika
astra run --owned examples/native/data_buffer_roundtrip.mika
astra jit examples/native/data_buffer_roundtrip.mika
astra native-services examples/native/data_buffer_roundtrip.mika
```

O JIT requer a ferramenta compilada com a feature jit. O último comando verifica o código, emite e executa um PE real (Windows) ou ELF real (Linux), com um processo de runtime nativo acompanhante. Programas que não usam os serviços continuam com o modo AOT independente existente. Imagens AOT que usam serviços precisam do runtime acompanhante; não são executáveis independentes. O runtime possui os recursos do SO, não interpreta a linguagem do programa. Nesse modo o stdin do executável filho é reservado ao canal privado do runtime; stdin_read acessa o stdin real do host.

Execute apenas programas confiáveis. Esses serviços têm acesso intencional à rede, arquivos e processos do host, com limites de recursos; não são um sandbox. O modo de execução protegido não concede essas operações. O banco de bytes é privado por execução e os handles são verificados na biblioteca proprietária. A API atualmente não oferece estado de serviços compartilhado entre workers nativos nem ponteiros arbitrários. As capacidades estáticas são conservadoras.

A opção --wsl executa o ELF em WSL, mas o broker continua no host Windows; os caminhos, PID e ambiente pertencem ao host do broker. O limite --timeout-seconds (padrão 120) protege a execução do filho, não o tempo de compilação; use `mikasa run --services --timeout-seconds 0 main.mika` para um serviço residente sem prazo externo; operações de processo têm limite direto, não cancelamento de toda a árvore de processos.

## Buffer gerenciado (recomendado) e referência do banco

Para programas novos, importe `Buffer` de `@buffer` e as classes da biblioteca. `Buffer::alloc`, `Buffer::from` e `Buffer::from_bytes` gerenciam a alocação; `get`, `set`, `slice`, `truncate`, `to_string` e `free` operam no objeto sem offsets globais. Verifique os resultados antes de cortar a capacidade e libere Buffers ao terminar. O banco de bytes e os descritores a seguir são a referência de compatibilidade ABI.

O banco físico contém 32 MiB (33.554.432 bytes): o primeiro MiB é reservado a offsets diretos de serviços e os 31 MiB restantes ao pool de `Buffer`. Chamadas de serviço só acessam a área direta e a extensão gerenciada ativa; não use offsets manuais no pool. Offsets e comprimentos são bytes, não caracteres Unicode. Todo acesso físico ao banco é verificado; a API não expõe ponteiros ou descritores do SO. Texto usa UTF-8. As funções retornam inteiros: tamanhos, status ou handles positivos da biblioteca, com valores negativos para falhas previstas. Chamadas inválidas do ABI podem causar erro de execução. Cada biblioteca documenta seus códigos. Verifique o handle ou comprimento antes de usá-lo. A capacidade de saída é explícita, sem NUL final.

No Windows, o lançador mapeia a seção do banco na imagem do programa: a chamada de serviço passa só os números pelo canal, e os dois lados leem e escrevem no mesmo banco. Onde a seção não pode ser mapeada, e no Linux, a extensão ativa viaja em cada chamada. Para o programa, só muda a velocidade.

Use @buffer para ler e escrever bytes, preencher e copiar intervalos, escrever texto UTF-8 e codificar/decodificar campos i64 little-endian de descritores. Não sobreponha descritores ativos de entrada/saída salvo quando a referência permitir. Handles de bibliotecas diferentes não são intercambiáveis e devem ser fechados.

## Bibliotecas

| Módulo | APIs |
| --- | --- |
| [`@buffer`](native_services_buffer.md) | banco binário verificado, UTF-8 e descritores |
| [`@net`](native_services_net.md) | TCP cliente e servidor, accept, leitura/escrita parcial, shutdown, UDP bind/connect, datagramas, DNS, IPv4/IPv6, opções |
| [`@io`](native_services_io.md) | handles de arquivo, leitura/escrita/seek, metadados, diretórios, ambiente isolado, processos explícitos com captura de saída |
| [`@mqtt`](native_services_mqtt.md) | conexão MQTT, assinatura, remoção de assinatura, publicação, polling, QoS e TLS |
| [`@quic`](native_services_quic.md) | endpoints QUIC cliente/servidor, TLS validado, conexão, streams bidi/uni, datagramas |
| [`@data`](native_services_data.md) | SHA-256/SHA-512, HMAC-SHA256, CSPRNG, hex, base64 e zlib limitado |
| [`@tls`](native_services_tls.md) | configuração cliente/servidor TLS, certificados validados, streams TLS, ALPN e parâmetros negociados |
| [`@http`](native_services_http.md) | HTTP(S) cliente, métodos, headers, body, status, redirects de mesma origem |
| [`@system`](native_services_system.md) | relógio Unix, monotônico por execução, sleep, PID, paralelismo e caminhos do host |

TCP/UDP e I/O usam APIs do sistema operacional; MQTT usa uma implementação real do protocolo e QUIC uma biblioteca de QUIC com TLS. Nenhuma criptografia ou transporte é simulado. Consulte os ABIs detalhados no repositório: [TCP/UDP](native_services_net.md), [I/O](native_services_io.md), [MQTT](native_services_mqtt.md), [QUIC](native_services_quic.md), [TLS](native_services_tls.md), [HTTP](native_services_http.md), [sistema](native_services_system.md).

Os módulos também aceitam os nomes curtos tcp, udp, io, mqtt, quic e tls. O comando equivalente pelo compilador é mikasa vm native-services FILE.mika.

**Páginas individuais:** [QUIC](native_services_quic.md) · [MQTT](native_services_mqtt.md) · [TCP](native_services_tcp.md) · [UDP](native_services_udp.md) · [TLS](native_services_tls.md) · [HTTP(S)](native_services_http.md) · [I/O](native_services_io.md) · [buffer](native_services_buffer.md) · [dados](native_services_data.md) · [sistema](native_services_system.md).

## Exemplo: Buffer gerenciado, Crypto e Binary

A API recomendada é a classe `Buffer` gerenciada e os métodos orientados a objetos da biblioteca. Este exemplo não precisa de offsets escolhidos pelo usuário, inteiros como ponteiros ou descritores preenchidos manualmente.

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

Arquivo executável: [data_buffer_roundtrip.mika](../../examples/native/data_buffer_roundtrip.mika). Imprime SHA-256 de `abc` e confirma round-trip Base64.

## Representação de dados

`sha256` e `sha512` escrevem digests binários de 32 e 64 bytes. `hmac_sha256` recebe um descritor de 32 bytes com quatro campos signed i64 little-endian: offset da chave, comprimento da chave, offset da mensagem e comprimento da mensagem.

Os codecs hex/base64 usam hexadecimal minúsculo e base64 RFC 4648 canônica com padding. A decodificação rejeita dados inválidos, padding não canônico e caracteres inválidos. A descompressão zlib respeita a capacidade da saída e verifica o frame inteiro. `secure_random` usa um provedor criptográfico do SO; não é geração pseudoaleatória reproduzível para testes.

São APIs de serviços compartilhados, não uma declaração de paridade completa com a linguagem/traits de Rust ou tipos genéricos arbitrários. As APIs freestanding nativas e hospedadas/protegidas existentes permanecem distintas. Consulte o [guia de streams nativos](astra-native-streams.md) para o ABI standalone original.

## Nomes das funções

| Módulo | Funções |
| --- | --- |
| [`@buffer`](native_services_buffer.md) | `buffer_get`, `buffer_set`, `buffer_fill`, `buffer_copy`, `buffer_write_text`, `buffer_write_i64`, `buffer_read_i64` |
| [`@net`](native_services_net.md) | `tcp_connect`, `tcp_listen`, `tcp_accept`, `tcp_read`, `tcp_write`, `tcp_shutdown`, `socket_close`, `local_addr`, `peer_addr`, `read_timeout`, `write_timeout`, `tcp_set_nodelay`, `udp_bind`, `udp_connect`, `udp_send`, `udp_recv`, `udp_send_to`, `udp_recv_from`, `udp_set_broadcast`, `socket_set_ttl`, `tcp_peek`, `udp_peek`, `socket_nonblocking`, `resolve`, `socket_ttl`, `tcp_nodelay`, `udp_broadcast`, `socket_clone`, `tcp_write_all`, `tcp_read_exact`, `socket_take_error`, `udp_join_multicast_v4`, `udp_leave_multicast_v4`, `udp_join_multicast_v6`, `udp_leave_multicast_v6`, `udp_set_multicast_loop_v4`, `udp_multicast_loop_v4`, `udp_set_multicast_loop_v6`, `udp_multicast_loop_v6`, `udp_set_multicast_ttl_v4`, `udp_multicast_ttl_v4`, `socket_read_timeout`, `socket_write_timeout` |
| [`@io`](native_services_io.md) | `file_open`, `file_read`, `file_write_all`, `file_seek`, `file_flush`, `io_close`, `path_metadata`, `file_metadata`, `dir_create`, `dir_list`, `file_unlink`, `dir_remove`, `env_get`, `env_set`, `env_unset`, `process_run`, `process_status`, `process_stdout`, `process_stderr`, `file_sync`, `file_set_len`, `file_rename`, `process_output_len`, `process_run_with_input`, `stdin_read`, `stdout_write`, `stderr_write`, `stdout_flush`, `stderr_flush` |
| [`@data`](native_services_data.md) | `sha256`, `sha512`, `secure_random`, `hmac_sha256`, `hex_encode`, `hex_decode`, `base64_encode`, `base64_decode`, `zlib_compress`, `zlib_decompress` |
| [`@mqtt`](native_services_mqtt.md) | `mqtt_connect`, `mqtt_disconnect`, `mqtt_subscribe`, `mqtt_unsubscribe`, `mqtt_publish`, `mqtt_poll`, `mqtt_ping`, `mqtt_reconnect`, `mqtt_status`, `mqtt_close` |
| [`@quic`](native_services_quic.md) | `quic_server`, `quic_client`, `quic_local_addr`, `quic_connect`, `quic_accept`, `quic_remote_addr`, `quic_endpoint_close`, `quic_connection_close`, `quic_open_bidi`, `quic_accept_bidi`, `quic_open_uni`, `quic_accept_uni`, `quic_write`, `quic_read`, `quic_finish`, `quic_reset`, `quic_stop`, `quic_stream_close`, `quic_datagram_send`, `quic_datagram_read`, `quic_datagram_max` |
| [`@tls`](native_services_tls.md) | `tls_client_config`, `tls_add_root`, `tls_server_config`, `tls_set_alpn`, `tls_connect`, `tls_listen`, `tls_accept`, `tls_read`, `tls_write`, `tls_shutdown`, `tls_close`, `tls_local_addr`, `tls_peer_addr`, `tls_read_timeout`, `tls_write_timeout`, `tls_alpn`, `tls_version`, `tls_cipher`, `tls_flush`, `tls_server_chain_config` |
| [`@system`](native_services_system.md) | `wall_ns`, `wall_ms`, `monotonic_ns`, `monotonic_ms`, `system_sleep_ns`, `system_sleep_ms`, `process_id`, `available_parallelism`, `current_dir`, `temp_dir`, `current_exe`, `platform`, `architecture` |
| [`@http`](native_services_http.md) | `http_request`, `http_append_header`, `http_set_body`, `http_set_timeout`, `http_set_redirect_limit`, `http_send`, `http_status`, `http_headers`, `http_body_read`, `http_close`, `http_add_root`, `http_final_url`, `http_body_len` |

## Mais bibliotecas nativas

- [@buffer](native_services_buffer.md): classe Buffer gerenciada e interfaces por objeto.
- [@ws](native_services_ws.md): WebSocket e WSS real.
- [@cpu](native-cpu.md): métricas por núcleo e afinidade onde suportada.
- [@gpu](native_services_gpu.md): seleção de GPU e cálculos reais no dispositivo.
- [@async](native_services_tasks.md): tarefas e promises nativas com workers limitados.
- [@events](native-events.md): emissores locais, assinaturas e filas de eventos por instância. A API textual também está disponível no backend Rust.
- [@pubsub](native_services_pubsub.md): publicação e assinatura TCP local por prefixos. A API textual Rust utiliza o mesmo núcleo TCP.
- [@math](native-math.md): cálculos f32/f64, estatística, matrizes e FFT.
- [@zlib_fast](native_services_zlib_fast.md) e [@zip](native_services_zip.md): compressão medida e arquivos ZIP.
- [Document](native-easy-formats.md) e [@formats](native-formats.md): JSON, TOML, KSON e XML com parse, consultas, edição e serialização.
- [@system](native_services_system.md): métricas e informações do sistema host.
