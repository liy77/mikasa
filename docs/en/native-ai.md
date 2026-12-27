# Native AI model clients (`@ai`)

[Português (Brasil)](../pt-br/native-ai.md)

`@ai` talks to language models: text, conversations, pictures, tools, JSON objects, embeddings and streams. The same engine ([crates/mikasa-ai](../../crates/mikasa-ai/src/lib.rs)) runs under Astra VM, checked VM, JIT, service-backed AOT, generated Rust and precise projects. It sends its requests through `@http`: connections stay open between requests and are shared (HTTP/1.1 and HTTP/2), and any number of answers can arrive at the same time. No Node.js and no external program is involved.

```mikasa
import { AiClient } from @ai

func main() {
    ai = AiClient::create("http://127.0.0.1:8080/v1", "local-model")
    answer = ai.generate_text("Explain ownership in one sentence.")
    if answer.ok() { println(answer.text()) }
    else { println(answer.error()) }
    _closed = answer.close()
    _client = ai.close()
}
```

## Who it talks to

`create(endpoint, model)` takes the base address of the API. The format follows from the host; `wire(name)` chooses another.

| `wire` | Format | Used by itself for |
| --- | --- | --- |
| `chat` | Chat Completions, copied by most providers and by local servers (Ollama, LM Studio, llama.cpp, vLLM, OpenRouter, Groq...) | every other host |
| `responses` | OpenAI Responses | |
| `anthropic` | Anthropic Messages | `api.anthropic.com` |
| `gemini` | Gemini `generateContent` | `generativelanguage.googleapis.com` |

The program is the same for all of them: system prompt, pictures, tools, schema, effort, counts and the reason an answer ended have one form here.

HTTPS is required, except on this computer and in the local network. The library reads no key by itself: give it with `api_key(key)`. It goes only to the endpoint, redirects are not followed, and it is taken out of error messages.

## `AiClient`

Setters return 0, or -1 when the value is no good.

| Method | Purpose |
| --- | --- |
| `api_key(key)`, `header(name, value)` | Key, in the header the provider wants, and headers of your own |
| `wire(name)` | See above |
| `system(prompt)`, `cache_system(on)` | System prompt; `cache_system` asks Anthropic to keep it for the next request, others do so by themselves |
| `max_tokens(n)`, `temperature_milli(n)`, `effort(level)` | Longest answer, temperature in thousandths (0-2000), how much a reasoning model thinks |
| `schema(json)` | JSON Schema for `generate_object`; empty clears it |
| `extra(json)` | Fields of the provider's own, laid over the request; `null` takes a field away |
| `timeout(ms)`, `idle_timeout(ms)` | Longest time in total (none unless set) and longest silence (60000 unless set, 0 for none) |
| `retries(n)` | How often a request is sent again after 408, 409, 429, 5xx or a cut connection, 2 unless set. It waits as long as the provider asks, and never repeats an answer that has begun |
| `proxy(url)`, `system_roots()` | As in `@http` |
| `warm()` | Opens the connection in the background, before the first question |
| `generate_text(prompt)`, `generate_object(prompt)` | `AiResult` |
| `stream_text(prompt)` | `AiStream`, at once |
| `request()` | `AiRequest`: a conversation |
| `embed(text)`, `embed_many(json_list)` | Embeddings, many texts in one request |
| `models()` | Names the key may use: `models_json()` |
| `chat_json(json)`, `stream_chat_json(json)` | A whole Chat Completions request of your own, without `model` and `stream` |
| `call(path, json)` | Any other part of the API: posts JSON under the endpoint, the answer is in `raw_json()`; empty JSON asks with GET |

## Streams

```mikasa
import { AiClient } from @ai

func main() {
    ai = AiClient::create("http://127.0.0.1:8080/v1", "local-model")
    stream = ai.stream_text("Say hello.")
    while stream.next() {
        if stream.kind() == 1 { println(stream.text()) }
    }
    if !stream.ok() { println(stream.error()) }
    _closed = stream.close()
    _client = ai.close()
}
```

`next()` waits for the next event and returns false after the last one. `kind()` tells what it is: 1 text, 2 thinking, 3 a part of a tool call, 4 a whole tool call (`tool_id()`, `tool_name()`, its arguments in `text()`).

`next_text()` returns only text, `next_event()` each event as the provider wrote it. `finish()` waits for the rest and returns the whole answer as an `AiResult`. `cancel()` and `close()` end the request at once.

A stream arrives in the background, so several can be open together. `wait(ms)` looks at one without stopping for it: 0 nothing yet, 1 `next()` has something, 2 complete.

```mikasa
first = ai.stream_text("one")
second = ai.stream_text("two")
a = first.finish()
b = second.finish()
```

A stream that stops before the answer is complete is not `ok()`; what arrived stays in `text()`.

## Conversations and tools

```mikasa
chat = ai.request()
_a = chat.user("Weather in Recife?")
_b = chat.tool("weather", "Weather of a city", "{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}}}")
answer = chat.send()
if answer.tool_count() > 0 {
    println(answer.tool_arguments(0))
    _c = chat.reply(answer)
    _d = chat.tool_result(answer.tool_id(0), "sunny")
    println(chat.send().text())
}
```

`AiRequest` has `system`, `user`, `image(media_type, base64)`, `image_url`, `assistant`, `tool(name, about, schema_json)`, `tool_choice` (`auto`, `none`, `required` or a name), `tool_result(id, text)`, `extra`, and `send()`, `send_object()` or `start()`. `reply(answer)` puts an answer into the conversation with what the provider signed in it, which reasoning models want back; an answer of one provider can also go on with another. Tools are never run by themselves: that decision is the program's.

`backup(other, ms)` asks another request too when nothing has come after so many milliseconds, or at once when the first one fails. Whoever speaks first answers, the rest are cancelled, and `winner()` tells who it was. Both may be billed.

## `AiResult`

`ok()`, `text()`, `thinking()`, `finish_reason()` (`stop`, `length`, `tool_calls`, `content_filter` or the provider's word), `output_json()`, `embedding_json()`, `embeddings_json()`, `models_json()`, `tool_calls_json()` (Chat Completions form, whoever answered), `tool_count()`, `tool_id(i)`, `tool_name(i)`, `tool_arguments(i)`, `raw_json()`.

When something went wrong: `error()` with the provider's words, `error_code()`, `status()` (HTTP, 0 when no answer came), `failure()` (the numbers of `@http`: -4 too slow, -9 cut, -16 cancelled), `retry_after()`.

`prompt_tokens()`, `completion_tokens()`, `total_tokens()`, `cached_tokens()` and `reasoning_tokens()` are the provider's own counts, -1 when it did not count; nothing is estimated. `first_millis()` and `total_millis()` tell how long it took.

`generate_object` checks that the answer is a JSON object, not every rule of the schema: for that use `Schema.safe_parse(answer.output_json())` from `@schema`.

There is no fixed limit on inputs, answers or open requests; close what is done with. Texts go through the memory bank of the VM (32 MiB) there. Runnable: [ai.mika](../../examples/native/ai.mika), [ai_chat.mika](../../examples/native/ai_chat.mika).

## Precise projects

`import {AiClient, AiEvent} from @ai` also works with `syntax = "precise"`. Add the engine to `properties.kson`: `mikasa-ai = { path = "../mikasa/crates/mikasa-ai" }`. The methods are the same with Rust types and without `close()`: dropping a stream cancels it. A request can hand its events to a function, and a flag of another thread stops it within milliseconds, also while the provider is silent:

```mika
answer = chat.each(&cancel, |event| {
    if let AiEvent::Text(piece) = event { print!("{piece}"); }
    true
})
```
