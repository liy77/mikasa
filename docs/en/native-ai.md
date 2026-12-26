# Native AI model clients (`@ai`)

[Português (Brasil)](../pt-br/native-ai.md)

The built-in `@ai` library provides an AI SDK-style native client for OpenAI-compatible Chat Completions and Embeddings endpoints. It uses native HTTP/SSE, not Node.js or shell commands. The same host core is used by VM, checked VM, JIT, service-backed PE/ELF AOT and generated Rust.

```mikasa
import { AiClient } from @ai

func main() {
    ai = AiClient::create("http://127.0.0.1:8080/v1", "local-model")
    answer = ai.generateText("Explain ownership in one sentence.")
    if answer.ok() { println(answer.text()) }
    else { println(answer.error()) }
    _closed = answer.close()
    _client = ai.close()
}
```

Use a trusted provider base URL and actual model ID. For remote providers, use HTTPS; plain HTTP is permitted only for loopback. Supply secrets explicitly via `apiKey(key)`. No implicit credential discovery, proxy environment use, redirects or automatic tool execution occurs.

`AiClient` supports `create`, `valid`, `apiKey`, `system`, `schema`, `timeout`, `maxTokens`, `temperatureMilli`, `generateText`, `generateObject`, `chatJson`, `embed`, `streamText`, `close`. Set a JSON Schema object with `schema(schemaJson)` to request structured generation from a compatible provider. Returned object content is parsed strictly as JSON; local evaluation of arbitrary JSON Schema constraints is not promised. `chatJson` accepts a messages array and optional tools, tool choice, output schema and generation settings; the configured model cannot be overridden.

For additional local validation, use `Schema.safeParse(answer.outputJson())` from `@schema` with a Mikasa schema descriptor. Those descriptors are distinct from the provider's JSON Schema.

`AiResult` exposes `status`, `ok`, `text`, `rawJson`, `outputJson`, `usageJson`, `toolCallsJson`, `embeddingJson`, `finishReason`, `error`, `close`. `AiStream` exposes `status`, `ok`, `done`, `nextText`, `nextEvent`, `lastEvent`, `error`, `close`.

```mikasa
import { AiClient } from @ai

func main() {
    ai = AiClient::create("http://127.0.0.1:8080/v1", "local-model")
    stream = ai.streamText("Say hello.")
    while !stream.done() {
        text = stream.nextText()
        if text != "" { println(text) }
    }
    if !stream.ok() { println(stream.error()) }
    _closed = stream.close()
    _client = ai.close()
}
```

The stream reads actual SSE incrementally and reports premature EOF as an error. Text/event reads consume the same sequence. This API is blocking and operations are serialized per runtime, not a full AI SDK clone or a coroutine runtime. Inputs are limited to 128 KiB, buffered JSON 256 KiB, SSE events 32 KiB and total stream traffic 8 MiB. Close resources; a runtime supports at most 64 live handles. Connection/request timeouts are 1–60,000 ms; OS DNS resolution may not be interruptible. Optional token limit 0–65,536, temperature 0–2000 thousandths. [Loopback fixture](../../examples/native/ai.mika). Reference: [AI SDK Core](https://ai-sdk.dev/docs/ai-sdk-core/overview).


## Provider-reported token counts

`AiResult.promptTokens()`, `completionTokens()`, `totalTokens()` read
the corresponding integer fields of the provider's `usage` object. They
return -1 when the field is missing, negative, noninteger, out of i64 range,
the result failed, or its handle was closed. Zero is a valid reported count.
The methods do not estimate tokenization, add counts together, calculate
cost, consume SSE events, or make a new request. Streaming usage is not
inferred from partial responses. `usageJson()` remains available for the
provider's original usage object.
