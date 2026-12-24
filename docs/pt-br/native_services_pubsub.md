# @pubsub — Publicação e assinatura TCP por tópicos

[English](../en/native_services_pubsub.md)

`@pubsub` é uma biblioteca publish/subscribe TCP local real, inspirada no PUB/SUB do ZeroMQ. Um publisher abre socket em loopback e um worker nativo aceita clientes, processa mensagens de assinatura/cancelamento e distribui publicações binárias enquadradas aos subscribers correspondentes. Publishers e subscribers podem rodar em processos separados. O transporte é o protocolo TCP enquadrado e limitado Mikasa (MPS1), **não ZMTP nem compatível no fio com ZeroMQ**. Não usa mensagens simuladas em memória, broker externo ou tradução de fonte para Rust.

Use `import { ... } from @pubsub` para a biblioteca reservada (nome canônico `native_pubsub`). Use `@buffer` para gravar UTF-8, dados binários e descritores i64 little-endian. O banco possui 1 MiB por execução; deslocamentos e comprimentos são quantidades de bytes `int` com sinal. Intervalos inválidos causam erro fatal antes de acesso; retornos negativos são falhas previstas. Handles positivos pertencem apenas ao runtime que os cria; não são descritores do sistema e não são reutilizados.

## API orientada a objetos (recomendada)

`Publisher::bind(address: &str) -> Publisher` e `Subscriber::connect(address: &str, timeout_ms: int) -> Subscriber` criam **recursos TCP reais e independentes**. Cada instância guarda seu próprio identificador verificado pelo runtime; copiar um objeto cria apenas outro alias do mesmo identificador, e fechar qualquer cópia invalida todas. Confira `status()` ou `valid()` após construir. Feche explicitamente; o encerramento do runtime é a limpeza final, não RAII por objeto.

| Método de Publisher | Resultado |
| --- | --- |
| `status() -> int` / `valid() -> bool` | 0 / true se o identificador está utilizável; erro original de bind ou identificador vencido |
| `subscribers() -> int` | Quantidade de peers com assinaturas ou erro negativo |
| `localInto(output: Buffer) -> int` | Bytes UTF-8 do endereço local real; trunca a saída no sucesso |
| `publish(topic: &str, text: &str) -> int` | Número de peers correspondentes enfileirados |
| `publishBuffer(topic: &str, payload: Buffer) -> int` | Conteúdo binário |
| `publishBytes(topic: Buffer, payload: Buffer) -> int` | Tópico e conteúdo binários |
| `close() -> int` | 0 ao fechar; -2 para identificador vencido |

| Método de Subscriber | Resultado |
| --- | --- |
| `status() -> int` / `valid() -> bool` | 0 / true para socket registrado; erro original de conexão ou identificador vencido. Não testa se o peer remoto está vivo. |
| `subscribe(prefix: &str, timeout_ms: int) -> int` | 0 após confirmar a assinatura |
| `unsubscribe(prefix: &str, timeout_ms: int) -> int` | 0 após confirmar a remoção |
| `subscribeBuffer(prefix: Buffer, timeout_ms: int) -> int` | Prefixo binário |
| `unsubscribeBuffer(prefix: Buffer, timeout_ms: int) -> int` | Remove prefixo binário |
| `receiveInto(topic: Buffer, payload: Buffer, timeout_ms: int) -> PubSubReceived` | `status` 1 no sucesso, -4 timeout, -6 capacidade insuficiente com tamanhos necessários, demais erros negativos |
| `localInto(output: Buffer) -> int` / `peerInto(output: Buffer) -> int` | Bytes dos endereços local e remoto; trunca no sucesso |
| `close() -> int` | 0 ao fechar; -2 para identificador vencido |

`PubSubReceived` contém `status`, `topic_len` e `payload_len` (todos int). Quem chama possui os Buffers fornecidos e deve liberá-los. Receber com êxito reduz os dois Buffers ao tamanho real da mensagem; aloque outros grandes o suficiente para nova mensagem maior. Em caso de erro, as saídas não são alteradas. Erros de socket podem invalidar um assinante mesmo quando o endereço do socket registrado ainda está disponível.

Exemplo executável com múltiplas instâncias independentes: [`pubsub_classes.mika`](../../examples/native/pubsub_classes.mika).

```sh
astra run examples/native/pubsub_classes.mika
astra run --owned examples/native/pubsub_classes.mika
astra jit examples/native/pubsub_classes.mika
astra native-services examples/native/pubsub_classes.mika
```

## Execução

```sh
astra run examples/native/service_pubsub_loopback.mika
astra run --owned examples/native/service_pubsub_loopback.mika
astra jit examples/native/service_pubsub_loopback.mika
astra native-services examples/native/service_pubsub_loopback.mika
mikasa vm native-services examples/native/service_pubsub_loopback.mika
```

Disponível na VM Astra, VM com ownership verificado, JIT Cranelift com recurso `jit` e AOT x86-64 PE/ELF real e verificado por `native-services`. O AOT executa código de máquina com um acompanhante nativo de sockets, não fallback para interpretador. Serviços em AOT não são executáveis independentes; `--wsl` executa ELF com rede no host Windows. Dê acesso ao I/O nativo do host apenas a programas confiáveis. O worker publisher pertence ao runtime de serviços; o programa não pode compartilhar o banco com workers nativos. Consulte [serviços nativos compartilhados](native-services.md).

## API completa

| Op | Assinatura pública | Retorno em sucesso |
| ---: | --- | --- |
| 780 | `func int pubsub_bind(address: int, length: int)` | Abre publisher TCP em loopback; handle positivo |
| 781 | `func int pubsub_connect(address: int, length: int, timeout_ms: int)` | Conecta subscriber TCP; handle positivo |
| 782 | `func int pubsub_subscribe(handle: int, prefix: int, length: int, timeout_ms: int)` | Assina prefixo de bytes e aguarda ACK do publisher → 0 |
| 783 | `func int pubsub_unsubscribe(handle: int, prefix: int, length: int, timeout_ms: int)` | Cancela assinatura de prefixo exato e aguarda ACK → 0 |
| 784 | `func int pubsub_publish(handle: int, topic: int, length: int, descriptor: int)` | Publica tópico/dados binários; quantidade de peers correspondentes enfileirados |
| 785 | `func int pubsub_recv(handle: int, descriptor: int, timeout_ms: int)` | Recebe uma mensagem completa; 1 em caso de sucesso |
| 786 | `func int pubsub_local_addr(handle: int, offset: int, capacity: int)` | Copia endereço local do socket; comprimento em bytes |
| 787 | `func int pubsub_subscribers(handle: int)` | Número de peers conectados ao publisher com pelo menos uma assinatura |
| 788 | `func int pubsub_close(handle: int)` | Fecha publisher/subscriber → 0 |
| 789 | `func int pubsub_peer_addr(handle: int, offset: int, capacity: int)` | Copia endereço remoto do subscriber conectado; comprimento em bytes |

## Correspondência de tópicos e entrega

- Abra um publisher em loopback numérico `127.0.0.1:PORTA` ou `[::1]:PORTA`; porta 0 escolhe uma porta efêmera. `pubsub_local_addr` retorna o endpoint real. Conecte subscriber em outra execução ou na mesma. Sem DNS, interfaces públicas/wildcard, autenticação ou transporte criptografado: somente loopback; usuários locais não confiáveis podem acessar o endpoint aberto.
- Assine **prefixos binários**, não curingas ou filtros MQTT. Prefixo `news/` corresponde a `news/weather`, mas não a `other/news`. Prefixo vazio corresponde a todos os tópicos, inclusive vazios. Dois prefixos correspondentes entregam apenas uma cópia. Assinatura duplicada e cancelamento de assinatura ausente são idempotentes. O publisher confirma mensagens de controle; uma assinatura bem-sucedida confirma prontidão para publicações posteriores, sem replay de mensagens anteriores.
- `pubsub_publish` retorna quantidade de filas de subscribers correspondentes que aceitaram o frame, não confirmação de entrega. Pode retornar 0. Saída por peer é ordenada pelo TCP; sem durabilidade, histórico, confirmação de entrega, reconexão automática ou retransmissão no nível de aplicação. Um peer lento cuja fila limitada enche é desconectado em vez de bloquear outros peers. Subscriber com cancelamento confirmado ainda pode ler publicações enfileiradas antes do ACK. Publicações posteriores não correspondem mais ao prefixo removido, salvo se outro prefixo corresponder.

## Descritores binários

Para publicar, passe deslocamento/comprimento do tópico e descritor de 16 bytes, dois campos i64 com sinal em little-endian (use `buffer_write_i64`). Tópicos e prefixos aceitam bytes binários arbitrários, inclusive NUL interno, e podem ser vazios (máximo 256 bytes). Payloads de 0 a 65.536 bytes.

| Posição no descritor | Campo |
| ---: | --- |
| +0 | Deslocamento do payload no banco |
| +8 | Comprimento do payload em bytes |

Para receber, construa descritor de 48 bytes com seis campos i64 com sinal em little-endian:

| Posição no descritor | Campo |
| ---: | --- |
| +0 | Deslocamento do destino do tópico |
| +8 | Capacidade do destino do tópico |
| +16 | Deslocamento do destino do payload |
| +24 | Capacidade do destino do payload |
| +32 | Comprimento real do tópico em bytes (saída) |
| +40 | Comprimento real do payload em bytes (saída) |

As regiões de destino não podem se sobrepor entre si nem ao descritor. Em caso de sucesso `pubsub_recv` retorna 1, escreve os dois comprimentos e copia a mensagem completa (inclusive payload vazio). Em -6, os comprimentos são escritos, mas nenhum destino é alterado; a mensagem permanece pendente até leitura posterior com capacidade suficiente. Timeout -4 não consome frame incompleto; uma chamada posterior pode continuar. Leia comprimentos com `buffer_read_i64`. Endereços, tópicos e payloads não acrescentam NUL.

## Exemplo real com múltiplos subscribers em loopback

O [exemplo executável](../../examples/native/service_pubsub_loopback.mika) abre publisher TCP real em porta efêmera e três sockets subscriber, verifica duas assinaturas correspondentes e um subscriber filtrado, demonstra payload binário com tentativa novamente após capacidade insuficiente, cancelamento, prefixo/payload vazio, timeout e limpeza. Todas as 26 linhas devem imprimir `true`.

```mika
// Real local TCP PUB/SUB; three subscriber sockets with topic-prefix filters.
import { buffer_write_text, buffer_write_i64, buffer_read_i64, buffer_get, buffer_set } from @buffer
import { pubsub_bind, pubsub_connect, pubsub_subscribe, pubsub_unsubscribe, pubsub_publish, pubsub_recv, pubsub_local_addr, pubsub_subscribers, pubsub_close } from @pubsub

func int receive(handle: int, capacity: int, timeout: int) {
    buffer_write_i64(1024,2048)
    buffer_write_i64(1032,256)
    buffer_write_i64(1040,4096)
    buffer_write_i64(1048,capacity)
    return pubsub_recv(handle,1024,timeout)
}

func main() {
    addr_len = buffer_write_text(0,"127.0.0.1:0")
    publisher = pubsub_bind(0,addr_len)
    println(publisher > 0)
    if publisher <= 0 { return }
    bound = pubsub_local_addr(publisher,0,128)
    a = pubsub_connect(0,bound,2000)
    b = pubsub_connect(0,bound,2000)
    c = pubsub_connect(0,bound,2000)
    println(a > 0 && b > 0 && c > 0)
    if a <= 0 || b <= 0 || c <= 0 { return }
    news = buffer_write_text(128,"news/")
    weather = buffer_write_text(160,"news/weather")
    other = buffer_write_text(192,"other/")
    println(pubsub_subscribe(a,128,news,2000) == 0)
    println(pubsub_subscribe(b,160,weather,2000) == 0)
    println(pubsub_subscribe(c,192,other,2000) == 0)
    println(pubsub_subscribers(publisher) == 3)
    buffer_set(256,0)
    buffer_set(257,255)
    buffer_set(258,17)
    buffer_write_i64(512,256)
    buffer_write_i64(520,3)
    println(pubsub_publish(publisher,160,weather,512) == 2)
    println(receive(a,2,2000) == -6)
    println(buffer_read_i64(1064) == 3)
    println(receive(a,3,2000) == 1)
    println(buffer_read_i64(1056) == weather && buffer_get(4096) == 0 && buffer_get(4097) == 255 && buffer_get(4098) == 17)
    println(receive(b,3,2000) == 1)
    println(receive(c,3,50) == -4)
    println(pubsub_unsubscribe(a,128,news,2000) == 0)
    println(pubsub_publish(publisher,160,weather,512) == 1)
    println(receive(b,3,2000) == 1)
    println(receive(a,3,50) == -4)
    println(pubsub_subscribe(c,0,0,2000) == 0)
    buffer_write_i64(520,0)
    misc = buffer_write_text(128,"misc")
    println(pubsub_publish(publisher,128,misc,512) == 1)
    println(receive(c,0,2000) == 1 && buffer_read_i64(1064) == 0)
    println(pubsub_close(publisher) == 0)
    println(receive(b,3,2000) == -9)
    println(pubsub_close(a) == 0)
    println(pubsub_close(b) == 0)
    println(pubsub_close(c) == 0)
    println(pubsub_close(c) == -2)
}
```

## Limites, erros e limpeza

Timeouts de conexão, assinatura, cancelamento e recepção vão de 1 a 60.000 ms, nunca infinito. Assinatura/cancelamento compartilham um prazo entre escrita de controle e ACK, preservando publicações que cheguem antes. Timeout de controle ou falha de transporte invalida o subscriber, pois eventual ACK atrasado seria ambíguo; feche, reconecte e assine novamente. Timeout normal de recepção permite tentar novamente sem perder bytes parciais. Use `pubsub_close` tanto para publisher quanto subscribers; fechar publisher aguarda o worker e fecha conexões, e a destruição do runtime libera handles pendentes. O worker do listener realiza apenas operações não bloqueantes e limitadas. Limites por runtime: 64 handles totais e no máximo 4 publishers. Cada publisher suporta até 32 peers TCP, 32 prefixos diferentes por peer, até 32 frames e 256 KiB em fila por peer; a caixa de entrada do subscriber durante ACK usa os mesmos limites de frames/bytes. Exceder recurso falha explicitamente ou desconecta peer lento em vez de simular mensagens.

| Código | Significado |
| ---: | --- |
| -1 | Outra falha do sistema/runtime |
| -2 | Handle inválido ou tipo errado |
| -3 | Entrada, endpoint, timeout ou regiões de recepção sobrepostas inválidos |
| -4 | Timeout |
| -6 | Capacidade de destino insuficiente |
| -7 | Conexão recusada |
| -8 | Endereço indisponível/em uso |
| -9 | Desconectado ou subscriber invalidado |
| -10 | Permissão negada |
| -11 | Limite de endpoints/assinaturas/fila |
| -12 | Frame/protocolo inválido |

Intervalos físicos inválidos causam erro fatal separadamente. Capacidades de destino não incluem NUL. Conexão valida somente loopback numérico. Protocolo destinado a aplicativos locais confiáveis; sem interoperabilidade ZMTP, sockets Unix/IPC, autenticação/TLS de rede, descoberta de peers, REQ/REP, router/dealer, persistência ou QoS.

## Enquadramento de rede (MPS1)

Cabeçalho de 11 bytes: quatro bytes ASCII `MPS1`, tipo u8, comprimento do tópico u16 big-endian, comprimento do payload u32 big-endian; depois bytes do tópico seguidos dos bytes do payload. Tipos: 1 assinatura (tópico é prefixo binário, payload vazio), 2 cancelamento (idem), 3 publicação (tópico e payload), 4 ACK (sem tópico e um byte de status: 0 aceito, 1 limite de assinaturas). O publisher valida enquadramento e fecha conexões malformadas; aceita dos subscribers apenas tipos de controle. O subscriber valida publicação/ACK antes de alocar. Descritores little-endian são separados do cabeçalho de rede big-endian.

Veja [testes do runtime nativo](../../crates/astra-vm/src/native_services/pubsub.rs) e [teste CLI dos backends](../../crates/astra-vm/tests/native_pubsub_cli.rs). Bibliotecas relacionadas: [TCP/UDP](native_services_net.md), [MQTT](native_services_mqtt.md), [QUIC](native_services_quic.md), [TLS](native_services_tls.md).

## API gerenciada

As funções a seguir recebem strings ou objetos Buffer gerenciados. Os dados são reduzidos ao tamanho real somente após recebimento bem-sucedido; mantenha os códigos de erro e confira a capacidade para reuso.

`PubSubReceived { status: int, topic_len: int, payload_len: int }`

- `int pubsub_bind_on(address: &str)`
- `int pubsub_connect_to(address: &str, timeout_ms: int)`
- `int pubsub_subscribe_to(handle: int, prefix: &str, timeout_ms: int)`
- `int pubsub_unsubscribe_from(handle: int, prefix: &str, timeout_ms: int)`
- `int pubsub_subscribe_buffer(handle: int, prefix: Buffer, timeout_ms: int)`
- `int pubsub_publish_buffer(handle: int, topic: &str, payload: Buffer)`
- `int pubsub_publish_bytes(handle: int, topic: Buffer, payload: Buffer)`
- `int pubsub_local_into(handle: int, data: Buffer)`
- `int pubsub_peer_into(handle: int, data: Buffer)`
- `PubSubReceived pubsub_receive_into(handle: int, topic: Buffer, payload: Buffer, timeout_ms: int)`

Exemplo gerenciado:

```mika
import { Buffer } from @buffer
import { pubsub_bind_on, pubsub_local_into, pubsub_connect_to, pubsub_subscribe_to, pubsub_publish_buffer, pubsub_receive_into, pubsub_close } from @pubsub
func main() {
    publisher = pubsub_bind_on("127.0.0.1:0")
    address = Buffer::alloc(64)
    n = pubsub_local_into(publisher,address)
    address.truncate(n)
    subscriber = pubsub_connect_to(address.toString(),3000)
    println(subscriber > 0)
    println(pubsub_subscribe_to(subscriber,"news/",3000) == 0)
    message = Buffer::from("hello")
    println(pubsub_publish_buffer(publisher,"news/local",message) == 1)
    topic = Buffer::alloc(64)
    payload = Buffer::alloc(64)
    received = pubsub_receive_into(subscriber,topic,payload,3000)
    println(received.status == 1)
    println(topic.toString())
    println(payload.toString())
    message.free()
    address.free()
    topic.free()
    payload.free()
    status = pubsub_close(subscriber)
    println(status == 0 && pubsub_close(publisher) == 0)
}
```
