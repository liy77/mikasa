# Clientes nativos de modelos de IA (`@ai`)

[English](../en/native-ai.md)

A biblioteca `@ai` oferece uma API orientada a objetos inspirada no AI SDK para provedores compatíveis com **Chat Completions e Embeddings da OpenAI**. Usa transporte HTTP nativo e eventos SSE incrementais, sem Node.js ou executável de terceiros. VM, VM verificada, JIT, AOT PE/ELF com serviços e backend Rust utilizam o mesmo núcleo de execução.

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

Escolha a URL base de um provedor confiável e o identificador do modelo. Para serviços remotos, HTTPS é obrigatório; HTTP só é permitido em loopback. Se precisar de autenticação, configure `ai.api_key(key)` com uma credencial fornecida explicitamente pelo ambiente ou gerenciador de segredos. Nunca publique chaves no código. O cliente não lê credenciais implicitamente, não usa proxies do ambiente e não segue redirecionamentos.

## API de cliente

| Método | Uso |
| --- | --- |
| `AiClient::create(endpoint, model)` | Cliente independente; verifique `valid()` |
| `api_key(key)` | Credencial bearer; vazio limpa a configuração |
| `system(prompt)` | Instrução de sistema padrão |
| `schema(schema_json)` | JSON Schema de objeto enviado a provedor compatível |
| `timeout(ms)` | Timeout de 1 a 60.000 ms |
| `max_tokens(n)` | Limite de saída opcional; zero omite |
| `temperature_milli(n)` | Temperatura em milésimos, 0 a 2.000 |
| `generate_text(prompt)` | Completion de texto, retorna `AiResult` |
| `generate_object(prompt)` | Conteúdo JSON objeto, ou schema configurado |
| `chat_json(request_json)` | Mensagens, declaração de ferramentas, opções de geração |
| `embed(text)` | Solicita vetor de embeddings real |
| `stream_text(prompt)` | Retorna um `AiStream` incremental |
| `close()` | Libera a configuração |

Configurações retornam zero em caso de sucesso e negativo em caso inválido. `chat_json` recebe um objeto com `messages` e, opcionalmente, `tools`, `tool_choice`, `response_format`, `max_tokens`, `temperature`, `top_p`, `stop`, `seed`. O modelo e o modo de stream são definidos pelo cliente. Chamadas de ferramentas retornadas pelo provedor não são executadas automaticamente. Para `generate_object`, a biblioteca valida que a saída é um objeto JSON válido; não promete avaliação local de todas as regras de JSON Schema.

Para validar localmente a estrutura devolvida com as regras do Mikasa, use `Schema.safe_parse(answer.output_json())` de `@schema`. O descritor dessa biblioteca é independente do JSON Schema enviado ao provedor.

## Respostas e streaming

`AiResult` oferece `status()` (HTTP ou zero em falha de transporte/local), `ok()`, `text()`, `raw_json()`, `output_json()`, `embedding_json()`, `usage_json()`, `tool_calls_json()`, `finish_reason()`, `error()` e `close()`. Consulte `ok()` antes de usar o conteúdo.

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

`next_text()` espera um delta textual real; `next_event()` recebe um evento JSON, `last_event()` acessa o último e `done()` indica encerramento. Ambas as leituras avançam a mesma sequência. EOF antes do marcador `[DONE]` é erro, não sucesso. `close()` encerra a resposta aberta. Trata-se de streaming HTTP bloqueante, com chamadas serializadas em um runtime, não uma implementação completa de corrotinas ou de todos os provedores do AI SDK. Os timeouts abrangem conexão e requisição; a resolução DNS depende do sistema operacional e pode não ser interrompida pelo timeout.

Limites: entrada 128 KiB, JSON de resposta 256 KiB, evento SSE 32 KiB, tráfego total de stream 8 MiB, até 64 recursos ativos. Feche os handles terminados. O exemplo [loopback](../../examples/native/ai.mika) é exercitado com servidor de teste real e não exige credenciais ou API paga. Referência da abordagem: [AI SDK Core](https://ai-sdk.dev/docs/ai-sdk-core/overview).


## Contagem de tokens informada pelo provedor

`AiResult.prompt_tokens()`, `completion_tokens()`, `total_tokens()` leem
os campos inteiros correspondentes do objeto `usage` do provedor. Retornam
-1 quando o campo falta, é negativo, não inteiro, excede i64, o resultado
falhou ou o handle foi fechado. Zero é uma contagem válida informada pelo
provedor. Os métodos não estimam tokens, somam contagens, calculam custo,
consomem eventos SSE nem fazem nova requisição. Não há inferência de uso
a partir de respostas parciais de streaming. `usage_json()` continua
disponível para o objeto original do provedor.
