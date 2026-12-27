# Native AI model clients (`@ai`)

The built-in `@ai` library offers an AI SDK-style interface for **OpenAI-compatible Chat Completions and Embeddings HTTP APIs**. It uses a native Rust HTTP transport and real incremental server-sent events (SSE); no Node.js or external CLI is required. Astra VM, checked VM, JIT and service-backed native PE/ELF use the same host core as the generated Rust backend. It is not an implementation of every provider or every AI SDK feature.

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

Use your own compatible provider's base URL and model ID. HTTPS is required except for loopback HTTP. If authentication is required, supply the key explicitly with `ai.api_key(key)` from your secret store or environment; the library does not read credentials or proxy configuration implicitly and never follows redirects. Never put live credentials in checked-in programs.

## `AiClient`

| Method | Purpose |
| --- | --- |
| `create(endpoint, model)` | Independent configured client; check `.valid()` |
| `api_key(key)` | Explicit bearer credential, empty clears it |
| `system(prompt)` | Default system instruction |
| `schema(schema_json)` | Set an object JSON Schema sent to compatible providers; empty clears it |
| `timeout(ms)` | Total request timeout, 1–60,000 ms |
| `max_tokens(n)` | Optional output token limit, zero omits it |
| `temperature_milli(n)` | Temperature in thousandths, 0–2000 |
| `generate_text(prompt)` | `AiResult` for a text completion |
| `generate_object(prompt)` | Request JSON object mode, or JSON Schema if configured |
| `chat_json(request_json)` | Advanced messages, tool definitions, tool choice and generation options |
| `embed(text)` | Real embeddings API request |
| `stream_text(prompt)` | `AiStream` for an incremental completion |
| `close()` | Release the client configuration |

Configuration methods return zero on success, negative on invalid inputs. `chat_json` accepts an object with `messages`, optional `tools`, `tool_choice`, `response_format`, `max_tokens`, `temperature`, `top_p`, `stop`, and `seed`. The client controls its model and streaming flag; SDK calls do not automatically execute returned tool calls. The provider must support the requested features. `generate_object` checks that the returned content is a valid JSON object; it does not claim to verify every JSON Schema constraint locally.

For local validation, use `Schema.safe_parse(answer.output_json())` from `@schema` with a Mikasa schema descriptor (distinct from the provider's JSON Schema).

## Results and streaming

`AiResult` exposes `status()` (HTTP status, zero for transport/local failure), `ok()`, `text()`, `output_json()`, `embedding_json()`, `raw_json()`, `usage_json()`, `tool_calls_json()`, `finish_reason()`, `error()` and `close()`. Check `.ok()` before consuming output; server status alone is not proof of a valid result.

```mikasa
import { AiClient } from @ai

func main() {
    ai = AiClient::create("http://127.0.0.1:8080/v1", "local-model")
    stream = ai.stream_text("Say hello.")
    while !stream.done() {
        text = stream.next_text()
        if text != "" { println(text) }
    }
    if !stream.ok() { println(stream.error()) }
    _closed = stream.close()
    _client = ai.close()
}
```

`next_text()` returns the next non-empty delta and waits only for real SSE events. `next_event()` returns the next JSON event verbatim, `last_event()` exposes its JSON, `done()` signals termination and `error()` distinguishes failure/truncation from the provider's `[DONE]` marker. Choose either text or event consumption; each call advances the stream. `close()` drops its response immediately. The API is blocking and operations are serialized per runtime, not a freestanding coroutine runtime. OS DNS resolution may not be interruptible by the connection/request timeout.

Inputs are bounded (128 KiB), buffered response JSON (256 KiB), SSE events (32 KiB) and complete stream traffic (8 MiB). At most 64 resources may be open in one runtime. Handles alias a single checked resource; close finished results and streams. This client is not a sandbox or an automatic agent/tool execution loop.

See [the reproducible loopback example](../examples/native/ai.mika). The production transport is the same implementation exercised by the local test server, without live credentials or paid API calls. API design inspiration: [AI SDK Core](https://ai-sdk.dev/docs/ai-sdk-core/overview).


## Provider-reported token counts

`AiResult.prompt_tokens()`, `completion_tokens()`, `total_tokens()` read
the corresponding integer fields of the provider's `usage` object. They
return -1 when the field is missing, negative, noninteger, out of i64 range,
the result failed, or its handle was closed. Zero is a valid reported count.
The methods do not estimate tokenization, add counts together, calculate
cost, consume SSE events, or make a new request. Streaming usage is not
inferred from partial responses. `usage_json()` remains available for the
provider's original usage object.
