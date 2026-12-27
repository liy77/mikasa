# Eventos (@events)

[English](../en/native-events.md)

Emissores independentes e filas tipadas de assinaturas, disponíveis na VM Astra, VM com ownership, JIT e AOT PE/ELF com serviços. A fila é local ao processo, não um broker distribuído. Para tópicos pela rede, use [MQTT](native_services_mqtt.md) ou [PubSub](native_services_pubsub.md).

## Assinar, emitir e receber

```mikasa
import { EventEmitter } from @events

func main() {
    bus = EventEmitter::new()
    first = bus.on("message")
    second = bus.on("message")
    bus.emit_text("message","hello")
    println(first.next_text())
    println(second.next_text())
    first.close()
    second.close()
    bus.close();
}
```

Cada emissor possui assinaturas distintas. Cada assinatura correspondente recebe sua própria cópia FIFO dos bytes, mesmo se o Buffer original for editado ou liberado. `once` enfileira no máximo um evento e deixa de assinar; consuma o evento e feche a assinatura explicitamente. O nome exato ou `"*"` (curinga) seleciona eventos; "*" não pode ser emitido. Esta é uma API cooperativa de filas, não um agendador assíncrono de callbacks. Ainda não há armazenamento geral de closures/ponteiros de função no compilador nativo; chame seu handler após uma recepção bem-sucedida.


`next_text()` devolve apenas a string e fecha automaticamente o resultado (string vazia também pode indicar fila vazia ou erro). Para distinguir resultados, `receive_text()` ou `next()` devolvem uma classe `EventText` com `status`, `source`, `code` e `name_length`; `name()` e `text()` devolvem o conteúdo. Feche a mensagem ao terminar com `event.close()`; cópias compartilham o mesmo recurso; `valid()` retorna falso após fechar e os metadados permanecem disponíveis. Zero é um evento vazio válido, -4 indica fila vazia e -13 significa dados não UTF-8 consumidos (use `receive_into` para dados binários). Nenhum Buffer precisa ser liberado pelo chamador. A API textual também funciona no backend Rust, com o mesmo núcleo de filas e limites. A API de Buffer e os eventos de WebSocket permanecem específicos do Astra.

## EventEmitter

| Método | Significado |
|---|---|
| `EventEmitter::new()` / `create()` | Novo emissor independente |
| `on(name: &str)` | Nova EventSubscription |
| `once(name: &str)` | Assinatura de um único evento |
| `emit(name: &str, payload: Buffer)` | Copia bytes para as assinaturas correspondentes; devolve quantidade de entregas |
| `emit_text(name: &str, payload: &str)` | Emite texto UTF-8 |
| `emit_empty(name: &str)` | Emite sem dados |
| `off(subscription: EventSubscription)` | Remove assinatura pertencente a este emissor |
| `valid()` / `status()` | Verifica o recurso e o resultado |
| `close()` | Fecha emissor e suas assinaturas |

## EventSubscription e Event

| Método | Significado |
|---|---|
| `next_text()` | String do próximo evento, libera o resultado automaticamente (vazia em erro ou fila vazia) |
| `receive_text()` / `next()` | Evento textual gerenciado com metadados; status -4 vazio, -13 inválido UTF-8 |
| `receive(data: Buffer, name: Buffer)` | Recebe dados e nome; reduz ambos somente no sucesso |
| `receive_into(data: Buffer)` | Recebe dados; útil em assinaturas de nome exato |
| `pending()` | Quantidade de eventos pendentes |
| `pending_length()` | Tamanho do próximo dado; -4 se vazio |
| `dropped()` | Contagem acumulada de notificações perdidas por capacidade nas observações de protocolo |
| `valid()` / `status()` / `close()` | Ciclo de vida |

`Event.status` é a quantidade de bytes recebidos, inclusive zero para sucesso sem dados. -4 indica fila vazia; -6 indica Buffer pequeno (o evento continua pendente), -2 handle inválido, -3 argumento inválido, -11 limite. `Event.source` é o handle do recurso de protocolo (0 para eventos locais); `code` é específico do protocolo e `name_length` é o tamanho do nome. Após receber, os Buffers têm tamanho exato: aloque nova capacidade para a próxima recepção. Atribuição cria um alias; libere explicitamente. Fechar um emissor não afeta outro.

Limites: 128 emissores, 512 assinaturas, nomes UTF-8 até 128 bytes (não vazios, sem caracteres de controle), payload até 512 KiB sujeito à capacidade dos Buffers, 64 eventos por assinatura, 4096 no total, 8 MiB de bytes lógicos em fila. Emissão personalizada é atômica: se qualquer fila correspondente estiver cheia, ninguém recebe e retorna -11. Para uma operação de protocolo já realizada, o resultado original é preservado e notificações perdidas são contabilizadas.

## Eventos reais do WebSocket

Veja [WebSocket](native_services_ws.md) para `server.on("connection")`, `socket.on("message")`, `socket.on("close")` e polling. Cada servidor/conexão possui ouvintes independentes.

## ABI de baixo nível

| Função | Argumentos e resultado |
|---|---|
| `event_create()` | handle positivo ou erro |
| `event_subscribe(emitter,name_offset,name_length,once)` | handle de assinatura; once 0/1 |
| `event_emit(emitter,name_offset,name_length,descriptor)` | quantidade entregue; descritor de 16 bytes [offset payload, tamanho payload] |
| `event_receive(subscription,payload_offset,capacity,descriptor)` | descritor de 40 bytes [offset nome, capacidade nome, tamanho real nome (saída), origem (saída), código (saída)]; tamanho payload ou erro |
| `event_pending(subscription)` | tamanho da fila |
| `event_off(emitter,subscription)` | 0 ou -2 |
| `event_unsubscribe(subscription)` | 0 ou -2 |
| `event_close(emitter)` | 0 ou -2 |
| `event_status(handle,kind)` | kind 1 emissor, 2 assinatura; 0 se válido |
| `event_pending_length(subscription)` | bytes do payload ou -4 |
| `event_dropped(subscription)` | quantidade de notificações perdidas |

Descritores contêm valores i64 little-endian; nome, payload e descritores não podem se sobrepor. Prefira as classes gerenciadas.

### Eventos binários

`emit_bytes(name,Vec<int>)` aceita bytes de 0 a 255, inclusive NUL e
sequências não UTF-8, até 524288 bytes por mensagem. O método
`receive_bytes()` devolve um `EventBinary`: `valid()`, `name()`,
`bytes()` (cópia independente), `status`, `code`, `source`,
`name_length` e `close()`. Um evento vazio é sucesso (status 0);
fila vazia tem status negativo. Fechar o resultado invalida aliases.
