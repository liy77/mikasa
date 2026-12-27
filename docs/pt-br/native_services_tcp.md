# Biblioteca TCP: guia completo

[English](../en/native_services_tcp.md)

[Serviços nativos](native-services.md) · [ABI TCP/UDP](native_services_net.md) · [UDP](native_services_udp.md)

A biblioteca **TCP** utiliza sockets reais do sistema operacional no Windows e Linux, através do serviço compartilhado da Astra. Use `import { ... } from @tcp` (alias de `@net`). O arquivo de implementação das funções é `std/native_net.mika`. Todos os parâmetros e resultados são `int` (64 bits). Não há fallback para Rust transpilation ou simulação.

Funciona na VM interpretada, VM com verificação de ownership, JIT (quando compilado com esse recurso) e AOT x86-64 com o broker de serviços. Esse AOT executa código de máquina PE/ELF; o broker mantém os recursos do SO. Não é o executável freestanding. Execute somente programas confiáveis: a rede é uma capacidade irrestrita, não uma autorização do modo guardado.

## API orientada a objetos (recomendada)

Use classes em vez de handles manuais. Cada `TcpServer::listen` cria um listener distinto; fechar um não fecha os outros nem os sockets aceitos.

```mika
import { TcpServer, TcpSocket } from @tcp
import { Buffer } from @buffer

func main() {
    first = TcpServer::listen("127.0.0.1:0")
    second = TcpServer::listen("127.0.0.1:0")
    if first.valid() && second.valid() {
        client = TcpSocket::connect(second.address(),3000)
        peer = second.accept(3000)
        println(first.close())
        if client.valid() && peer.valid() {
            println(client.write_text("hello"))
            data = Buffer::alloc(5)
            println(peer.read_exact_into(data))
            println(data.to_string())
            data.free()
        }
        println(client.close())
        println(peer.close())
    }
    println(second.close())
}
```

- `TcpServer::listen(address)`, `accept(timeout_ms)`, `address()`, `address_into(Buffer)`, `nonblocking(0/1)`, `ttl()`, `set_ttl(value)`.
- `TcpSocket::connect(address, timeout_ms)`, `read_into(Buffer)`, `read_exact_into(Buffer)`, `write(Buffer)`, `write_all(Buffer)`, `write_text(text)`, `peek(Buffer)`, `shutdown(mode)`.
- Endereços: `address()`, `peer_address()` (texto vazio em caso de erro), `address_into(Buffer)`, `peer_address_into(Buffer)` (contagem ou status negativo).
- Opções: `read_timeout(ms)`, `write_timeout(ms)`, `get_read_timeout()`, `get_write_timeout()`, `no_delay(0/1)`, `get_no_delay()`, `nonblocking(0/1)`, `ttl()`, `set_ttl(value)`, `take_error()`.
- Ambas as classes: `valid()` verifica o recurso ativo, `status()` retorna 0 ou erro negativo, `close()` libera o handle. Atribuição copia o mesmo handle; fechá-lo invalida suas cópias. `duplicate()` cria outro handle fechável independentemente **para o mesmo** socket do SO, não um novo listener. Liberação explícita, sem destrutor automático. Buffers continuam pertencendo ao chamador.

As funções de baixo nível abaixo continuam disponíveis.


## Banco binário e endereços

Use `@buffer`: banco de 1.048.576 bytes, offsets e tamanhos em bytes, texto UTF-8 sem NUL. Endereços: `127.0.0.1:9000`, `[::1]:9000` ou `localhost:9000`; DNS é resolvido pelo SO. Portas 0 no bind permitem ao SO escolher uma porta. Handles positivos são opacos, exclusivos desta biblioteca/execução, nunca reutilizados (máximo 1.024 abertos). Verifique resultados negativos antes de usar tamanhos/handles. Intervalos inválidos no banco interrompem a execução, em vez de um erro comum de I/O.

## API específica

Todas as assinaturas retornam `int`. Resultados negativos seguem a tabela de erros.

| Assinatura | Retorno em caso de sucesso |
| --- | --- |
| `func int tcp_connect(address: int, length: int, timeout_ms: int)` | Handle conectado positivo; -n em erro. |
| `func int tcp_listen(address: int, length: int)` | Handle positivo do listener (bind + listen). |
| `func int tcp_accept(listener: int, timeout_ms: int)` | Handle conectado positivo; aguarda cliente. |
| `func int tcp_read(handle: int, offset: int, length: int)` | Bytes lidos, possivelmente parciais; 0 EOF ou solicitação vazia. |
| `func int tcp_write(handle: int, offset: int, length: int)` | Bytes escritos, possivelmente parciais. |
| `func int tcp_read_exact(handle: int, offset: int, length: int)` | Tamanho solicitado em sucesso; somente bloqueante. |
| `func int tcp_write_all(handle: int, offset: int, length: int)` | Tamanho solicitado em sucesso; somente bloqueante. |
| `func int tcp_peek(handle: int, offset: int, capacity: int)` | Bytes disponíveis sem consumir a entrada. |
| `func int tcp_shutdown(handle: int, mode: int)` | 0; modo 0 leitura, 1 escrita, 2 ambos. |
| `func int tcp_set_nodelay(handle: int, enabled: int)` | 0; configura TCP_NODELAY (0/1). |
| `func int tcp_nodelay(handle: int)` | 0/1; consulta TCP_NODELAY. |

## API de sockets compartilhada

| Assinatura | Retorno em caso de sucesso |
| --- | --- |
| `func int socket_close(handle: int)` | 0; libera um handle. |
| `func int socket_clone(handle: int)` | Novo handle positivo; compartilha endpoint/opções. |
| `func int local_addr(handle: int, offset: int, capacity: int)` | Quantidade de bytes do endereço local UTF-8. |
| `func int peer_addr(handle: int, offset: int, capacity: int)` | Quantidade de bytes do endereço remoto UTF-8; somente socket conectado. |
| `func int read_timeout(handle: int, timeout_ms: int)` | 0; define timeout de leitura (0 infinito). |
| `func int write_timeout(handle: int, timeout_ms: int)` | 0; define timeout de escrita (0 infinito). |
| `func int socket_read_timeout(handle: int)` | Timeout de leitura em ms, 0 infinito. |
| `func int socket_write_timeout(handle: int)` | Timeout de escrita em ms, 0 infinito. |
| `func int socket_set_ttl(handle: int, ttl: int)` | 0; configura TTL IP de 1..255. |
| `func int socket_ttl(handle: int)` | TTL IP. |
| `func int socket_nonblocking(handle: int, enabled: int)` | 0; configura modo não bloqueante (0/1). |
| `func int socket_take_error(handle: int)` | 0 se não houver erro pendente; caso contrário, erro negativo do SO. |
| `func int resolve(address: int, length: int, offset: int, capacity: int)` | Quantidade de bytes dos endereços host:porta numéricos separados por nova linha. |

## Comportamento e timeouts

TCP é um fluxo ordenado de bytes, sem fronteiras de mensagem. `tcp_read` e `tcp_write` podem transferir menos bytes que o pedido. Zero na leitura significa EOF (ou pedido de zero bytes). `tcp_read_exact` e `tcp_write_all` operam em modo bloqueante, retornando o tamanho solicitado em sucesso. Em falha, bytes parciais podem ter sido consumidos/gravados; a quantidade é desconhecida. Não repita cegamente o intervalo. Use as funções parciais para controlar progresso. A clonagem cria outro handle do mesmo socket, não outra conexão; `tcp_shutdown` afeta a conexão inteira.

Timeouts: 0 infinito, ou 1..86.400.000 ms. O connect TCP compartilha o orçamento entre endereços resolvidos (DNS pode bloquear separadamente). A espera por accept usa polling com pausa de até 2 ms. O timeout de leitura/escrita é por operação de I/O do SO, não um prazo total para read_exact/write_all. Modo não bloqueante prevalece sobre timeouts e retorna -5 quando a operação bloquearia; -4 indica tempo limite. A clonagem mantém o endpoint e as opções compartilhadas; fechar um alias não fecha os outros.

## Exemplo local executável com TcpServer, TcpSocket e Buffer

Um processo associa um listener loopback em porta efêmera, conecta cliente, aceita peer, duplica socket e troca bytes binários com `Buffer::from_bytes` e `Buffer::alloc`.

```mika
import { TcpServer, TcpSocket } from @tcp
import { Buffer } from @buffer

func main() {
    listener = TcpServer::listen("127.0.0.1:0")
    if !listener.valid() { println(listener.status()) return }
    client = TcpSocket::connect(listener.address(),1000)
    if !client.valid() { println(client.status()); listener.close(); return }
    server = listener.accept(1000)
    if !server.valid() { println(server.status()); client.close(); listener.close(); return }
    server.read_timeout(1000)
    client.write_timeout(1000)

    payload = Buffer::from_bytes([0,255,128])
    received = Buffer::alloc(payload.length())
    alias = client.duplicate()
    if alias.valid() {
        sent = alias.write_all(payload)
        copied = server.read_exact_into(received)
        println(sent == 3 && copied == 3 && received.get(1) == 255)
        alias.close()
    }
    println(client.shutdown(1) == 0 && server.read_into(received) == 0)
    payload.free()
    received.free()
    server.close()
    client.close()
    listener.close()
    return
}
```

Arquivo executável: [tcp_buffer_loopback.mika](../../examples/native/tcp_buffer_loopback.mika). As duas verificações imprimem `true`.

## Executar nos backends

```sh
astra run examples/native/tcp_buffer_loopback.mika
astra run --owned examples/native/tcp_buffer_loopback.mika
astra jit examples/native/tcp_buffer_loopback.mika
astra native-services examples/native/tcp_buffer_loopback.mika
```

JIT exige o recurso de compilação `jit`. O último comando compila e executa o código nativo com o broker.

## Erros

| Código | Significado |
| --- | --- |
| -1 | Outro erro do SO ou resolvedor. |
| -2 | Handle desconhecido/fechado ou tipo de socket incorreto. |
| -3 | Entrada inválida (timeout, booleano, endereço, sobreposição). |
| -4 | Tempo limite excedido. |
| -5 | Operação bloquearia no modo não bloqueante. |
| -6 | Capacidade da saída ou do datagrama insuficiente. |
| -7 | Conexão recusada. |
| -8 | Endereço indisponível ou em uso. |
| -9 | Conexão fechada/reiniciada/não conectada, pipe quebrado ou EOF prematuro na leitura exata. |
| -10 | Permissão negada pelo SO. |
| -11 | Limite de handles ou esgotamento dos IDs. |

## Limites e outras bibliotecas

Sem TLS embutido no TCP, event loop assíncrono, descritores do SO, Unix-domain sockets ou opções arbitrárias do SO. Para conexões criptografadas, use a [biblioteca TLS](native_services_tls.md); para requisições, [HTTP](native_services_http.md). Para comunicar por protocolo MQTT, use [MQTT](native_services_mqtt.md).

[Contrato de baixo nível, operações 100..142](native_services_net.md).

## Uso com Buffer

Veja as funções que recebem strings e objetos Buffer em [@net](native_services_net.md), sem offsets manuais.
