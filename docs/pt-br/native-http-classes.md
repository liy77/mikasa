# Classes de cliente HTTP

[English](../en/native-http-classes.md)

Importe `HttpRequest` e `HttpResponse` de `@http`. As classes encapsulam o
serviço real reqwest/rustls; funcionam na VM, fonte com ownership verificado,
JIT Cranelift e AOT PE/ELF hospedado. Não são fallback de transpilação Rust,
AOT independente ou API http_guarded restrita a uma origem. Veja a
[ABI HTTP completa](native_services_http.md) para limites e códigos de status.

## HttpRequest

| Método | Resultado |
|---|---|
| HttpRequest::create(method, url) | Requisição com método HTTP válido |
| HttpRequest::get(url), HttpRequest::post(url) | Requisição GET ou POST |
| status(), valid() | 0 se registrada, erro negativo se inválida/encerrada; validade booleana |
| header(name, value) | Acrescenta cabeçalho textual; 0 ou erro |
| headerBytes(name, value: Buffer) | Acrescenta cabeçalho binário |
| body(data: Buffer), bodyText(text) | Substitui corpo por cópia dos bytes |
| bodyFile(path) | Envia um arquivo como corpo, lido enquanto sai (sem limite de tamanho) |
| sendToFile(path, limit) | Como send(), mas uma resposta 2xx vai para o arquivo, inteira ou nada; as outras ficam na resposta |
| timeout(milliseconds) | Prazo da requisição inteira de 1–86.400.000 ms |
| redirects(limit) | Limite de redirecionamentos na mesma origem de 0–10 |
| addRoot(certificate: Buffer) | Adiciona CA raiz DER confiável |
| send() | Novo HttpResponse independente |
| close() | Libera a requisição; 0 no sucesso |

Nomes duplicados de cabeçalhos são preservados; os cabeçalhos automáticos ou
hop-by-hop proibidos são rejeitados. HTTPS verifica cadeia, validade e nome do
servidor; raízes personalizadas complementam as WebPKI inclusas, nunca
desativam a validação. Nenhum shell implícito ou desvio de certificado é
introduzido. A requisição pode ser reutilizada; cada envio produz outro
identificador de resposta.

## HttpResponse

| Método | Resultado |
|---|---|
| valid() | true enquanto a resposta estiver ativa (inclusive 4xx/5xx) |
| status() | Código HTTP real ou erro negativo |
| ok() | true para 2xx, false para erro/encerrado ou não-2xx |
| bodyLength() | Comprimento total do corpo retido em bytes |
| receive(output: Buffer) | Próximo trecho do corpo, trunca o Buffer no sucesso |
| readInto(output: Buffer) | Próximo trecho do corpo, preserva capacidade |
| finalUrl(output: Buffer) | URL final, trunca no sucesso |
| headers(output: Buffer) | Sequência binária completa dos cabeçalhos |
| header(name, output: Buffer) | Copia o primeiro valor de cabeçalho encontrado |
| headerAt(name, occurrence, output: Buffer) | Ocorrência duplicada começando em zero; nome sem distinção de maiúsculas |
| close() | Libera a resposta; 0 no sucesso |

Métodos de saída retornam quantidade de bytes, 0 no fim do corpo ou status
negativo. Não redimensionam em erro do serviço. `header`/`headerAt` retornam
-15 quando a ocorrência está ausente (diferente do identificador encerrado -2);
capacidade insuficiente retorna -6. Esses auxiliares usam Buffer temporário de
64 KiB para ler a tabela limitada de cabeçalhos. O corpo é retido pelo serviço
até 8 MiB por resposta e 32 MiB no total; leia por partes, pois o pool de Buffer
é compartilhado pelas alocações ativas (31 MiB no total). O corpo de requisição suporta até 1 MiB pela API bruta; a
classe também está sujeita à capacidade restante do pool. Não há fechamento
automático: feche requisição e resposta explicitamente. Cópias de classe
compartilham o mesmo identificador; fechar uma invalida as demais. Construtores
e chamadas de envio distintas alocam recursos independentes. A operação
interna somente de leitura 663 distingue requisição (1), resposta (2) e
encerrado (-2). Não realiza E/S nem modifica o estado.

## Exemplo: GET HTTP local com Buffer gerenciado

Inicie servidor local em `127.0.0.1:8080` que responda `hello`. Use métodos de classe para cabeçalhos, prazo, resposta e corpo em Buffer.

```mika
// Local HTTP server: 127.0.0.1:8080 returns "hello" at /.
import { HttpRequest, HttpResponse } from @http
import { Buffer } from @buffer

func main() {
    request = HttpRequest::get("http://127.0.0.1:8080/")
    if !request.valid() { println(request.status()) return }
    if request.header("Accept","text/plain") != 0 || request.timeout(5000) != 0 {
        request.close()
        return
    }
    response = request.send()
    request.close()
    if !response.valid() { println(response.status()) return }
    println(response.status())
    println(response.bodyLength())
    chunk = Buffer::alloc(4096)
    mut count = response.readInto(chunk)
    while count > 0 {
        piece = chunk.slice(0,count)
        println(piece.toString())
        piece.free()
        count = response.readInto(chunk)
    }
    if count < 0 { println(count) }
    chunk.free()
    response.close()
    return
}
```

Arquivo executável: [http_buffer_get.mika](../../examples/native/http_buffer_get.mika). Imprime `200`, `5`, `hello`.

## Servidor HTTP/1.1 (Native AOT com serviços)

```mika
import { HttpServer, ServerRequest } from @http
func main() {
    server = HttpServer::listen("127.0.0.1:8080")
    if !server.valid() { println(server.status()); return }
    req = server.accept(10000)
    if req.valid() {
        println(req.target())
        status = req.respondText(200,"text/plain","Hello",1000)
        println(status)
    }
    _closed = server.close()
}
```

Disponível nas rotas Astra VM, VM com ownership e Native AOT com serviços, sem transpilação
Rust. Execute `astra native-services main.mika`. O [exemplo loopback](../../examples/native/http_server.mika)
testa servidor e cliente reais no mesmo processo. O teste também inclui JIT quando
habilitado; Rust gerado e Precise não implementam essas classes.

- `HttpServer::listen(endereço)` usa IPv4 ou IPv6 numérico e porta explícita (aceita 0);
  `address()` informa a porta real. Prefira loopback.
- `accept(timeoutMs)` usa prazo total para conexão, headers e corpo. Retorna `ServerRequest`;
  `status()/valid()` consultam os dois tipos de handle.
- `method(), target(), bodyLength(), bodyInto(Buffer)` leem a requisição;
  `headerInto(nome, ocorrência, Buffer)` suporta nomes case-insensitive e headers duplicados.
- `respond(status, contentType, Buffer, timeoutMs)` ou `respondText(...)` responde e encerra a
  conexão; HEAD não envia corpo. Erro de validação mantém a requisição disponível; falha de
  escrita encerra a conexão. `close()` descarta requisição ou listener; aliases compartilham o handle.
- Até 16 KiB de headers, 64 campos, 1 MiB de corpo, 32 handles e prazo de 1–60.000 ms.
  Status negativos: -2 handle inválido, -3 argumento, -4 timeout, -5 I/O, -6 buffer insuficiente,
  -11 limite, -13 framing inválido, -15 header ausente. Buffer pequeno não recebe escrita parcial.
  Rejeita Content-Length duplicado, Transfer-Encoding, Expect, upgrade, Host ausente,
  linhas sem CRLF e target em forma absoluta.
- Não implementa listener TLS, HTTP/2, corpo chunked, conexões persistentes/pipelined,
  headers personalizados da resposta, nem roteamento concorrente automático. É um
  servidor origin HTTP/1.1 limitado e não um proxy de produção ou sandbox.
