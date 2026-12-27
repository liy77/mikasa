# ABI compartilhado de rede dos serviços nativos (TCP e UDP)

[English](../en/native_services_net.md)

**Guias por biblioteca:** [TCP](native_services_tcp.md) · [UDP](native_services_udp.md) · [Serviços nativos](native-services.md).

Esta é a referência técnica de baixo nível usada pelo runtime compartilhado: VM interpretada, VM com ownership, JIT e AOT com broker. Não descreve os intrínsecos antigos de sockets do AOT freestanding. As funções públicas estão em `std/native_net.mika`; os aliases são `tcp` e `udp`. O backend deve verificar a capacidade de rede antes da chamada.

A tabela de sockets pertence a uma execução. Há no máximo 1.024 sockets abertos. Cada criação/accept bem-sucedido devolve um handle opaco positivo e estritamente crescente, nunca reutilizado. O recurso do SO é liberado ao fechar o último alias ou destruir o runtime. Não são expostos descritores nem ponteiros do sistema operacional.

Offsets e comprimentos são inteiros assinados de 64 bits, validados contra o banco binário de 1.048.576 bytes antes de acessar a memória. Intervalos inválidos interrompem a execução, em vez de retornar um erro comum de I/O. Endereços são strings UTF-8 host:porta sem NUL ou espaços; literais IPv6 usam colchetes, por exemplo `[::1]:9000`. DNS usa o resolvedor do SO. Endereços numéricos retornados usam o formato padrão de SocketAddr. Bind aceita endereços locais não especificados e porta 0 (SO escolhe a porta). Endereços de entrada têm limite de 1.024 bytes. Dados binários aceitam bytes arbitrários. Não existe terminador de string copiado.

## Tabela de operações

Cada chamada `native_service(op,a,b,c,d)` recebe o código de operação e quatro argumentos i64 nesta ordem. Argumentos não usados são zero. Resultado negativo indica falha. Saída de endereço não altera o destino quando a capacidade é insuficiente.

| Op | Nome | Argumentos a,b,c,d | Resultado de sucesso |
| ---: | --- | --- | --- |
| 100 | Conectar TCP | offset endereço, tamanho, timeout ms, 0 | handle TCP |
| 101 | Escutar TCP | offset endereço, tamanho, 0, 0 | handle listener |
| 102 | Aceitar TCP | listener, timeout ms, 0, 0 | handle TCP conectado |
| 103 | Ler TCP | handle, offset dados, tamanho máximo, 0 | bytes; 0 EOF/pedido vazio |
| 104 | Escrever TCP | handle, offset dados, tamanho, 0 | bytes escritos |
| 105 | Encerrar TCP | handle, 0 leitura / 1 escrita / 2 ambos, 0, 0 | 0 |
| 106 | Fechar socket | handle, 0, 0, 0 | 0 |
| 107 | Endereço local | handle, offset saída, capacidade, 0 | bytes do endereço |
| 108 | Endereço remoto | handle TCP/UDP conectado, offset saída, capacidade, 0 | bytes do endereço |
| 109 | Timeout de leitura | handle TCP/UDP, timeout ms, 0, 0 | 0 |
| 110 | Timeout de escrita | handle TCP/UDP, timeout ms, 0, 0 | 0 |
| 111 | Configurar TCP_NODELAY | handle TCP, 0 falso / 1 verdadeiro, 0, 0 | 0 |
| 112 | Associar UDP | offset endereço, tamanho, 0, 0 | handle UDP |
| 113 | Conectar UDP | handle UDP, offset endereço, tamanho, 0 | 0 |
| 114 | Enviar UDP | handle UDP, offset dados, tamanho, 0 | bytes do datagrama enviados |
| 115 | Receber UDP | handle UDP, offset dados, capacidade, 0 | bytes do datagrama |
| 116 | UDP send_to | handle UDP, offset dados, tamanho, offset descritor | bytes do datagrama enviados |
| 117 | UDP recv_from | handle UDP, offset dados, capacidade, offset descritor | bytes do datagrama |
| 118 | Configurar broadcast UDP | handle UDP, 0 falso / 1 verdadeiro, 0, 0 | 0 |
| 119 | Configurar TTL IP | handle, 1..255, 0, 0 | 0 |
| 120 | TCP peek | handle, offset dados, tamanho máximo, 0 | bytes |
| 121 | UDP peek | handle, offset dados, capacidade, 0 | bytes do datagrama |
| 122 | Modo não bloqueante | handle TCP/UDP/listener, 0 falso / 1 verdadeiro, 0, 0 | 0 |
| 123 | Resolver DNS/endereço numérico | offset entrada, tamanho, offset saída, capacidade | bytes dos endereços numéricos separados por nova linha |
| 124 | Consultar TTL IP | handle, 0, 0, 0 | TTL |
| 125 | Consultar TCP_NODELAY | handle TCP, 0, 0, 0 | 0/1 |
| 126 | Consultar broadcast UDP | handle UDP, 0, 0, 0 | 0/1 |
| 127 | Clonar socket | handle, 0, 0, 0 | novo handle alias |
| 128 | TCP write_all | handle TCP, offset dados, tamanho, 0 | tamanho |
| 129 | TCP read_exact | handle TCP, offset dados, tamanho, 0 | tamanho |
| 130 | Consultar e limpar erro pendente | handle, 0, 0, 0 | 0 sem erro pendente ou erro negativo mapeado |
| 131 | Entrar multicast IPv4 | handle UDP, grupo IPv4 u32, interface IPv4 u32, 0 | 0 |
| 132 | Sair multicast IPv4 | handle UDP, grupo IPv4 u32, interface IPv4 u32, 0 | 0 |
| 133 | Entrar multicast IPv6 | handle UDP, offset grupo UTF-8, tamanho, índice interface u32 | 0 |
| 134 | Sair multicast IPv6 | handle UDP, offset grupo UTF-8, tamanho, índice interface u32 | 0 |
| 135 | Configurar loop multicast IPv4 | handle UDP, 0/1, 0, 0 | 0 |
| 136 | Consultar loop multicast IPv4 | handle UDP, 0, 0, 0 | 0/1 |
| 137 | Configurar loop multicast IPv6 | handle UDP, 0/1, 0, 0 | 0 |
| 138 | Consultar loop multicast IPv6 | handle UDP, 0, 0, 0 | 0/1 |
| 139 | Configurar TTL multicast IPv4 | handle UDP, 0..255, 0, 0 | 0 |
| 140 | Consultar TTL multicast IPv4 | handle UDP, 0, 0, 0 | TTL |
| 141 | Consultar timeout de leitura | handle TCP/UDP, 0, 0, 0 | milissegundos, 0 infinito |
| 142 | Consultar timeout de escrita | handle TCP/UDP, 0, 0, 0 | milissegundos, 0 infinito |

## Descritor de datagrama

O descritor de UDP send_to/recv_from ocupa exatamente 16 bytes no banco: dois campos i64 little-endian, offset do buffer de endereço e comprimento/capacidade. No send_to, o segundo campo informa o tamanho do texto de entrada. No recv_from, informa a capacidade da saída e é substituído pelo número real de bytes do endereço em sucesso. As regiões de dados, endereço e descritor não podem se sobrepor. O chamador deve restaurar a capacidade antes do próximo recv_from.

## Handles clonados, leitura e escrita

A operação 127 duplica um socket real do SO. Os aliases têm ciclos de vida independentes, compartilham o endpoint e as configurações de socket, incluindo timeouts e modo não bloqueante. Fechar um não fecha os demais. Shutdown afeta toda a conexão.

As operações 128/129 usam os loops bloqueantes padrão write_all/read_exact e retornam o comprimento solicitado em sucesso. Rejeitam o modo não bloqueante. Timeouts são por operação de I/O do SO, não um prazo agregado; um peer que progride pode mantê-las ativas por mais tempo que o timeout. Em retorno negativo já pode ter havido envio ou leitura parcial no buffer; a contagem é desconhecida. Não repita cegamente o mesmo intervalo. EOF prematuro em read_exact retorna -9. Prefira leitura/escrita parcial para obter a contagem exata de progresso.

TCP é um fluxo de bytes, que pode transferir menos bytes que o pedido. UDP preserva fronteiras de datagramas. Um buffer interno de 65.535 bytes evita truncamento silencioso. Datagrama maior que a capacidade devolve -6 sem modificar dados, endereço ou descritor; receive consome o datagrama, peek não. Comprimento zero é um datagrama legítimo, não EOF. UDP receive/peek também funcionam num socket associado sem conexão, descartando o endereço do remetente.

## Multicast

Os números de grupo/interface IPv4 representam o endereço IPv4 na ordem natural de rede (por exemplo 127.0.0.1 = 2130706433). Interface 0 permite escolher a interface do SO. Grupo IPv6 é um literal sem colchetes e o índice separado é o índice de interface do SO (0 seleciona a padrão). O grupo precisa ser multicast. Bind e conexão usam as operações UDP já descritas. Roteamento, entrega, associação e disponibilidade das opções dependem do SO e da interface. Não é necessário enviar pacotes para entrar ou sair do grupo.

## Timeouts

Aceitam 0 infinito (limpa timeout configurado) ou 1..86.400.000 milissegundos. Tentativas de conexão compartilham o tempo entre os endereços resolvidos, mas o DNS do SO pode bloquear independentemente desse prazo. Modo não bloqueante prevalece e retorna -5 se a operação bloquearia. Accept do listener usa accept não bloqueante do SO e pausa de até 2 ms em loop enquanto aguarda; streams aceitos começam bloqueantes. Opções dependem do suporte de SO e família de endereço.

## Códigos de erro

| Resultado | Significado |
| ---: | --- |
| -1 | Outro erro de SO ou DNS |
| -2 | Handle desconhecido/fechado ou tipo de socket errado |
| -3 | Entrada inválida (timeout, booleano, endereço, sobreposição) |
| -4 | Tempo limite excedido |
| -5 | Operação bloquearia (socket não bloqueante) |
| -6 | Capacidade de saída ou datagrama insuficiente |
| -7 | Conexão recusada |
| -8 | Endereço indisponível ou em uso |
| -9 | Conexão fechada/reiniciada/não conectada, pipe quebrado ou EOF prematuro |
| -10 | Permissão negada pelo SO |
| -11 | Limite de handles ou esgotamento dos IDs |

## Limites e testes

Não implementa TLS, resolvedor DNS personalizado, event loop assíncrono, raw sockets, Unix-domain sockets, descritores arbitrários ou opções arbitrárias de SO. [TLS](native_services_tls.md), [MQTT](native_services_mqtt.md), [QUIC](native_services_quic.md) e [HTTP](native_services_http.md) são bibliotecas separadas. Segurança e autorizações de rede são responsabilidade do backend chamador, não deste ABI.

Os testes de runtime utilizam localhost: IPv4 e IPv6 quando disponível, múltiplos handles, bind/listen/accept, UDP conectado e não conectado, DNS localhost, dados binários, truncamento, shutdown, erros, timeouts, modo não bloqueante, aliases clonados e associação multicast em interfaces locais. Não contatam serviços externos.

Consulte os guias [TCP](native_services_tcp.md) e [UDP](native_services_udp.md) para assinaturas públicas, exemplos executáveis e operações de biblioteca.

## Assinaturas públicas

As bibliotecas [TCP](native_services_tcp.md) e [UDP](native_services_udp.md) também detalham os exemplos e retornos por protocolo.

- `func int tcp_connect(address: int, length: int, timeout_ms: int)`
- `func int tcp_listen(address: int, length: int)`
- `func int tcp_accept(listener: int, timeout_ms: int)`
- `func int tcp_read(handle: int, offset: int, length: int)`
- `func int tcp_write(handle: int, offset: int, length: int)`
- `func int tcp_shutdown(handle: int, mode: int)`
- `func int socket_close(handle: int)`
- `func int local_addr(handle: int, offset: int, capacity: int)`
- `func int peer_addr(handle: int, offset: int, capacity: int)`
- `func int read_timeout(handle: int, timeout_ms: int)`
- `func int write_timeout(handle: int, timeout_ms: int)`
- `func int tcp_set_nodelay(handle: int, enabled: int)`
- `func int udp_bind(address: int, length: int)`
- `func int udp_connect(handle: int, address: int, length: int)`
- `func int udp_send(handle: int, offset: int, length: int)`
- `func int udp_recv(handle: int, offset: int, capacity: int)`
- `func int udp_send_to(handle: int, offset: int, length: int, descriptor: int)`
- `func int udp_recv_from(handle: int, offset: int, capacity: int, descriptor: int)`
- `func int udp_set_broadcast(handle: int, enabled: int)`
- `func int socket_set_ttl(handle: int, ttl: int)`
- `func int tcp_peek(handle: int, offset: int, capacity: int)`
- `func int udp_peek(handle: int, offset: int, capacity: int)`
- `func int socket_nonblocking(handle: int, enabled: int)`
- `func int resolve(address: int, length: int, offset: int, capacity: int)`
- `func int socket_ttl(handle: int)`
- `func int tcp_nodelay(handle: int)`
- `func int udp_broadcast(handle: int)`
- `func int socket_clone(handle: int)`
- `func int tcp_write_all(handle: int, offset: int, length: int)`
- `func int tcp_read_exact(handle: int, offset: int, length: int)`
- `func int socket_take_error(handle: int)`
- `func int udp_join_multicast_v4(handle: int, group: int, interface: int)`
- `func int udp_leave_multicast_v4(handle: int, group: int, interface: int)`
- `func int udp_join_multicast_v6(handle: int, group: int, length: int, interface: int)`
- `func int udp_leave_multicast_v6(handle: int, group: int, length: int, interface: int)`
- `func int udp_set_multicast_loop_v4(handle: int, enabled: int)`
- `func int udp_multicast_loop_v4(handle: int)`
- `func int udp_set_multicast_loop_v6(handle: int, enabled: int)`
- `func int udp_multicast_loop_v6(handle: int)`
- `func int udp_set_multicast_ttl_v4(handle: int, ttl: int)`
- `func int udp_multicast_ttl_v4(handle: int)`
- `func int socket_read_timeout(handle: int)`
- `func int socket_write_timeout(handle: int)`

## Helpers procedurais com Buffer (compatibilidade)

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

- `tcp_connect_to(address: &str, timeout_ms: int) -> int`
- `tcp_listen_on(address: &str) -> int`
- `tcp_read_into(handle: int, data: Buffer) -> int`
- `tcp_write_from(handle: int, data: Buffer) -> int`
- `tcp_write_all_from(handle: int, data: Buffer) -> int`
- `tcp_read_exact_into(handle: int, data: Buffer) -> int`
- `udp_bind_on(address: &str) -> int`
- `udp_connect_to(handle: int, address: &str) -> int`
- `udp_send_from(handle: int, data: Buffer) -> int`
- `udp_receive_into(handle: int, data: Buffer) -> int`
- `socket_local_into(handle: int, data: Buffer) -> int`
- `socket_peer_into(handle: int, data: Buffer) -> int`

```mika
import { Buffer } from @buffer
import { tcp_listen_on, socket_local_into, socket_close } from @net
func main() {
    listener = tcp_listen_on("127.0.0.1:0")
    addr = Buffer::alloc(64)
    n = socket_local_into(listener,addr)
    addr.truncate(n)
    println(addr.to_string())
    addr.free()
    status = socket_close(listener)
}
```

## Subfaixas de Buffer gerenciado sem fatia extra

`TcpSocket.read_into_at(buffer,index,count)`, `read_exact_into_at`, `write_from_at`,
`write_all_from_at` e `peek_into_at`, além de `UdpSocket.send_from_at`, `receive_into_at`
e `peek_into_at` em UDP conectado, transferem diretamente para uma subfaixa validada
de um Buffer existente, sem alocar uma fatia temporária ou copiar os bytes na aplicação; as cópias normais do SO e do transporte de serviços continuam existindo.
Faixas inválidas retornam -3 e buffers inválidos/encerrados retornam -2 antes de I/O.
Índices e contagens são de bytes, não caracteres; leitura/peek preservam bytes fora
da faixa. Leitura exata e escrita completa TCP preservam os timeouts e a semântica
de transferência parcial do socket; um erro posterior pode ocorrer após I/O parcial.
UDP mantém os limites de datagramas. Os métodos de Buffer inteiro usam as mesmas
validações. Veja o [exemplo loopback real](../../examples/native/network_ranges.mika).
