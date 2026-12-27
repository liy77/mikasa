# WebSocket nativo (`@ws`)

[English](../en/native_services_ws.md)

[Serviços nativos](native-services.md) · [TCP](native_services_tcp.md) · [TLS](native_services_tls.md) · [HTTP](native_services_http.md)

`@ws` é a biblioteca WebSocket RFC 6455 da Astra, com cliente e servidor, texto UTF-8, mensagens binárias, ping/pong, encerramento e WSS com rustls. Usa tungstenite para handshake, máscara de cliente, validação de frames e reconstrução de mensagens fragmentadas. Não usa subprocesso, protocolo simulado nem transpilation como fallback. A implementação antiga permanece acessível como `@ws_legacy` e `ws` sem `@`.

A mesma API está disponível na VM, VM com ownership, JIT quando habilitado e AOT x86-64 com broker. O AOT executa código de máquina PE/ELF; o broker possui os sockets e TLS. Não é suporte ao AOT freestanding. É uma capacidade de rede host irrestrita, portanto execute somente programas confiáveis. O modo guardado não permite esta API.

## Eventos de conexões e mensagens

`WebSocketServer.on("connection")` assina handshakes bem-sucedidos. Dirija o I/O com `poll(timeout_ms)` (equivalente a `accept`); cada conexão aceita é independente. `WebSocket::from_event(event)` recupera a conexão existente (alias, não uma nova conexão).

```mika
import { WebSocketServer, WebSocket, EventSubscription, Event } from @ws
import { Buffer } from @buffer

func main() {
    server = WebSocketServer::listen("127.0.0.1:8080")
    connections = server.on("connection")
    peer = server.poll(10000)
    buffer = Buffer::alloc(0)
    connection = connections.receive_into(buffer)
    if connection.status >= 0 {
        socket = WebSocket::from_event(connection)
        messages = socket.on("message")
        frame = Buffer::alloc(4096)
        polled = socket.poll(frame,10000)
        data = Buffer::alloc(4096)
        received = messages.receive_into(data)
        if polled.status >= 0 && received.status >= 0 && received.code == 1 {
            println(data.to_string())
        }
        messages.close()
        frame.free()
        data.free()
    }
    peer.dispose()
    connections.close()
    server.close()
    buffer.free()
}
```

As duas classes oferecem `events()` (EventEmitter local à instância), `on(name)`, `once(name)`, `off(subscription)`. `WebSocket.poll(Buffer,timeout_ms)` lê um frame com timeout, assim como `receive`, e publica eventos nas assinaturas. Não existe thread oculta executando código do usuário. O programa dirige o I/O; use timeout finito. Accept/receive continuam retornando os resultados originais.

| Nome | Payload | Origem / código |
|---|---|---|
| connection | vazio | handle da conexão aceita / 0 |
| message | texto ou binário | conexão / 1 texto, 2 binário |
| text, binary | bytes do frame | conexão / 0 |
| ping, pong | bytes do frame | conexão / 0 |
| close | motivo de fechamento recebido | conexão / código WebSocket |
| dispose | vazio | listener/socket descartado / 0 |
| error | vazio | listener/socket / erro negativo de I/O (exceto timeout/capacidade) |

O curinga recebe tanto "message" quanto o evento específico "text"/"binary". `send` transmite frames; `socket.events().emit_text(...)` notifica apenas o aplicativo local. O emissor se desvincula quando o recurso real é descartado; assinaturas pendentes podem ser consumidas e fechadas depois, e o emissor é liberado ao fechar a última. Apenas o frame close não descarta o socket. Saiba mais sobre filas e limites em [Eventos](native-events.md).


## API recomendada: classes WebSocketServer e WebSocket

`WebSocketServer` representa **um listener independente**; `WebSocket` representa **uma conexão** aceita ou iniciada por um cliente. Não existe servidor global. Use quantos objetos forem necessários dentro do limite de 64 handles de listener/conexão por execução. Portas `:0` são escolhidas pelo SO; `address()` devolve a porta real. O objeto retorna erros negativos em `status()`, sem que seja necessário conhecer offsets do banco ou handles do SO.

```mika
import { WebSocketServer, WebSocket, WsMessage } from @ws
import { Buffer } from @buffer
```

Comece por `WebSocketServer::listen` (ou `listen_secure` para WSS). Teste `valid()` antes de aceitar. `accept(timeout_ms)` devolve um `WebSocket` independente, inclusive quando outros servidores coexistem. Para iniciar um cliente, use `WebSocket::connect(url, timeout_ms)` ou `connect_ca` para confiar numa CA DER adicional. Use `connect_with(url, timeout_ms, headers)` quando o servidor exige cabeçalhos como `Origin`.

### Servidor de exemplo

```mika
import { WebSocketServer, WebSocket, WsMessage } from @ws
import { Buffer } from @buffer

func main() {
    server = WebSocketServer::listen("127.0.0.1:9876")
    if !server.valid() { println(server.status()) return }
    println(server.address())
    connection = server.accept(10000)
    if !connection.valid() { println(connection.status()) server.close() return }
    request = Buffer::alloc(128)
    message = connection.receive(request)
    if message.status >= 0 && message.kind == 1 {
        println(request.to_string())
        println(connection.send("hello"))
    }
    closing = Buffer::alloc(128)
    final_message = connection.receive(closing)
    println(final_message.kind == 5)
    flushed = connection.flush()
    request.free()
    closing.free()
    println(connection.dispose() == 0 && server.close() == 0)
}
```

### Cliente de exemplo

```mika
import { WebSocket, WsMessage } from @ws
import { Buffer } from @buffer

func main() {
    socket = WebSocket::connect("ws://127.0.0.1:9876/native", 5000)
    if !socket.valid() { println(socket.status()) return }
    socket.timeout(5000)
    println(socket.send("hi"))
    data = Buffer::alloc(128)
    message = socket.receive(data)
    if message.status >= 0 && message.kind == 1 {
        println(data.to_string())
    }
    closing = Buffer::alloc(128)
    println(socket.close(1000,"done") == 0)
    closed = socket.receive(closing)
    println(closed.kind == 5 && closed.close_code == 1000)
    data.free()
    closing.free()
    println(socket.dispose() == 0)
}
```

Salve os arquivos ou use [ws_oop_server.mika](../../examples/native/ws_oop_server.mika) e [ws_oop_client.mika](../../examples/native/ws_oop_client.mika). Execute o servidor em um terminal e o cliente em outro. Ambos usam somente loopback.

```sh
astra run examples/native/ws_oop_server.mika
astra run examples/native/ws_oop_client.mika
```

Use `astra run --owned`, `astra jit` ou `astra native-services` com os mesmos arquivos para testar os outros backends. JIT exige a feature `jit`; o AOT usa o broker de serviços.

### Vários servidores na mesma execução

```mika
import { WebSocketServer, WebSocket, WsMessage } from @ws
import { Buffer } from @buffer

func main() {
    first = WebSocketServer::listen("127.0.0.1:0")
    second = WebSocketServer::listen("127.0.0.1:0")
    if first.valid() && second.valid() {
        println(first.address())
        println(second.address())
        println(first.close() == 0 && second.valid())
    } else {
        println(first.status())
        println(second.status())
    }
    if first.valid() { first.close() }
    if second.valid() { second.close() }
    return
}
```

Os dois endereços são distintos e fechar o primeiro não afeta o segundo. As conexões aceitas também continuam vivas quando seu listener é fechado. O [exemplo de múltiplos servidores](../../examples/native/ws_multi_server.mika) e o teste `websocket_objects_multiple_listeners_and_peers_all_backends` demonstram dois listeners com portas efêmeras, dois peers reais e um terceiro peer aceito pelo segundo após fechar o primeiro. A disponibilidade depende de cada endereço/porta e dos limites de recursos do runtime, não de uma variável global.

### Métodos de WebSocketServer

| Método | Resultado |
| --- | --- |
| `WebSocketServer::listen(address: &str) -> WebSocketServer` | Abre um listener WS. |
| `WebSocketServer::listen_secure(address: &str, chain: Buffer, private_key: Buffer) -> WebSocketServer` | Abre listener WSS com cadeia e chave DER. |
| `server.valid() -> bool` | Verdadeiro enquanto listener existe. |
| `server.status() -> int` | 0 ativo ou erro negativo (bind falhou/fechado). |
| `server.address() -> str` | Endereço host:porta real; vazio em erro. |
| `server.address_into(output: Buffer) -> int` | Quantidade de bytes do endereço ou erro negativo. |
| `server.accept(timeout_ms: int) -> WebSocket` | Objeto independente com handshake concluído. |
| `server.close() -> int` | 0; fecha somente este listener. |

### Métodos de WebSocket

| Método | Resultado |
| --- | --- |
| `WebSocket::connect(url: &str, timeout_ms: int) -> WebSocket` | Conecta WS/WSS com raízes públicas. |
| `WebSocket::connect_ca(url: &str, timeout_ms: int, ca: Buffer) -> WebSocket` | Conecta WSS acrescentando CA DER. |
| `WebSocket::connect_with(url: &str, timeout_ms: int, headers: &str) -> WebSocket` | Conecta com cabeçalhos extras na requisição, um `Nome: valor` por linha (por exemplo `Origin`). Cabeçalhos do handshake (`Host`, `Upgrade`, `Connection`, `Sec-WebSocket-*`) são recusados com -3. |
| `connection.valid() -> bool` | Verdadeiro com handle existente aberto/encerrando; falso quando inutilizável. |
| `connection.status() -> int` | 0 aberto, 1 encerrando, 2 inutilizável, falha negativa. |
| `connection.send(text: &str) -> int` | Quantidade de bytes UTF-8 enviados. |
| `connection.send_binary(data: Buffer) -> int` | Quantidade de bytes binários enviados. |
| `connection.receive(data: Buffer) -> WsMessage` | Uma mensagem inteira com status/kind/close_code. |
| `connection.pending_length() -> int` | Bytes da mensagem retida, ou 0 se nenhuma. |
| `connection.receive_part(buffer) -> int` | Move a próxima parte de uma mensagem retida (que retornou -6) para `buffer` e retorna o tamanho; 0 quando a mensagem inteira já foi lida. Use para mensagens maiores que o pool de Buffer de 31 MiB. |
| `connection.ping(data: Buffer) -> int` | Bytes do ping (≤125). |
| `connection.pong(data: Buffer) -> int` | Bytes do pong (≤125). |
| `connection.ping_empty() / pong_empty() -> int` | 0 ao enviar controle vazio. |
| `connection.read_timeout(ms: int) -> int` | 0; configura prazo de leitura. |
| `connection.write_timeout(ms: int) -> int` | 0; configura prazo de escrita. |
| `connection.timeout(ms: int) -> int` | 0; configura ambos os prazos. |
| `connection.flush() -> int` | Transmite saída de controle pendente. |
| `connection.address() -> str` | Endereço numérico local; vazio em erro. |
| `connection.peer_address() -> str` | Endereço remoto real; vazio em erro. |
| `connection.path() -> str` | Caminho/query do upgrade HTTP (até 4096 bytes); vazio em erro. |
| `connection.address_into(output: Buffer) / peer_address_into(output: Buffer) / path_into(output: Buffer) -> int` | Quantidade de bytes ou falha negativa. |
| `connection.close(code: int, reason: &str) -> int` | Inicia handshake de encerramento RFC 6455 (0 em sucesso). |
| `connection.dispose() -> int` | 0; libera esta conexão imediatamente. |

Cada `.receive(buffer)` retorna `WsMessage { status: int, kind: int, close_code: int }`. O status é a contagem de bytes em sucesso ou erro negativo; `kind` usa 1 texto, 2 binário, 3 ping, 4 pong, 5 close. A função reduz o Buffer ao tamanho recebido **somente no sucesso**. Se precisar receber uma mensagem maior depois, aloque outro Buffer. Em -6 a mensagem fica retida e o Buffer não é alterado; `pending_length()` permite obter a capacidade necessária. Zero bytes é uma mensagem válida.

Os métodos de endereço/caminho que devolvem `str` retornam string vazia em falha; use as variantes `Into` para obter o código de erro, depois `output.truncate(n)` com o tamanho `n` em sucesso. `close(code,reason)` inicia o handshake; continue recebendo o close do peer e faça `flush()`. `dispose()` libera efetivamente a conexão, sem esperar handshake. Cada objeto encapsula um handle; copiar um objeto não duplica o socket. Fechar/dispor um alias invalida seus aliases, mas não outros servidores ou conexões. A liberação é explícita, não é um destructor RAII.

`listen_secure` recebe uma cadeia DER codificada como `[tamanho u32 little-endian, bytes DER]` repetidos (folha primeiro) e a chave privada DER em Buffers separados. `connect_ca` recebe uma CA DER adicional e valida cadeia, tempo de validade e identidade DNS/IP; não desabilita verificação. Para detalhes, veja WSS e certificados abaixo.

## API funcional e de baixo nível (compatibilidade)

As funções anteriores permanecem disponíveis. Os helpers funcionais `ws_open`, `ws_listen_on`, `ws_send_text_value`, `ws_receive_into` e demais wrappers que usam Buffer também são compatíveis; as funções com offsets explícitos abaixo continuam úteis para código de baixo nível.

## Fixtures antigos por offset bruto (testes de compatibilidade)

Para código novo use os exemplos `ws_oop_server.mika` e `ws_oop_client.mika` acima. Os arquivos [ws_server.mika](../../examples/native/ws_server.mika) e [ws_client.mika](../../examples/native/ws_client.mika) foram mantidos somente para testar a API de offsets antiga. Eles não são o padrão recomendado.

## Banco binário e handles

Cada execução possui um banco verificado de 1.048.576 bytes. Offsets, comprimentos, capacidades e handles são i64. Use `@buffer` para gravar bytes e texto; UTF-8 não usa terminador NUL. Handles positivos são específicos desta biblioteca, opacos e nunca reutilizados. Até 64 listeners/conexões simultâneos. Os helpers que recebem `&str` escrevem no offset temporário fornecido pelo chamador, sem região oculta. Valide todos os resultados antes de usar comprimentos ou handles. Intervalo inválido interrompe a execução.

## API completa

| Assinatura | Op | Retorno em sucesso |
| --- | ---: | --- |
| `func int ws_connect(url: int, length: int, timeout_ms: int)` | 760 | Handle conectado positivo; raízes públicas para WSS. |
| `func int ws_connect_ca(url: int, length: int, timeout_ms: int, ca_descriptor: int)` | 760 | Handle WSS conectado positivo; acrescenta uma CA DER explícita. |
| (op 779) `url, length, timeout_ms, headers_descriptor` | 779 | Handle conectado positivo; o descritor aponta para linhas UTF-8 `Nome: valor` acrescentadas à requisição do handshake. |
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

Connect/accept usam um prazo compartilhado para TCP, WSS e upgrade HTTP. DNS pode bloquear independentemente desse prazo. Aceitam 0 infinito ou 1..86.400.000 ms. As conexões iniciam com 30 s para leitura e escrita; configure com `ws_read_timeout` e `ws_write_timeout`. O prazo vale para as operações TCP subjacentes de cada chamada. O handshake possui limite adicional de 1 MiB de entrada. Um timeout de recebimento preserva o estado parcial para nova leitura. Falha durante send pode ter entregue parte do frame; a conexão fica inutilizável para evitar envio duplicado. Não repita a mensagem cegamente. Uma mensagem recebida pode ter até 32 MiB; uma maior encerra a conexão.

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
- `int ws_open_headers(url: &str, timeout_ms: int, headers: &str)`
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
