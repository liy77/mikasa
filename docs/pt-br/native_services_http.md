# @http — Cliente HTTP e HTTPS

**API recomendada:** [Classes HTTP](native-http-classes.md), com instâncias independentes e Buffers gerenciados.

[English](../en/native_services_http.md)

`@http` é um cliente HTTP(S) síncrono real, baseado em reqwest, runtime Tokio interno e rustls com ring. Fornece métodos de requisição, cabeçalhos duplicados, corpos binários, status de resposta, redirecionamentos limitados de mesma origem e HTTPS verificado. É um serviço irrestrito de rede do host, distinto da API `http_guarded` com restrição de origem, cuja política não foi alterada.

Importe funções nomeadas de `@http` e auxiliares de `@buffer`. O banco verificado de 1.048.576 bytes é privado de cada execução. Deslocamentos e comprimentos são quantidades de bytes i64 com sinal. Textos usam UTF-8 sem NUL; valores de cabeçalhos e corpos podem conter bytes binários. Handles são inteiros positivos opacos, não descritores do sistema. Confira resultados negativos e feche requisições e respostas separadamente; IDs não são reutilizados. Até 32 handles HTTP simultâneos por execução, separados dos handles TLS.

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

## Construção de requisições e descritores

O método deve ser token HTTP válido, de 1 a 32 bytes. URLs devem ser HTTP(S) com host/porta válidos, até 4 KiB, sem fragmentos, credenciais embutidas ou espaços. `http_append_header` acrescenta e preserva nomes duplicados; o parser HTTP padrão valida nomes e valores. O cliente controla Host, Content-Length, Transfer-Encoding, Connection, Upgrade, TE, Trailer, Keep-Alive e cabeçalhos de proxy; valores fornecidos pelo chamador são rejeitados. O descritor de valor de 16 bytes para `http_append_header` consiste em dois campos i64 com sinal em little-endian, codificados com `buffer_write_i64`:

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

`http_headers` e `http_final_url` só copiam quando a saída completa cabe e podem ser relidos. Limites: 64 cabeçalhos de requisição, 64 KiB de cabeçalhos serializados, nomes de até 256 bytes, valores de até 8 KiB. `http_set_body` substitui o corpo por cópia dos bytes do banco, até 1 MiB.

## Exemplo: requisição GET local

Inicie um servidor HTTP local em `127.0.0.1:8080` que devolva texto em `/`. O exemplo define Accept pelo descritor de valor, configura timeout de 5 segundos, imprime status HTTP e tamanho integral do corpo e lê bytes em blocos. Fecha os dois recursos. Para resposta 200 com corpo `hello` sem quebra de linha, imprime 200, 5 e depois os bytes 104, 101, 108, 108, 111.

```mika
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { http_request, http_append_header, http_set_timeout, http_send, http_status, http_body_len, http_body_read, http_close } from @http

func main() {
    method_len = buffer_write_text(0,"GET")
    url_len = buffer_write_text(64,"http://127.0.0.1:8080/")
    request = http_request(0,method_len,64,url_len)
    if request <= 0 { println(request); return }
    name_len = buffer_write_text(256,"Accept")
    value_len = buffer_write_text(512,"text/plain")
    buffer_write_i64(768,512)
    buffer_write_i64(776,value_len)
    if http_append_header(request,256,name_len,768) != 0 || http_set_timeout(request,5000) != 0 {
        http_close(request)
        return
    }
    response = http_send(request)
    if response > 0 {
        println(http_status(response))
        println(http_body_len(response))
        mut count = http_body_read(response,4096,4096)
        while count > 0 {
            for i in 0..count { println(buffer_get(4096 + i)) }
            count = http_body_read(response,4096,4096)
        }
        if count < 0 { println(count) }
        http_close(response)
    } else { println(response) }
    http_close(request)
    return
}
```

Para HTTPS e POST binário, use a [fixture HTTPS local](../../examples/native/service_https_loopback.mika), que espera um servidor HTTPS de eco local retornando 201, um arquivo `peer.addr` com sua URL e um arquivo `ca.der` confiável no diretório de execução. Confere três bytes binários da resposta, CA explicitamente confiável e fechamento dos handles. As [credenciais TLS exclusivas para testes](../../crates/astra-vm/src/native_services/test_tls/) são fixtures públicas determinísticas, nunca credenciais de produção. Veja [TLS](native_services_tls.md) para certificados e streams criptografados.

## HTTPS, redirecionamentos e prazos

HTTPS usa âncoras WebPKI incluídas; `http_add_root` acrescenta certificados CA DER confiáveis (até 512 âncoras totais). Validação de cadeia, validade e identidade DNS/IP permanece ativa. Não há callback inseguro. Redirecionamentos desativados por padrão (3xx retornado como recebido); configure 1 a 10 para permitir somente redirecionamentos com mesma origem exata. Origem inclui esquema, host e porta. Mudar de origem ou rebaixar HTTPS falha, evitando vazamento de cabeçalhos de autorização personalizados; uma requisição explícita separada pode mirar outro destino autorizado. Não usa proxy do ambiente, tentativas automáticas, pool persistente nem descompressão automática.

Timeout total padrão de 30 segundos; faixa válida de 1 a 86.400.000 ms, nunca infinito. Cobre conexão, redirecionamentos e download integral do corpo. `http_send` mantém configuração reutilizável e retorna handle distinto de resposta que possui cabeçalhos, URL, corpo e cursor. Status 4xx/5xx são dados de status, não erros de transporte. Leituras do corpo avançam o cursor; zero significa EOF ou capacidade zero. Limite do corpo da resposta: 8 MiB por resposta e 32 MiB totais de corpos retidos. Exceder tamanho falha (inclusive respostas chunked) em vez de truncar; leia em blocos dentro do banco. Entidades comprimidas são devolvidas como recebidas.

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

Intervalos inválidos do banco causam erro fatal separadamente. Falha de `http_send` não cria handle de resposta. Status HTTP positivo como 404 não é erro negativo. Os [testes locais do runtime](../../crates/astra-vm/src/native_services/http_client.rs) exercitam HTTP(S) real, POST binário, cabeçalhos duplicados de resposta, 201/404, redirecionamentos de mesma origem e rejeição entre origens, limites de corpo e prazo, rejeição de HTTPS não confiável e validação bem-sucedida com CA explícita. Não precisam de host externo.

Suporta HTTP/1.1 com os recursos atuais das dependências do repositório. Não há servidor HTTP, promessa de HTTP/2 ou HTTP/3, proxy configurável, armazenamento de cookies, upload por streaming/callbacks de corpo, upgrade WebSocket ou túnel, mTLS nem compressão transparente. Relacionados: [TLS](native_services_tls.md), [TCP/UDP](native_services_net.md), [I/O](native_services_io.md), [QUIC](native_services_quic.md), [MQTT](native_services_mqtt.md).

## API de alto nível

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

- `http_request_url(method: &str, url: &str) -> int`
- `http_header_text(handle: int, name: &str, value: &str) -> int`
- `http_set_body_buffer(handle: int, data: Buffer) -> int`
- `http_read_body_into(handle: int, data: Buffer) -> int`
- `http_add_root_buffer(handle: int, data: Buffer) -> int`
