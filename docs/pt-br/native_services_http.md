# @http — Cliente HTTP e HTTPS

**API recomendada:** [Classes HTTP](native-http-classes.md), com instâncias independentes e objetos [Buffer](native_services_buffer.md) gerenciados.

[English](../en/native_services_http.md)

`@http` é um cliente HTTP/1.1, HTTP/2 e HTTP/3 baseado em Hyper, reqwest, Tokio e rustls com ring ([crates/mikasa-http](../../crates/mikasa-http/src/lib.rs)). VM, JIT, AOT hospedado e Rust gerado usam o mesmo motor. Ele mantém conexões abertas entre requisições, executa quantas requisições você quiser lado a lado, transmite respostas e envios aos poucos, grava downloads em arquivo e verifica HTTPS. É um serviço irrestrito de rede do host, distinto da API `http_guarded` com restrição de origem, cuja política não foi alterada.

Importe funções nomeadas de `@http` e auxiliares de `@buffer`. O banco verificado de 1.048.576 bytes é privado de cada execução. Deslocamentos e comprimentos são quantidades de bytes i64 com sinal. Textos usam UTF-8 sem NUL; valores de cabeçalhos e corpos podem conter bytes binários. Handles são inteiros positivos opacos, não descritores do sistema. Confira resultados negativos e feche requisições e respostas separadamente; IDs não são reutilizados. Não há número fixo de handles abertos; são separados dos handles TLS.

## Execução

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
mikasa vm native-services main.mika
```

Disponível na VM Astra, VM com ownership verificado, JIT Cranelift (requer recurso `jit`) e AOT x86-64 PE/ELF real e verificado por `native-services`. O AOT executa código de máquina com acompanhante explícito de I/O do host, não tradução Rust nem fallback para interpretador. Não é executável independente. `--wsl` executa ELF enquanto as operações de rede permanecem no broker do host Windows. `--timeout-seconds` limita a execução do programa (padrão 120), independentemente dos timeouts das requisições. Não é sandbox; execute apenas programas confiáveis. Workers nativos não podem acessar o banco concorrentemente. Consulte [serviços compartilhados](native-services.md).

## API completa

Todas as funções retornam `int`; o número da operação identifica o ABI, mas prefira a função nomeada.

| Op | Assinatura pública | Retorno em caso de sucesso |
| ---: | --- | --- |
| 650 | `func int http_request(method: int, method_len: int, url: int, url_len: int)` | Cria requisição a partir de método e URL → handle de requisição |
| 651 | `func int http_append_header(handle: int, name: int, name_len: int, descriptor: int)` | Acrescenta cabeçalho usando descritor de valor → 0 |
| 652 | `func int http_set_body(handle: int, offset: int, length: int)` | Define/substitui corpo da requisição → 0 |
| 653 | `func int http_set_timeout(handle: int, timeout_ms: int)` | Define timeout total em ms → 0 |
| 654 | `func int http_set_redirect_limit(handle: int, limit: int)` | Define máximo de redirecionamentos de mesma origem → 0 |
| 655 | `func int http_send(handle: int)` | Envia requisição e obtém resposta → handle de resposta |
| 656 | `func int http_status(handle: int)` | Código de status HTTP |
| 657 | `func int http_headers(handle: int, offset: int, capacity: int)` | Copia cabeçalhos serializados completos → quantidade de bytes |
| 658 | `func int http_body_read(handle: int, offset: int, capacity: int)` | Lê próximo trecho do corpo → quantidade de bytes; 0 no EOF/capacidade zero |
| 659 | `func int http_close(handle: int)` | Fecha requisição/resposta → 0 |
| 660 | `func int http_add_root(handle: int, offset: int, length: int)` | Adiciona CA raiz DER à requisição → 0 |
| 661 | `func int http_final_url(handle: int, offset: int, capacity: int)` | Copia URL final da resposta → quantidade de bytes |
| 662 | `func int http_body_len(handle: int)` | Comprimento do corpo retido em bytes |
| 677 | `func int http_start(handle: int)` | Envia e retorna na hora → handle de resposta ainda chegando; fechar cancela |
| 678 | `func int http_wait(handle: int, milliseconds: int)` | Espera novidade → 0 sem resposta, 1 status conhecido, 2 corpo ou fim legível |
| 666 | `func int http_set_option(handle: int, option: int, value: int)` | 1 redirecionar entre origens, 2 certificados do sistema, 3 maior resposta em bytes (0: qualquer), 4 gzip → 0 |
| 667 | `func int http_append_body(handle: int, offset: int, length: int)` | Acrescenta ao corpo da requisição → 0 |
| 668 | `func int http_set_body_path(handle: int, path: int, path_len: int)` | Envia um arquivo como corpo, lido durante o envio → 0 |
| 669 | `func int http_download(handle: int, path: int, path_len: int)` | Grava a resposta em arquivo → handle de resposta |
| 670 | `func int http_header_get(handle: int, name: int, name_len: int, descriptor: int)` | Copia um cabeçalho; descritor: ocorrência, deslocamento de saída, capacidade → bytes ou -15 |
| 671 | `func int http_set_proxy(handle: int, url: int, url_len: int)` | Usa um proxy; vazio: o do sistema → 0 |
| 672 | `func int http_connect_ahead(handle: int)` | Conecta ao host em segundo plano → 0 |
| 673 | `func int http_add_query(handle: int, name: int, name_len: int, descriptor: int)` | Acrescenta um par codificado à URL → 0 |
| 674 | `func int http_add_form_field(handle: int, name: int, name_len: int, descriptor: int)` | Acrescenta um campo de formulário → 0 |
| 675 | `func int http_add_part(handle: int, descriptor: int)` | Acrescenta uma parte multipart; descritor: posição e tamanho de nome, arquivo, tipo, dados → 0 |
| 676 | `func int http_read_line(handle: int, offset: int, capacity: int)` | Próxima linha de resposta ainda chegando → bytes, -15 depois da última |

## Construção de requisições e descritores

O método deve ser token HTTP válido. URLs devem ser HTTP(S) com host/porta válidos, sem fragmentos, credenciais embutidas ou espaços. `http_append_header` acrescenta e preserva nomes duplicados; o parser HTTP padrão valida nomes e valores. O cliente controla Host, Content-Length, Transfer-Encoding, Connection, Upgrade, TE, Trailer, Keep-Alive e cabeçalhos de proxy; valores fornecidos pelo chamador são rejeitados. O descritor de valor de 16 bytes para `http_append_header` consiste em dois campos i64 com sinal em little-endian, codificados com `buffer_write_i64`:

| Posição | Campo |
| ---: | --- |
| +0 | Deslocamento do valor do cabeçalho no banco |
| +8 | Comprimento em bytes do valor |

`http_headers` retorna a sequência inteira de registros serializados dos cabeçalhos da resposta, sem terminadores NUL. Leia com `buffer_get` e avance o cursor por `6 + name_len + value_len` a cada registro.

| Posição relativa | Representação |
| ---: | --- |
| +0 | u16 little-endian: comprimento em bytes do nome |
| +2 | u32 little-endian: comprimento em bytes do valor |
| +6 | Bytes do nome, seguidos dos bytes brutos do valor |

`http_headers` e `http_final_url` só copiam quando a saída completa cabe e podem ser relidos; `http_header_get` copia um único cabeçalho. Cabeçalhos, endereços e corpos não têm limite fixo. `http_set_body` substitui o corpo por cópia dos bytes do banco. Para um corpo maior que o banco, chame `http_append_body` quantas vezes precisar ou envie um arquivo com `http_set_body_file`.

## Exemplo: GET local com HttpRequest e HttpResponse

Inicie um servidor HTTP local em `127.0.0.1:8080` que responda `hello` em `/`. Configure cabeçalhos e prazo em `HttpRequest`. Leia a resposta em [Buffer](native_services_buffer.md), copie apenas os bytes usados com `slice` e feche a resposta.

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
    println(response.body_length())
    chunk = Buffer::alloc(4096)
    mut count = response.read_into(chunk)
    while count > 0 {
        piece = chunk.slice(0,count)
        println(piece.to_string())
        piece.free()
        count = response.read_into(chunk)
    }
    if count < 0 { println(count) }
    chunk.free()
    response.close()
    return
}
```

Arquivo executável: [http_buffer_get.mika](../../examples/native/http_buffer_get.mika). Para corpo `hello` sem nova linha, imprime `200`, `5`, `hello`.

Use também [fixture de classes HTTP/TLS/QUIC](../../examples/native/network_classes_loopback.mika) com o peer de teste fornecido pelo harness. O [fixture HTTPS de ABI](../../examples/native/service_https_loopback.mika) permanece para regressão de baixo nível.

## HTTPS, redirecionamentos e prazos

HTTPS usa âncoras WebPKI incluídas; `http_add_root` acrescenta certificados CA DER confiáveis e a opção 2, os do sistema. Validação de cadeia, validade e identidade DNS/IP permanece ativa. Não há callback inseguro. Redirecionamentos vêm desativados (3xx retornado como recebido); `http_set_redirect_limit` permite os que ficam exatamente na mesma origem (esquema, host e porta), o que protege cabeçalhos de autorização. A opção 1 permite sair da origem: use só em requisições sem chave. Não há tentativas automáticas. Um proxy só é usado depois de `http_set_proxy`, e gzip só depois da opção 4.

A requisição inteira tem 30 segundos por padrão, com conexão, redirecionamentos e corpo; `http_set_timeout` muda isso e 0 remove o prazo. Só conectar nunca passa de 15 segundos, e um download que não traz nada por 60 segundos parou (-4). Status 4xx/5xx são dados de status, não erros de transporte. Leituras do corpo avançam o cursor; zero significa EOF ou capacidade zero. Respostas de qualquer tamanho são aceitas; use a opção 3 com servidores não confiáveis, e uma resposta maior falha com -6 em vez de ser cortada.

## Conexões, streaming e requisições lado a lado

Para GET e HEAD síncronos em HTTP/1.1 sem corpo e com as opções padrão, o cliente pode usar Hyper diretamente na thread que fez a chamada. O cliente mantém até oito conexões ociosas nesse caminho. HTTP/1.1 em HTTPS, proxy, gzip, uploads e redirecionamentos usam reqwest. Após uma transferência em fluxo ou uma pré-conexão, as leituras da mesma origem dão preferência à conexão compartilhada. O prazo de reutilização ociosa do cliente compartilhado é de 55 segundos.

Em GET e HEAD síncronos sem corpo por HTTPS com HTTP/2 exigido (`protocol(2)`), a VM e o AOT com serviços também usam Hyper diretamente na thread que fez a chamada. Cada thread guarda até oito conexões para um mesmo conjunto de certificados confiáveis e as descarta após 15 segundos ociosos ou após um erro. Antes de reutilizar, o cliente confere se o servidor fechou a conexão. Uma requisição só passa para uma conexão nova quando o Hyper a devolve sem ter escrito nada. A janela de recepção é fixa em 8 MiB por fluxo e, quando a troca anterior terminou há menos de 1 ms, o cliente consulta o socket por até 175 µs antes de suspender a thread. HTTP/2 sem TLS, versão negociada, HTTP/1.1 em HTTPS, proxy, gzip, uploads e redirecionamentos usam reqwest.

Em rajadas de GET ou HEAD síncronos, o transporte direto pode consultar o socket por até 96 µs antes de suspender a thread. Isso reduz a latência ao custo de CPU adicional. Só ocorre quando a última resposta chegou em menos de 250 µs e a conexão foi usada há menos de 1 ms. O AOT nativo com serviços transmite apenas os argumentos numéricos nas operações que dispensam o banco de bytes, inclusive a operação 679 de `HttpRequest.send_checked`.

`http_send` espera a resposta inteira. `http_start` retorna na hora, e quantas respostas você quiser podem chegar juntas: consulte com `http_wait`, leia com `http_body_read` (espera ao menos um byte) ou `http_read_line` (server-sent events, NDJSON). `http_status` espera o status; é negativo quando a requisição falhou. `http_close` cancela uma resposta que ainda está chegando. A rede pausa quando há 4 MiB de uma resposta esperando leitura. Veja o [exemplo de streaming](../../examples/native/http_streaming.mika).

## Códigos de erro e limites

| Código | Significado |
| ---: | --- |
| -1 | Outra falha do sistema/runtime |
| -2 | Handle/tipo inválido |
| -3 | Entrada inválida |
| -4 | Timeout |
| -6 | Capacidade de saída ou tamanho do corpo excedido |
| -7 | Conexão recusada |
| -8 | Endereço indisponível/em uso |
| -9 | Desconectado |
| -10 | Permissão negada |
| -11 | Limite de recursos |
| -12 | Falha de verificação/protocolo TLS |
| -13 | Outra falha de transporte/protocolo HTTP |
| -14 | Redirecionamento inválido/excessivo |
| -15 | Cabeçalho ausente, tamanho desconhecido ou fim das linhas |
| -16 | Operação cancelada |

Intervalos inválidos do banco causam erro fatal separadamente. Falha de `http_send` não cria handle de resposta. Status HTTP positivo como 404 não é erro negativo. Os [testes locais do runtime](../../crates/astra-vm/src/native_services/http_client.rs) exercitam HTTP(S) real, POST binário, cabeçalhos duplicados de resposta, 201/404, redirecionamentos de mesma origem e rejeição entre origens, limites de corpo e prazo, rejeição de HTTPS não confiável e validação bem-sucedida com CA explícita. Não precisam de host externo.

Consulte [HttpServer](native-http-classes.md#httpserver) para servir HTTP/1.1, HTTP/2 e HTTP/3. Não há armazenamento de cookies, upgrade WebSocket ou túnel, nem mTLS. Relacionados: [WebSocket](native_services_ws.md), [TLS](native_services_tls.md), [TCP/UDP](native_services_net.md), [I/O](native_services_io.md), [QUIC](native_services_quic.md), [MQTT](native_services_mqtt.md).

## API de alto nível

Estas funções recebem strings ou objetos [Buffer](native_services_buffer.md) da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

| Função | Retorno (int) |
|---|---|
| http_request_url(method: &str, url: &str) | Cria um identificador de requisição a partir do método e da URL. |
| http_header_text(handle: int, name: &str, value: &str) | Acrescenta um cabeçalho de texto e retorna 0. |
| http_set_body_buffer(handle: int, data: [Buffer](native_services_buffer.md)) | Copia os bytes para o corpo da requisição e retorna 0. |
| http_set_body_file(handle: int, path: &str) | Seleciona um arquivo para envio e retorna 0. |
| http_send_to_file(handle: int, path: &str, limit: int) | Retorna um identificador de resposta. Substitui o arquivo apenas em 2xx dentro do limite de bytes. |
| http_read_body_into(handle: int, data: [Buffer](native_services_buffer.md)) | Lê o próximo bloco sem reduzir o destino. Retorna a quantidade de bytes ou 0 no fim. |
| http_add_root_buffer(handle: int, data: [Buffer](native_services_buffer.md)) | Adiciona um certificado de confiança DER e retorna 0. |

## Seleção de protocolo e servidor seguro

A operação 680 recebe o identificador da requisição e a versão (0 a 3). A 681 recebe o identificador da resposta e informa o protocolo. Na 1540, use os dois últimos argumentos para a configuração de servidor TLS e o transporte (2 para HTTPS com HTTP/2 ou HTTP/1.1, 3 para HTTP/3). Dois zeros mantêm HTTP simples. Na 1543, o campo 3 retorna a versão. Consulte [as classes e o exemplo de HTTPS](native-http-classes.md). HTTP/3 reutiliza sessões QUIC, aceita gzip, redirecionamentos HTTPS e proxy SOCKS5 com UDP ASSOCIATE sem autenticação. A seleção de versão é explícita e a porta UDP deve estar acessível.
