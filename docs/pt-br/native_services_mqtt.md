# MQTT nativo: cliente MQTT 3.1.1

[English](../en/native_services_mqtt.md)

Importe `@mqtt` (também disponível como `mqtt`) para trocar mensagens pelo protocolo MQTT 3.1.1 real, via TCP ou TLS. O runtime compartilhado utiliza [rumqttc 0.25.1](https://docs.rs/rumqttc/0.25.1/rumqttc/) e rustls. Use a biblioteca para publicar telemetria binária, assinar tópicos e receber notificações do broker. A comunicação é feita com um broker real, sem simulação de transporte.

## API orientada a objetos (recomendada)

`MqttClient::connect(host: &str, port: int, client_id: &str, use_tls: bool, timeout_ms: int) -> MqttClient` cria uma sessão MQTT 3.1.1 anônima e independente. Use IDs de cliente distintos quando várias instâncias se conectarem ao mesmo broker. Em TLS, há raízes públicas e verificação do hostname. Para credenciais, CA personalizada e keepalive específico, use o descritor de conexão original.

| Método | Resultado |
| --- | --- |
| `status() -> int` | 1 último estado conectado, 0 desconectado, erro negativo de construção ou identificador |
| `valid() -> bool` | True para sessão existente, mesmo desconectada |
| `connected() -> bool` | Último estado conectado (não testa a rede) |
| `endpointHost() -> str` / `endpointPort() -> int` | Host e porta configurados, não endereço de socket resolvido; host vazio se a construção falhou ou a sessão foi fechada |
| `subscribe(topic: &str, qos: int) -> int` | 1 após SUBACK |
| `unsubscribe(topic: &str) -> int` | 1 após UNSUBACK |
| `publish(topic: &str, text: &str, qos: int, retain: bool) -> int` | 1 após conclusão conforme QoS |
| `publishBuffer(topic: &str, payload: Buffer, qos: int, retain: bool) -> int` | O mesmo com conteúdo binário |
| `receiveInto(output: Buffer, timeout_ms: int) -> MqttReceived` | Total positivo de bytes, 0 sem mensagem, erro negativo |
| `ping() -> int` | 1 após PINGRESP |
| `disconnect() -> int` | 1; preserva identificador para reconectar |
| `reconnect() -> int` | 1; reconecta e restaura assinaturas confirmadas |
| `close() -> int` | 1; libera sessão e invalida aliases |

`MqttReceived` contém `status: int`, `topic_len: int`, `payload_len: int`, `qos: int`, `retained: bool`. Se o status for positivo, o Buffer fornecido contém o mesmo cabeçalho little-endian de 32 bytes do poll bruto, seguido do tópico e conteúdo; a função trunca a saída aos bytes recebidos. Obtenha o conteúdo com `output.slice(32 + received.topic_len, received.status)` e libere esse novo Buffer após usar. Status zero ou negativo não modifica o Buffer; -6 mantém a mensagem pendente para tentar novamente. Aloque capacidade nova para pacotes maiores depois. Metadados retornados são zero/false quando não há mensagem ou há erro.

Copiar um objeto cria um alias de sessão, não reconecta nem aloca novo recurso. `close()` explícito em qualquer alias invalida os outros, mas não os clientes construídos separadamente. O encerramento do runtime é a limpeza final, não RAII por objeto. Faça poll regularmente para manter a conexão ativa; use `ping()` para verificar se o broker responde.

Exemplo executável com múltiplas instâncias independentes: [`mqtt_classes.mika`](../../examples/native/mqtt_classes.mika). Inicie primeiro um broker local de teste em 127.0.0.1:18883.

```sh
astra run examples/native/mqtt_classes.mika
astra run --owned examples/native/mqtt_classes.mika
astra jit examples/native/mqtt_classes.mika
astra native-services examples/native/mqtt_classes.mika
```

## Backends suportados e execução

A mesma API verificada funciona no VM Astra, VM com verificação de ownership, JIT opcional via Cranelift e AOT x86-64 com serviços. O AOT com serviços emite código de máquina PE/ELF real e usa o runtime auxiliar para controlar os sockets. Não é AOT autônomo: requer esse runtime e não depende de transpilação para Rust. As operações de rede têm acesso ao host e devem ser usadas somente por programas confiáveis; o sandbox restrito não as disponibiliza.

Consulte o [guia de serviços nativos](native-services.md) para conhecer o banco de bytes verificado de 1 MiB, a execução e o modelo de capacidades. Todos os offsets e comprimentos são em bytes, não em caracteres Unicode. Use `@buffer` para escrever textos, bytes brutos e inteiros de 64 bits com sinal, em little-endian. Cada handle MQTT pertence apenas a esta biblioteca e à execução atual; feche-o após o uso.

## Referência completa das funções

Todos os argumentos e resultados são `int` em Mikasa (64 bits com sinal). O significado de sucesso varia por função: nem todo retorno zero é erro. Valores negativos indicam falha; veja a tabela de erros. A coluna de opcode identifica a operação interna do runtime, não um argumento adicional dessas funções públicas.

| Função e assinatura | Op | Finalidade e retorno de sucesso |
| --- | ---: | --- |
| `mqtt_connect(descriptor: int) -> int` | 300 | Handle positivo após CONNACK bem-sucedido; descritor de 112 bytes. |
| `mqtt_disconnect(handle: int) -> int` | 301 | Envia DISCONNECT e fecha o socket, preservando o handle; retorna 1. |
| `mqtt_subscribe(handle: int, topic: int, length: int, qos: int) -> int` | 302 | SUBSCRIBE com o filtro no offset topic; retorna QoS 0, 1 ou 2 concedido pelo broker após SUBACK. |
| `mqtt_unsubscribe(handle: int, topic: int, length: int) -> int` | 303 | Cancela a assinatura do filtro no offset topic; retorna 1 após UNSUBACK. |
| `mqtt_publish(handle: int, descriptor: int) -> int` | 304 | Publica usando descritor de 48 bytes; retorna 1 após a conclusão correspondente ao QoS. |
| `mqtt_poll(handle: int, offset: int, capacity: int, timeout_ms: int) -> int` | 305 | Escreve uma mensagem recebida completa; retorna total de bytes positivo ou 0 se não houver mensagem no prazo. |
| `mqtt_ping(handle: int) -> int` | 306 | Envia PINGREQ ou aguarda um ping de keepalive em andamento; retorna 1 após PINGRESP. |
| `mqtt_reconnect(handle: int) -> int` | 307 | Abre uma nova conexão e restaura assinaturas já confirmadas; retorna 1. |
| `mqtt_status(handle: int) -> int` | 308 | Último estado conhecido: 1 conectado ou 0 desconectado; não testa a rede. |
| `mqtt_close(handle: int) -> int` | 309 | Tenta enviar DISCONNECT, libera recursos e invalida o handle; retorna 1. |

## Descritor de conexão

Escreva 14 inteiros i64 little-endian (112 bytes) no banco com `buffer_write_i64(base + byte_offset, value)`. Passe `base` a `mqtt_connect`. Os textos são MQTT UTF-8; o host e o ID do cliente não podem estar vazios.

| Palavra | Offset em bytes | Valor |
| --- | ---: | --- |
| 0 | 0 | Offset do texto do host |
| 1 | 8 | Comprimento em bytes do host |
| 2 | 16 | Porta TCP, de 1 a 65535 |
| 3 | 24 | Offset do texto do ID do cliente |
| 4 | 32 | Comprimento em bytes do ID |
| 5 | 40 | Transporte: 0 = TCP simples, 1 = TLS verificado |
| 6 | 48 | Offset do texto do usuário |
| 7 | 56 | Comprimento em bytes do usuário (0 para acesso anônimo) |
| 8 | 64 | Offset do texto da senha |
| 9 | 72 | Comprimento em bytes da senha (exige usuário se não estiver vazia) |
| 10 | 80 | Tempo limite da operação em milissegundos, de 1 a 60000 |
| 11 | 88 | Keepalive MQTT em segundos, de 1 a 65535 |
| 12 | 96 | Offset opcional do certificado DER da CA personalizada |
| 13 | 104 | Comprimento em bytes da CA DER (0 = raízes públicas incluídas no modo TLS) |

Com TLS ativado, rustls sempre verifica a cadeia de certificados e a identidade do nome ou IP. Uma CA DER personalizada substitui as raízes públicas WebPKI incluídas naquela sessão. Não existe opção insegura nem retorno automático a TCP sem criptografia. Para TCP simples, os campos da CA devem estar vazios. Nunca envie credenciais por uma conexão sem criptografia que não seja confiável.

## Tópicos, publicação e QoS

Nomes de tópicos publicados não podem estar vazios nem conter curingas. Filtros de assinatura permitem `+` para um nível e `#` para todos os níveis restantes, de acordo com as regras MQTT. O payload é binário e pode conter NUL ou bytes que não formam UTF-8 válido.

O descritor de publicação contém 6 inteiros i64 little-endian (48 bytes).

| Palavra | Offset em bytes | Valor |
| --- | ---: | --- |
| 0 | 0 | Offset do tópico UTF-8 |
| 1 | 8 | Comprimento do tópico em bytes |
| 2 | 16 | Offset do payload |
| 3 | 24 | Comprimento do payload em bytes |
| 4 | 32 | QoS: 0, 1 ou 2 |
| 5 | 40 | Retain: 0 = não, 1 = sim |

| QoS | Significado | Conclusão de `mqtt_publish` |
| --- | --- | --- |
| 0 | No máximo uma vez | Escrita na rede; não confirma entrega ao broker. |
| 1 | Pelo menos uma vez | PUBACK do broker; duplicatas são possíveis. |
| 2 | Exatamente uma vez na troca MQTT | Sequência PUBREC/PUBREL/PUBCOMP. |

Falha ou tempo limite em uma publicação não significa que o broker não recebeu nada. Ative retain quando o broker deve conservar a última mensagem publicada no tópico.

## Recebimento de mensagens binárias

Chame `mqtt_poll(handle, out, capacity, timeout_ms)` com tempo limite de 1 a 60000 milissegundos. A saída contém um cabeçalho de 32 bytes (quatro i64 little-endian), seguido pelos bytes do tópico e do payload. Verifique o retorno antes de ler.

| Offset relativo a out | Conteúdo |
| --- | --- |
| 0 | Comprimento do tópico em bytes |
| 8 | Comprimento do payload em bytes |
| 16 | QoS recebido |
| 24 | Flag de retenção (0 ou 1) |
| 32 | Bytes exatos do tópico UTF-8, sem NUL final |
| 32 + comprimento do tópico | Bytes exatos do payload binário |

O retorno positivo é o total de bytes escritos, incluindo o cabeçalho. Se nenhuma mensagem chegar no prazo, o resultado é 0. Se a capacidade for insuficiente (-6), a publicação ainda não lida permanece na fila; tente novamente com um buffer maior.

## Ciclo de vida da conexão e limites

Conecte, assine, publique ou receba conforme necessário, cancele a assinatura, desconecte e feche. O cliente usa sessões MQTT limpas. Se a conexão cair, `mqtt_reconnect` cria uma nova sessão e restaura as assinaturas anteriormente confirmadas dentro de um único prazo operacional. Não reenvia automaticamente publicações de resultado incerto. O keepalive automático avança durante o polling ou operações; não há worker em segundo plano. Consulte o broker regularmente, respeitando o keepalive. Use ping para comprovar a resposta real do broker, não apenas o último estado conhecido.

Limites: 16 handles ativos, 64 assinaturas confirmadas por sessão, 32 publicações não lidas por sessão e até 256 KiB por pacote MQTT. Os IDs dos handles crescem e não são reutilizados. O estouro da fila de recebimento desconecta a sessão em vez de substituir silenciosamente mensagens anteriores. Esta API não oferece MQTT 5, WebSocket, TLS mútuo/autenticação com certificado de cliente, filas offline transparentes ou sessões persistentes do broker.

## Códigos de erro

| Resultado | Significado |
| ---: | --- |
| -1 | Argumento, UTF-8, tópico/filtro, limites do banco, flags ou CA inválidos |
| -2 | Handle de sessão desconhecido ou já fechado |
| -3 | Tempo limite da conexão ou operação; resultado pode ser incerto |
| -4 | Erro de rede, protocolo MQTT ou TLS |
| -5 | Broker recusou conexão ou assinatura |
| -6 | Capacidade de recursos, pacote ou saída esgotada |
| -7 | Sessão desconectada |

Opcodes inválidos fora de 300 a 309 resultam em erro do runtime. As operações usam internamente quatro argumentos escalares; os campos não utilizados devem ser zero. Os wrappers públicos preenchem esses campos. Os erros não exibem credenciais ou payloads.

## Exemplo local executável

Inicie um broker Mosquitto local confiável, permitindo conexões anônimas **somente em loopback**, em 127.0.0.1:18883. Execute então o [exemplo service_mqtt_loopback.mika do repositório](../../examples/native/service_mqtt_loopback.mika). Ele conecta ao broker, assina em QoS 1, publica os bytes binários 0, 255 e 65, confere o cabeçalho e os bytes recebidos, testa ping, cancela a assinatura e fecha o handle.

```mika
// Local integration fixture: start a trusted test MQTT broker on 127.0.0.1:18883.
// No production broker or credentials are used.
import { buffer_write_text, buffer_write_i64, buffer_read_i64, buffer_set, buffer_get } from @buffer
import { mqtt_connect, mqtt_subscribe, mqtt_publish, mqtt_poll, mqtt_ping, mqtt_unsubscribe, mqtt_disconnect, mqtt_close } from @mqtt

func main() {
    host_len = buffer_write_text(0,"127.0.0.1")
    id_len = buffer_write_text(64,"mikasa-native-parity")
    topic_len = buffer_write_text(128,"mikasa/test/parity")
    buffer_write_i64(256,0)
    buffer_write_i64(264,host_len)
    buffer_write_i64(272,18883)
    buffer_write_i64(280,64)
    buffer_write_i64(288,id_len)
    buffer_write_i64(296,0)
    buffer_write_i64(304,0)
    buffer_write_i64(312,0)
    buffer_write_i64(320,0)
    buffer_write_i64(328,0)
    buffer_write_i64(336,5000)
    buffer_write_i64(344,10)
    buffer_write_i64(352,0)
    buffer_write_i64(360,0)
    handle = mqtt_connect(256)
    println(handle > 0)
    if handle > 0 {
        println(mqtt_subscribe(handle,128,topic_len,1) == 1)
        buffer_set(512,0)
        buffer_set(513,255)
        buffer_set(514,65)
        buffer_write_i64(384,128)
        buffer_write_i64(392,topic_len)
        buffer_write_i64(400,512)
        buffer_write_i64(408,3)
        buffer_write_i64(416,1)
        buffer_write_i64(424,0)
        println(mqtt_publish(handle,384) == 1)
        size = mqtt_poll(handle,1024,256,5000)
        println(size == 32 + topic_len + 3)
        println(buffer_read_i64(1032))
        println(buffer_get(1056 + topic_len))
        println(buffer_get(1057 + topic_len))
        println(buffer_get(1058 + topic_len))
        println(mqtt_ping(handle) == 1)
        println(mqtt_unsubscribe(handle,128,topic_len) == 1)
        println(mqtt_disconnect(handle) == 1)
        println(mqtt_close(handle) == 1)
    }
}
```

Execute na raiz do repositório. O comando JIT exige uma compilação do Astra com a feature jit.

```sh
astra run examples/native/service_mqtt_loopback.mika
astra run --owned examples/native/service_mqtt_loopback.mika
astra jit examples/native/service_mqtt_loopback.mika
astra native-services examples/native/service_mqtt_loopback.mika
```

As verificações imprimem `true` quando bem-sucedidas, o comprimento do payload `3` e os bytes originais `0`, `255`, `65`.

## Verificação em runtime

Os testes nativos em `crates/astra-vm/tests/native_mqtt.rs` cobrem offsets, handles e CA inválidos, um socket local que não responde com CONNACK e uma recusa por CONNACK não autorizado. Os testes opcionais utilizam um broker local real para os três níveis de QoS, transporte binário de ida e volta, buffer insuficiente, ping, reconexão, cancelamento de assinatura e fechamento dos handles. O teste TLS verifica também uma CA/identidade válida e rejeita nome de servidor incorreto e CA não confiável. O exemplo loopback exercita o caminho comum de VM, JIT e AOT. Não é necessário broker externo nem credenciais de produção.

Para testar com broker real, configure `MIKASA_MQTT_PORT=18883` para MQTT simples. Para TLS, configure `MIKASA_MQTT_TLS_PORT=18884` e `MIKASA_MQTT_CA_DER` com o caminho do certificado DER da CA de testes. O certificado de servidor deve ter DNS SAN localhost (sem IP SAN); o teste verifica propositalmente a recusa em 127.0.0.1. Execute os testes ignorados com uma única thread:

```sh
cargo test --locked -p astra-vm --test @mqtt
cargo test --locked -p astra-vm --test @mqtt local_broker -- --ignored --test-threads=1
cargo test --locked -p astra-vm --test @mqtt local_tls_broker -- --ignored --test-threads=1
```

## API de alto nível

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

- `mqtt_connect_to(host: &str, port: int, client_id: &str, use_tls: bool, timeout_ms: int) -> int`
- `mqtt_subscribe_topic(handle: int, topic: &str, qos: int) -> int`
- `mqtt_unsubscribe_topic(handle: int, topic: &str) -> int`
- `mqtt_publish_buffer(handle: int, topic: &str, payload: Buffer, qos: int, retain: bool) -> int`
- `mqtt_poll_into(handle: int, data: Buffer, timeout_ms: int) -> int`
