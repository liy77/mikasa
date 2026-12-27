# Clientes nativos de modelos de IA (`@ai`)

[English](../en/native-ai.md)

`@ai` conversa com modelos de linguagem: texto, conversas, imagens, ferramentas, objetos JSON, embeddings e streams. O mesmo motor ([crates/mikasa-ai](../../crates/mikasa-ai/src/lib.rs)) funciona na Astra VM, na VM checada, no JIT, no AOT com serviços, no Rust gerado e em projetos precise. Os pedidos saem pelo `@http`: as conexões ficam abertas entre um pedido e outro e são compartilhadas (HTTP/1.1 e HTTP/2), e quantas respostas quiser podem chegar ao mesmo tempo. Não usa Node.js nem programa externo.

```mikasa
import { AiClient } from @ai

func main() {
    ai = AiClient::create("http://127.0.0.1:8080/v1", "local-model")
    answer = ai.generateText("Explique ownership em uma frase.")
    if answer.ok() { println(answer.text()) }
    else { println(answer.error()) }
    _closed = answer.close()
    _client = ai.close()
}
```

## Com quem fala

`create(endpoint, model)` recebe o endereço base da API. O formato sai do host; `wire(nome)` escolhe outro.

| `wire` | Formato | Usado sozinho para |
| --- | --- | --- |
| `chat` | Chat Completions, copiado pela maioria dos provedores e por servidores locais (Ollama, LM Studio, llama.cpp, vLLM, OpenRouter, Groq...) | qualquer outro host |
| `responses` | Responses, da OpenAI | |
| `anthropic` | Messages, da Anthropic | `api.anthropic.com` |
| `gemini` | `generateContent`, do Gemini | `generativelanguage.googleapis.com` |

O programa é igual para todos: instrução de sistema, imagens, ferramentas, schema, esforço, contagens e o motivo do fim têm uma forma só aqui.

HTTPS é obrigatório, menos neste computador e na rede local. A biblioteca não lê chave nenhuma sozinha: passe com `apiKey(chave)`. Ela só vai para o endpoint, redirecionamentos não são seguidos, e ela é tirada das mensagens de erro.

## `AiClient`

Os ajustes retornam 0, ou -1 quando o valor não serve.

| Método | Para quê |
| --- | --- |
| `apiKey(chave)`, `header(nome, valor)` | Chave, no cabeçalho que o provedor quer, e cabeçalhos seus |
| `wire(nome)` | Veja acima |
| `system(texto)`, `cacheSystem(liga)` | Instrução de sistema; `cacheSystem` pede à Anthropic que a guarde para o próximo pedido, os outros já fazem isso |
| `maxTokens(n)`, `temperatureMilli(n)`, `effort(nivel)` | Maior resposta, temperatura em milésimos (0-2000), quanto um modelo de raciocínio pensa |
| `schema(json)` | JSON Schema para `generateObject`; vazio limpa |
| `extra(json)` | Campos próprios do provedor, postos sobre o pedido; `null` tira um campo |
| `timeout(ms)`, `idleTimeout(ms)` | Maior tempo no total (nenhum se não definir) e maior silêncio (60000 se não definir, 0 para nenhum) |
| `retries(n)` | Quantas vezes o pedido é reenviado depois de 408, 409, 429, 5xx ou conexão cortada, 2 se não definir. Espera o tempo que o provedor pede e nunca repete uma resposta que já começou |
| `proxy(url)`, `systemRoots()` | Como no `@http` |
| `warm()` | Abre a conexão em segundo plano, antes da primeira pergunta |
| `generateText(texto)`, `generateObject(texto)` | `AiResult` |
| `streamText(texto)` | `AiStream`, na hora |
| `request()` | `AiRequest`: uma conversa |
| `embed(texto)`, `embedMany(listaJson)` | Embeddings, vários textos em um pedido |
| `models()` | Nomes que a chave pode usar: `modelsJson()` |
| `chatJson(json)`, `streamChatJson(json)` | Um pedido Chat Completions inteiro seu, sem `model` e `stream` |
| `call(caminho, json)` | Qualquer outra parte da API: manda JSON sob o endpoint, a resposta fica em `rawJson()`; JSON vazio usa GET |

## Streams

```mikasa
import { AiClient } from @ai

func main() {
    ai = AiClient::create("http://127.0.0.1:8080/v1", "local-model")
    stream = ai.streamText("Diga oi.")
    while stream.next() {
        if stream.kind() == 1 { println(stream.text()) }
    }
    if !stream.ok() { println(stream.error()) }
    _closed = stream.close()
    _client = ai.close()
}
```

`next()` espera o próximo evento e retorna false depois do último. `kind()` diz o que é: 1 texto, 2 pensamento, 3 pedaço de uma chamada de ferramenta, 4 chamada inteira (`toolId()`, `toolName()`, argumentos em `text()`).

`nextText()` retorna só texto, `nextEvent()` cada evento como o provedor escreveu. `finish()` espera o resto e retorna a resposta inteira como `AiResult`. `cancel()` e `close()` encerram o pedido na hora.

O stream chega em segundo plano, então vários podem ficar abertos juntos. `wait(ms)` olha um deles sem ficar parado nele: 0 nada ainda, 1 `next()` tem algo, 2 completo.

```mikasa
first = ai.streamText("um")
second = ai.streamText("dois")
a = first.finish()
b = second.finish()
```

Um stream que para antes do fim da resposta não é `ok()`; o que chegou continua em `text()`.

## Conversas e ferramentas

```mikasa
chat = ai.request()
_a = chat.user("Como está o tempo em Recife?")
_b = chat.tool("weather", "Tempo de uma cidade", "{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}}}")
answer = chat.send()
if answer.toolCount() > 0 {
    println(answer.toolArguments(0))
    _c = chat.reply(answer)
    _d = chat.toolResult(answer.toolId(0), "sol")
    println(chat.send().text())
}
```

`AiRequest` tem `system`, `user`, `image(tipo, base64)`, `imageUrl`, `assistant`, `tool(nome, descricao, schemaJson)`, `toolChoice` (`auto`, `none`, `required` ou um nome), `toolResult(id, texto)`, `extra`, e `send()`, `sendObject()` ou `start()`. `reply(resposta)` põe uma resposta na conversa com o que o provedor assinou nela, que os modelos de raciocínio querem de volta; a resposta de um provedor também pode continuar em outro. As ferramentas nunca rodam sozinhas: essa decisão é do programa.

`backup(outro, ms)` pergunta também a outro pedido quando nada chegou depois desse tempo, ou na hora se o primeiro falhar. Quem falar primeiro responde, os outros são cancelados, e `winner()` diz quem foi. Os dois podem ser cobrados.

## `AiResult`

`ok()`, `text()`, `thinking()`, `finishReason()` (`stop`, `length`, `tool_calls`, `content_filter` ou a palavra do provedor), `outputJson()`, `embeddingJson()`, `embeddingsJson()`, `modelsJson()`, `toolCallsJson()` (forma do Chat Completions, seja quem for), `toolCount()`, `toolId(i)`, `toolName(i)`, `toolArguments(i)`, `rawJson()`.

Quando algo deu errado: `error()` com as palavras do provedor, `errorCode()`, `status()` (HTTP, 0 quando não veio resposta), `failure()` (os números do `@http`: -4 demorou demais, -9 cortado, -16 cancelado), `retryAfter()`.

`promptTokens()`, `completionTokens()`, `totalTokens()`, `cachedTokens()` e `reasoningTokens()` são as contagens do próprio provedor, -1 quando ele não contou; nada é estimado. `firstMillis()` e `totalMillis()` dizem quanto demorou.

`generateObject` confere que a resposta é um objeto JSON, não cada regra do schema: para isso use `Schema.safeParse(answer.outputJson())` do `@schema`.

Não há limite fixo de entrada, resposta ou pedidos abertos; feche o que terminou. Na VM os textos passam pelo banco de memória dela (32 MiB). Para rodar: [ai.mika](../../examples/native/ai.mika), [ai_chat.mika](../../examples/native/ai_chat.mika).

## Projetos precise

`import {AiClient, AiEvent} from @ai` também funciona com `syntax = "precise"`. Declare o motor no `properties.kson`: `mikasa-ai = { path = "../mikasa/crates/mikasa-ai" }`. Os métodos são os mesmos com tipos do Rust e sem `close()`: soltar um stream o cancela. O pedido pode entregar os eventos a uma função, e um sinal de outra thread o encerra em milissegundos, mesmo com o provedor calado:

```mika
answer = chat.each(&cancel, |event| {
    if let AiEvent::Text(piece) = event { print!("{piece}"); }
    true
})
```
