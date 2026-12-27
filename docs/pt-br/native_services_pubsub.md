# @pubsub — Publicação e assinatura TCP por tópicos

[English](../en/native_services_pubsub.md)

`@pubsub` é uma biblioteca publish/subscribe TCP local real, inspirada no PUB/SUB do ZeroMQ. Um publisher abre socket em loopback e um worker nativo aceita clientes, processa mensagens de assinatura/cancelamento e distribui publicações binárias enquadradas aos subscribers correspondentes. Publishers e subscribers podem rodar em processos separados. O transporte é o protocolo TCP enquadrado e limitado Mikasa (MPS1), **não ZMTP nem compatível no fio com ZeroMQ**. Não usa mensagens simuladas em memória, broker externo ou tradução de fonte para Rust.

Use `import { ... } from @pubsub` para a biblioteca reservada (nome canônico `native_pubsub`). Use `@buffer` para gravar UTF-8, dados binários e descritores i64 little-endian. O banco possui 1 MiB por execução; deslocamentos e comprimentos são quantidades de bytes `int` com sinal. Intervalos inválidos causam erro fatal antes de acesso; retornos negativos são falhas previstas. Handles positivos pertencem apenas ao runtime que os cria; não são descritores do sistema e não são reutilizados.

## Publique e receba texto sem Buffer

Use `address()` para descobrir o endereço de um publisher que escolheu uma porta livre. `next(timeout_ms)` e `receive_text(timeout_ms)` devolvem uma classe `PubSubMessage`: `status`, `topic_len` e `payload_len` são metadados; `topic()` e `payload()` devolvem texto. Não é preciso alocar nem liberar Buffer; use `message.close()` ao terminar. Cópias compartilham o mesmo resultado, e `valid()` passa a ser falso após fechar; os metadados permanecem disponíveis. Use `next_text(timeout_ms)` se só precisar do payload: devolve uma string e fecha o resultado automaticamente (string vazia também indica erro/timeout; para distinguir, use `next()`).

```mikasa
import { Publisher, Subscriber } from @pubsub

func main() {
    publisher = Publisher::bind("127.0.0.1:0")
    subscriber = Subscriber::connect(publisher.address(),2000)
    if subscriber.subscribe("news/",2000) == 0 && publisher.publish("news/local","hello") == 1 {
        message = subscriber.next(2000)
        if message.status == 1 {
            println("${message.topic()}: ${message.payload()}")
        }
        message.close()
    }
    subscriber.close()
    publisher.close();
}
```

O resultado 1 significa mensagem recebida (inclusive payload vazio); -4 significa timeout e -13 significa UTF-8 inválido. Neste último caso a mensagem foi consumida; use `receive_into` para preservar bytes binários. `local_address()` e `peer_address()` retornam texto; endereço vazio significa erro. A API de texto acima funciona no Rust com o mesmo núcleo de protocolo TCP, além de VM, VM owned, JIT e AOT com serviços. As operações binárias/ABI de Buffer abaixo continuam específicas do Astra.

## API orientada a objetos (recomendada)

`Publisher::bind(address: &str) -> Publisher` e `Subscriber::connect(address: &str, timeout_ms: int) -> Subscriber` criam **recursos TCP reais e independentes**. Cada instância guarda seu próprio identificador verificado pelo runtime; copiar um objeto cria apenas outro alias do mesmo identificador, e fechar qualquer cópia invalida todas. Confira `status()` ou `valid()` após construir. Feche explicitamente; o encerramento do runtime é a limpeza final, não RAII por objeto.

| Método de Publisher | Resultado |
| --- | --- |
| `status() -> int` / `valid() -> bool` | 0 / true se o identificador está utilizável; erro original de bind ou identificador vencido |
| `subscribers() -> int` | Quantidade de peers com assinaturas ou erro negativo |
| `address() -> str` / `local_address() -> str` | Endereço local como texto; vazio em caso de erro |
| `local_into(output: Buffer) -> int` | Bytes UTF-8 do endereço local real; trunca a saída no sucesso |
| `publish(topic: &str, text: &str) -> int` | Número de peers correspondentes enfileirados |
| `publish_buffer(topic: &str, payload: Buffer) -> int` | Conteúdo binário |
| `publish_bytes(topic: Buffer, payload: Buffer) -> int` | Tópico e conteúdo binários |
| `close() -> int` | 0 ao fechar; -2 para identificador vencido |

| Método de Subscriber | Resultado |
| --- | --- |
| `status() -> int` / `valid() -> bool` | 0 / true para socket registrado; erro original de conexão ou identificador vencido. Não testa se o peer remoto está vivo. |
| `subscribe(prefix: &str, timeout_ms: int) -> int` | 0 após confirmar a assinatura |
| `unsubscribe(prefix: &str, timeout_ms: int) -> int` | 0 após confirmar a remoção |
| `subscribe_buffer(prefix: Buffer, timeout_ms: int) -> int` | Prefixo binário |
| `unsubscribe_buffer(prefix: Buffer, timeout_ms: int) -> int` | Remove prefixo binário |
| `next_text(timeout_ms: int) -> str` | Somente o texto do payload; libera o resultado automaticamente, vazio no erro/timeout |
| `receive_text(timeout_ms: int) -> PubSubMessage` / `next(timeout_ms: int)` | Mensagem gerenciada com metadados, status 1 / timeout -4 / UTF-8 inválido -13 |
| `local_address() -> str` / `peer_address() -> str` | Endereço local/remoto como texto |
| `receive_into(topic: Buffer, payload: Buffer, timeout_ms: int) -> PubSubReceived` | `status` 1 no sucesso, -4 timeout, -6 capacidade insuficiente com tamanhos necessários, demais erros negativos |
| `local_into(output: Buffer) -> int` / `peer_into(output: Buffer) -> int` | Bytes dos endereços local e remoto; trunca no sucesso |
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
astra run examples/native/pubsub_buffer_roundtrip.mika
astra run --owned examples/native/pubsub_buffer_roundtrip.mika
astra jit examples/native/pubsub_buffer_roundtrip.mika
astra native-services examples/native/pubsub_buffer_roundtrip.mika
mikasa vm native-services examples/native/pubsub_buffer_roundtrip.mika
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

## Exemplo local publisher/subscriber com classes gerenciadas

Associe um `Publisher` local, leia endereço real em Buffer, conecte `Subscriber`, assine por prefixo e envie dados binários. `receive_into` preenche Buffers separados para tópico e payload.

```mika
import { Publisher, Subscriber, PubSubReceived } from @pubsub
import { Buffer } from @buffer

func main() {
    publisher = Publisher::bind("127.0.0.1:0")
    if !publisher.valid() { println(publisher.status()) return }
    address = Buffer::alloc(128)
    n = publisher.local_into(address)
    if n <= 0 { println(n); address.free(); publisher.close(); return }
    subscriber = Subscriber::connect(address.to_string(),2000)
    address.free()
    if !subscriber.valid() { println(subscriber.status()); publisher.close(); return }
    println(subscriber.subscribe("news/",2000) == 0)
    binary = Buffer::from_bytes([0,255,65])
    println(publisher.publish_buffer("news/local",binary) == 1)

    topic = Buffer::alloc(64)
    payload = Buffer::alloc(64)
    received = subscriber.receive_into(topic,payload,2000)
    println(received.status == 1 && topic.to_string() == "news/local")
    println(received.payload_len == 3 && payload.get(1) == 255)
    binary.free()
    topic.free()
    payload.free()
    subscriber.close()
    publisher.close()
    return
}
```

Arquivo executável: [pubsub_buffer_roundtrip.mika](../../examples/native/pubsub_buffer_roundtrip.mika). Quatro verificações imprimem `true`.

Para múltiplos publishers/subscribers simultâneos, filtros e isolamento, veja [pubsub_classes.mika](../../examples/native/pubsub_classes.mika). O [fixture ABI bruto](../../examples/native/service_pubsub_loopback.mika) é preservado.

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

## Helpers gerenciados procedurais (compatibilidade)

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
    subscriber = pubsub_connect_to(address.to_string(),3000)
    println(subscriber > 0)
    println(pubsub_subscribe_to(subscriber,"news/",3000) == 0)
    message = Buffer::from("hello")
    println(pubsub_publish_buffer(publisher,"news/local",message) == 1)
    topic = Buffer::alloc(64)
    payload = Buffer::alloc(64)
    received = pubsub_receive_into(subscriber,topic,payload,3000)
    println(received.status == 1)
    println(topic.to_string())
    println(payload.to_string())
    message.free()
    address.free()
    topic.free()
    payload.free()
    status = pubsub_close(subscriber)
    println(status == 0 && pubsub_close(publisher) == 0)
}
```

### Mensagens binárias gerenciadas

`Publisher.publish_binary(topic,Vec<int>)` aceita bytes 0–255 até 65536.
`Subscriber.receive_binary(timeout_ms)` devolve `PubSubBinary`, que preserva
NUL e bytes fora de UTF-8. Use `topic_bytes()`, `payload_bytes()`,
`topic_len`, `payload_len`, `status`, `valid()` e `close()`.
As cópias retornadas pelos acessores são independentes; fechar a
mensagem invalida os aliases. Payload vazio é sucesso com status 1.
