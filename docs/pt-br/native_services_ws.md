# WebSocket nativo (`@ws`)

[English](../en/native_services_ws.md)

[Serviços nativos](native-services.md) · [TCP](native_services_tcp.md) · [TLS](native_services_tls.md) · [HTTP](native_services_http.md)

`@ws` é a biblioteca WebSocket RFC 6455 da Astra, com cliente e servidor, texto UTF-8, mensagens binárias, ping/pong, encerramento e WSS com rustls. Usa tungstenite para handshake, máscara de cliente, validação de frames e reconstrução de mensagens fragmentadas. Não usa subprocesso, protocolo simulado nem transpilation como fallback. A implementação antiga permanece acessível como `@ws_legacy` e `ws` sem `@`.

A mesma API está disponível na VM, VM com ownership, JIT quando habilitado e AOT x86-64 com broker. O AOT executa código de máquina PE/ELF; o broker possui os sockets e TLS. Não é suporte ao AOT freestanding. É uma capacidade de rede host irrestrita, portanto execute somente programas confiáveis. O modo guardado não permite esta API.

## Importar e executar

```mika
import { ws_connect_url, ws_send_string, ws_recv, ws_close, ws_drop } from @ws
import { buffer_get, buffer_read_i64 } from @buffer
```

Os exemplos completos [ws_server.mika](../../examples/native/ws_server.mika) e [ws_client.mika](../../examples/native/ws_client.mika) usam somente loopback 127.0.0.1:9876. Inicie o servidor em um terminal e depois o cliente em outro. Eles trocam texto, bytes binários, ping/pong e close.

```sh
astra run examples/native/ws_server.mika
astra run examples/native/ws_client.mika
```

Para usar AOT nativo com broker, execute nos dois terminais:

```sh
astra native-services examples/native/ws_server.mika
astra native-services examples/native/ws_client.mika
```

Use `astra run --owned` ou `astra jit` nos mesmos arquivos para selecionar os outros backends. JIT requer o recurso de compilação `jit`.

## Banco binário e handles

Cada execução possui um banco verificado de 1.048.576 bytes. Offsets, comprimentos, capacidades e handles são i64. Use `@buffer` para gravar bytes e texto; UTF-8 não usa terminador NUL. Handles positivos são específicos desta biblioteca, opacos e nunca reutilizados. Até 64 listeners/conexões simultâneos. Os helpers que recebem `&str` escrevem no offset temporário fornecido pelo chamador, sem região oculta. Valide todos os resultados antes de usar comprimentos ou handles. Intervalo inválido interrompe a execução.

## API completa

| Assinatura | Op | Retorno em sucesso |
| --- | ---: | --- |
| `func int ws_connect(url: int, length: int, timeout_ms: int)` | 760 | Handle conectado positivo; raízes públicas para WSS. |
| `func int ws_connect_ca(url: int, length: int, timeout_ms: int, ca_descriptor: int)` | 760 | Handle WSS conectado positivo; acrescenta uma CA DER explícita. |
| `func int ws_listen(address: int, length: int)` | 761 | Handle positivo de listener WS. |
| `func int ws_listen_tls(address: int, length: int, chain_descriptor: int, key_descriptor: int)` | 762 | Handle positivo de listener WSS. |
| `func int ws_accept(listener: int, timeout_ms: int)` | 763 | Handle positivo de conexão com handshake concluído. |
| `func int ws_send_text(handle: int, offset: int, length: int)` | 764 | Quantidade de bytes do texto UTF-8. |
| `func int ws_send_binary(handle: int, offset: int, length: int)` | 765 | Quantidade de bytes da carga binária. |
| `func int ws_ping(handle: int, offset: int, length: int)` | 766 | Bytes do ping (0..125). |
| `func int ws_pong(handle: int, offset: int, length: int)` | 767 | Bytes do pong (0..125). |
| `func int ws_recv(handle: int, offset: int, capacity: int, message_descriptor: int)` | 768 | Bytes da mensagem completa; preenche metadados. |
| `func int ws_pending_len(handle: int)` | 769 | Tamanho da mensagem retida, 0 se nenhuma. |
| `func int ws_close(handle: int, code: int, reason_offset: int, reason_length: int)` | 770 | 0, envia frame de encerramento RFC 6455. |
| `func int ws_drop(handle: int)` | 771 | 0, libera handle de listener ou conexão. |
| `func int ws_local_addr(handle: int, offset: int, capacity: int)` | 772 | Quantidade de bytes do endereço local. |
| `func int ws_peer_addr(handle: int, offset: int, capacity: int)` | 773 | Quantidade de bytes do endereço remoto conectado. |
| `func int ws_read_timeout(handle: int, timeout_ms: int)` | 774 | 0, configura prazo de leitura. |
| `func int ws_write_timeout(handle: int, timeout_ms: int)` | 775 | 0, configura prazo de escrita. |
| `func int ws_flush(handle: int)` | 776 | 0, transmite saída de controle pendente. |
| `func int ws_status(handle: int)` | 777 | 0 aberto, 1 encerrando, 2 fechado/inutilizável. |
| `func int ws_path(handle: int, offset: int, capacity: int)` | 778 | Quantidade de bytes do caminho e query da requisição. |
| `func int ws_connect_url(scratch: int, url: &str, timeout_ms: int)` | 760 | Grava URL na memória temporária do chamador e conecta. |
| `func int ws_send_string(handle: int, scratch: int, text: &str)` | 764 | Grava UTF-8 na memória temporária e envia texto. |
| `func int ws_message_kind(descriptor: int)` | helper | Lê o tipo da mensagem. |
| `func int ws_message_close_code(descriptor: int)` | helper | Lê código de encerramento, 0 se ausente. |

## Recebimento, mensagens e controle

`ws_recv` entrega uma mensagem completa (inclusive mensagem remontada de múltiplos frames). A saída dos metadados ocupa 16 bytes: dois i64 little-endian, tipo em offset+0 e código de encerramento em offset+8. Os metadados e a região de payload não podem se sobrepor. Tipo 1 texto; 2 binário; 3 ping; 4 pong; 5 close. O código é 0 salvo mensagem close com código explícito. Para close, o payload é a razão UTF-8. Zero bytes não significa EOF: pode ser uma mensagem vazia válida ou controle. Até 1.048.560 bytes por mensagem (deixa espaço para o descritor no banco). Se a capacidade de saída for pequena, retorna -6 e retém a mensagem sem alterar payload/metadados. Consulte `ws_pending_len` e repita `ws_recv` com capacidade suficiente. Frames/protocolo que excedem o limite podem tornar a conexão inutilizável.

Ping recebido recebe pong automático do motor RFC 6455; `ws_flush` envia respostas pendentes de controle. Receber e processar frames regularmente é necessário: não existe event loop em background para o programa. Payloads ping/pong têm limite de 125 bytes. `ws_close` aceita código válido RFC 6455 e motivo UTF-8 de até 123 bytes; código 0 representa close sem código e exige motivo vazio. Após iniciar close, continue lendo para receber o close do peer e faça flush. `ws_drop` fecha/libera o transporte imediatamente, mesmo sem handshake ordenado; fechar o listener não fecha conexões já aceitas.

## WSS e certificados

URLs `ws://` e `wss://` usam DNS do SO, IPv4 ou IPv6. Não aceitam credenciais embutidas nem fragmentos. Não seguem redirects. WSS valida cadeia, validade e identidade DNS/IP do servidor; utiliza raízes WebPKI e ring. Não existe modo de ignorar certificado. `ws_connect_ca` adiciona uma CA DER explícita (até 64 KiB) às raízes públicas e só aceita WSS. Seu descritor de 16 bytes contém offset da CA e tamanho DER, ambos i64 little-endian. O serviço `ws_connect` usa o valor -1 para indicar ausência de descritor adicional.

`ws_listen_tls` aceita dois descritores de 16 bytes, cada um `[offset:i64, tamanho:i64]`: cadeia e chave privada. Cadeia: repita `[tamanho DER:u32 little-endian, bytes DER]`, folha primeiro, até 16 certificados de no máximo 64 KiB cada. Chave: DER PKCS#8/PKCS#1/SEC1 de até 64 KiB. Limpe o banco que contém a chave quando não for mais necessário. O servidor não exige certificado de cliente; não é mTLS.

## Timeouts e falhas

Connect/accept usam um prazo compartilhado para TCP, WSS e upgrade HTTP. DNS pode bloquear independentemente desse prazo. Aceitam 0 infinito ou 1..86.400.000 ms. As conexões iniciam com 30 s para leitura e escrita; configure com `ws_read_timeout` e `ws_write_timeout`. O prazo vale para as operações TCP subjacentes de cada chamada. O handshake possui limite adicional de 1 MiB de entrada. Um timeout de recebimento preserva o estado parcial para nova leitura. Falha durante send pode ter entregue parte do frame; a conexão fica inutilizável para evitar envio duplicado. Não repita a mensagem cegamente.

| Código | Significado |
| ---: | --- |
| -1 | Outra falha de I/O. |
| -2 | Handle inválido/fechado ou tipo incompatível. |
| -3 | URL, UTF-8, código de fechamento, tamanho, timeout, sobreposição de saída ou conteúdo de descritor inválido. |
| -4 | Prazo da operação atingido. |
| -6 | Capacidade de saída ou limite WebSocket excedido. |
| -7 | Conexão recusada. |
| -8 | Endereço indisponível/em uso. |
| -9 | Conexão fechada ou desconectada. |
| -10 | Permissão do SO negada. |
| -11 | Esgotamento de handles/IDs. |
| -12 | Falha de validação/protocolo TLS. |
| -13 | Falha no handshake/protocolo/upgrade HTTP do WebSocket. |

## Limites

Sem negociação de subprotocolos, cabeçalhos personalizados, autenticação/origin policy de aplicação, extensões de compressão, proxy, HTTP/2/HTTP/3, mTLS, controle assíncrono, servidor adaptado a um socket externo ou acesso a descritores do SO. O servidor aceita upgrades de clientes que alcançam o listener; vincule a loopback nos testes e aplique autenticação/política de origem na aplicação ou proxy antes de expor à rede pública.

## API gerenciada

As funções a seguir recebem strings ou objetos Buffer gerenciados. Os dados são reduzidos ao tamanho real somente após recebimento bem-sucedido; mantenha os códigos de erro e confira a capacidade para reuso.

`WsMessage { status: int, kind: int, close_code: int }`

- `int ws_open(url: &str, timeout_ms: int)`
- `int ws_listen_on(address: &str)`
- `int ws_open_ca(url: &str, timeout_ms: int, ca: Buffer)`
- `int ws_listen_secure(address: &str, chain: Buffer, private_key: Buffer)`
- `int ws_send_text_value(handle: int, value: &str)`
- `int ws_send_buffer(handle: int, data: Buffer)`
- `int ws_ping_buffer(handle: int, data: Buffer)`
- `int ws_pong_buffer(handle: int, data: Buffer)`
- `int ws_local_into(handle: int, data: Buffer)`
- `int ws_peer_into(handle: int, data: Buffer)`
- `int ws_path_into(handle: int, data: Buffer)`
- `int ws_close_with_reason(handle: int, code: int, reason: &str)`
- `WsMessage ws_receive_into(handle: int, data: Buffer)`
