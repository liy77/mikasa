# Biblioteca UDP: guia completo

[English](../en/native_services_udp.md)

[Serviços nativos](native-services.md) · [ABI TCP/UDP](native_services_net.md) · [TCP](native_services_tcp.md)

A biblioteca **UDP** utiliza sockets reais do sistema operacional no Windows e Linux, através do serviço compartilhado da Astra. Use `import { ... } from @udp` (alias de `@net`). O arquivo de implementação das funções é `std/native_net.mika`. Todos os parâmetros e resultados são `int` (64 bits). Não há fallback para Rust transpilation ou simulação.

Funciona na VM interpretada, VM com verificação de ownership, JIT (quando compilado com esse recurso) e AOT x86-64 com o broker de serviços. Esse AOT executa código de máquina PE/ELF; o broker mantém os recursos do SO. Não é o executável freestanding. Execute somente programas confiáveis: a rede é uma capacidade irrestrita, não uma autorização do modo guardado.

## API orientada a objetos (recomendada)

Cada `UdpSocket::bind(address)` cria seu próprio socket real. Os Buffers de dados/endereço não exigem descritores nem offsets manuais.

```mika
import { UdpSocket } from @udp
import { Buffer } from @buffer

func main() {
    sender = UdpSocket::bind("127.0.0.1:0")
    receiver = UdpSocket::bind("127.0.0.1:0")
    if sender.valid() && receiver.valid() {
        println(receiver.readTimeout(3000))
        data = Buffer::from("hello")
        output = Buffer::alloc(64)
        address = Buffer::alloc(128)
        println(sender.sendTo(data, receiver.address()))
        n = receiver.receiveFrom(output,address)
        if n >= 0 {
            output.truncate(n)
            println(output.toString())
            println(address.toString())
        }
        address.free()
        output.free()
        data.free()
    }
    println(sender.close())
    println(receiver.close())
}
```

- `connect(address)`, `send(Buffer)`, `sendText(text)`, `receiveInto(Buffer)`, `sendTo(Buffer,address)`, `receiveFrom(Buffer,addressBuffer)`, `peek(Buffer)`. Ao receber, o Buffer de endereço é reduzido ao tamanho real; aloque nova capacidade antes de outra recepção. O Buffer de dados não é reduzido automaticamente.
- `address()`, `peerAddress()`, `addressInto(Buffer)`, `peerAddressInto(Buffer)`, timeouts e TTL: veja [TCP](native_services_tcp.md).
- `broadcast(0/1)`, `getBroadcast()`, `joinMulticastV4(group,interface)`, `leaveMulticastV4(group,interface)`, `joinMulticastV6(group,interface)`, `leaveMulticastV6(group,interface)`, `multicastLoopV4(0/1)`, `multicastLoopV6(0/1)`, `getMulticastLoopV4()`, `getMulticastLoopV6()`, `multicastTtlV4(value)`, `getMulticastTtlV4()`, `nonblocking(0/1)`, `takeError()`.
- `status()` retorna 0 ou erro negativo; `valid()` verifica o recurso ativo. `close()` invalida cópias do mesmo handle. `duplicate()` cria outro handle ao mesmo socket do SO. Libere explicitamente e libere cada Buffer separadamente.

As funções de baixo nível abaixo continuam disponíveis.


## Banco binário e endereços

Use `@buffer`: banco de 1.048.576 bytes, offsets e tamanhos em bytes, texto UTF-8 sem NUL. Endereços: `127.0.0.1:9000`, `[::1]:9000` ou `localhost:9000`; DNS é resolvido pelo SO. Portas 0 no bind permitem ao SO escolher uma porta. Handles positivos são opacos, exclusivos desta biblioteca/execução, nunca reutilizados (máximo 1.024 abertos). Verifique resultados negativos antes de usar tamanhos/handles. Intervalos inválidos no banco interrompem a execução, em vez de um erro comum de I/O.

## API específica

Todas as assinaturas retornam `int`. Resultados negativos seguem a tabela de erros.

| Assinatura | Retorno em caso de sucesso |
| --- | --- |
| `func int udp_bind(address: int, length: int)` | Handle UDP associado positivo. |
| `func int udp_connect(handle: int, address: int, length: int)` | 0; configura destino padrão e filtra remetentes. |
| `func int udp_send(handle: int, offset: int, length: int)` | Bytes do datagrama enviados ao destino conectado. |
| `func int udp_recv(handle: int, offset: int, capacity: int)` | Quantidade de bytes do datagrama; remetente descartado. |
| `func int udp_send_to(handle: int, offset: int, length: int, descriptor: int)` | Bytes do datagrama enviados ao destino do descritor. |
| `func int udp_recv_from(handle: int, offset: int, capacity: int, descriptor: int)` | Bytes do datagrama; grava endereço do remetente na saída do descritor. |
| `func int udp_peek(handle: int, offset: int, capacity: int)` | Bytes do datagrama sem consumi-lo. |
| `func int udp_set_broadcast(handle: int, enabled: int)` | 0; habilita/desabilita broadcast IPv4 (0/1). |
| `func int udp_broadcast(handle: int)` | 0/1; estado de broadcast. |
| `func int udp_join_multicast_v4(handle: int, group: int, interface: int)` | 0; entra no grupo multicast IPv4 pela interface. |
| `func int udp_leave_multicast_v4(handle: int, group: int, interface: int)` | 0; sai do grupo multicast IPv4 pela interface. |
| `func int udp_join_multicast_v6(handle: int, group: int, length: int, interface: int)` | 0; entra no grupo literal do banco usando índice de interface do SO. |
| `func int udp_leave_multicast_v6(handle: int, group: int, length: int, interface: int)` | 0; sai do grupo literal do banco usando índice de interface do SO. |
| `func int udp_set_multicast_loop_v4(handle: int, enabled: int)` | 0; configura loopback multicast IPv4 (0/1). |
| `func int udp_multicast_loop_v4(handle: int)` | 0/1; loopback multicast IPv4. |
| `func int udp_set_multicast_loop_v6(handle: int, enabled: int)` | 0; configura loopback multicast IPv6 (0/1). |
| `func int udp_multicast_loop_v6(handle: int)` | 0/1; loopback multicast IPv6. |
| `func int udp_set_multicast_ttl_v4(handle: int, ttl: int)` | 0; limite de saltos multicast IPv4, 0..255. |
| `func int udp_multicast_ttl_v4(handle: int)` | TTL multicast IPv4. |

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

UDP preserva fronteiras de datagrama, sem garantia de entrega, ordem ou unicidade. `udp_connect` configura um destino padrão, não um handshake; `udp_send` requer destino conectado. `udp_recv` também funciona no socket associado sem conexão, descartando o remetente. Zero é um datagrama vazio válido, não EOF. O serviço usa um buffer interno de 65.535 bytes contra truncamento silencioso. Se a capacidade é insuficiente, retorna -6 e não altera dados/endereço/descritor. `udp_recv`/ `udp_recv_from` consomem o datagrama; `udp_peek` não.

Timeouts: 0 infinito, ou 1..86.400.000 ms. O connect TCP compartilha o orçamento entre endereços resolvidos (DNS pode bloquear separadamente). A espera por accept usa polling com pausa de até 2 ms. O timeout de leitura/escrita é por operação de I/O do SO, não um prazo total para read_exact/write_all. Modo não bloqueante prevalece sobre timeouts e retorna -5 quando a operação bloquearia; -4 indica tempo limite. A clonagem mantém o endpoint e as opções compartilhadas; fechar um alias não fecha os outros.

## Descritor de endereço do datagrama

O descritor de `udp_send_to`/ `udp_recv_from` ocupa 16 bytes: dois inteiros i64 little-endian, primeiro o offset do endereço e depois o comprimento/capacidade. No envio, o segundo campo contém o comprimento UTF-8 do destino. Na recepção, contém a capacidade e é substituído pelo comprimento real do endereço de origem em sucesso. Restaure a capacidade antes de reutilizar o descritor. As três regiões (dados, endereço e descritor) não podem se sobrepor. Use `buffer_write_i64` e `buffer_read_i64`, não ponteiros.

## Multicast IPv4/IPv6

O grupo IPv4 e a interface são números u32 na ordem natural de rede: 239.255.0.1 = 4026466305, 127.0.0.1 = 2130706433; interface 0 deixa o SO escolher. Para IPv6, grave o literal sem colchetes (ex.: `ff02::114`) no banco e passe seu offset, seu tamanho e o índice da interface do SO (0 seleciona a padrão). O grupo precisa ser multicast. Bind, adesão e opções dependem da família de endereço e da interface. O exemplo só ingressa e sai de um grupo local; não envia pacotes.

```mika
import { buffer_write_text } from @buffer
import { udp_bind, udp_join_multicast_v4, udp_leave_multicast_v4, udp_set_multicast_loop_v4, udp_set_multicast_ttl_v4, socket_close } from @udp

func main() {
    n = buffer_write_text(0,"0.0.0.0:0")
    socket = udp_bind(0,n)
    if socket <= 0 { println(socket) return }
    println(udp_set_multicast_loop_v4(socket,1))
    println(udp_set_multicast_ttl_v4(socket,1))
    joined = udp_join_multicast_v4(socket,4026466305,2130706433)
    println(joined)
    if joined == 0 { println(udp_leave_multicast_v4(socket,4026466305,2130706433)) }
    socket_close(socket)
    return
}
```

## Exemplo local executável

Salve como `udp_example.mika`. O exemplo usa dois sockets locais e a porta escolhida pelo SO; não acessa serviços externos. As duas verificações imprimem `true` em sucesso.

```mika
import { buffer_write_text, buffer_set, buffer_get, buffer_write_i64, buffer_read_i64 } from @buffer
import { udp_bind, local_addr, udp_send_to, udp_recv_from, read_timeout, socket_close } from @udp

func main() {
    n = buffer_write_text(0,"127.0.0.1:0")
    sender = udp_bind(0,n)
    receiver = udp_bind(0,n)
    if sender <= 0 || receiver <= 0 {
        if sender > 0 { socket_close(sender) }
        if receiver > 0 { socket_close(receiver) }
        println(false)
        return
    }
    address_len = local_addr(receiver,100,64)
    if address_len > 0 {
        read_timeout(receiver,1000)
        buffer_write_i64(200,100)
        buffer_write_i64(208,address_len)
        buffer_set(300,0)
        buffer_set(301,255)
        buffer_set(302,128)
        sent = udp_send_to(sender,300,3,200)
        buffer_write_i64(400,500)
        buffer_write_i64(408,64)
        received = udp_recv_from(receiver,600,16,400)
        source_len = buffer_read_i64(408)
        println(sent == 3 && received == 3 && source_len > 0)
        println(buffer_get(600) == 0 && buffer_get(601) == 255 && buffer_get(602) == 128)
    }
    socket_close(sender)
    socket_close(receiver)
    return
}
```

## Executar nos backends

```sh
astra run udp_example.mika
astra run --owned udp_example.mika
astra jit udp_example.mika
astra native-services udp_example.mika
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

UDP não é QUIC; não oferece confiabilidade, criptografia ou streams. Para isso use [QUIC](native_services_quic.md). Não expõe raw sockets, event loop assíncrono, opções arbitrárias do SO nem resolução DNS personalizada. O SO controla as portas, roteamento e permissões.

[Contrato de baixo nível, operações 100..142](native_services_net.md).

## Uso com Buffer

Veja as funções que recebem strings e objetos Buffer em [@net](native_services_net.md), sem offsets manuais.
