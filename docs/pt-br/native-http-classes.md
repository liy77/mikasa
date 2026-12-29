# Classes de cliente e servidor HTTP

[English](../en/native-http-classes.md)

Importe `HttpRequest` e `HttpResponse` de `@http`. As classes encapsulam o
serviço real Hyper, reqwest e rustls; funcionam na VM, fonte com ownership verificado,
JIT Cranelift e AOT PE/ELF hospedado. Não são fallback de transpilação Rust,
AOT independente ou API http_guarded restrita a uma origem. Veja a
[ABI HTTP completa](native_services_http.md) para limites e códigos de status.

[Criar e enviar](#httprequest) · [Ler a resposta](#httpresponse) · [Abrir um servidor](#httpserver) · [Responder](#serverrequest)

Os métodos de configuração e fechamento retornam 0 em caso de sucesso. Um resultado negativo indica [erro do serviço](native_services_http.md). Confira o retorno de cada chamada. As cópias compartilham o mesmo identificador. Feche a requisição e cada resposta separadamente.

## HttpRequest

| Método | Retorno | Comportamento |
|---|---|---|
| HttpRequest::create(method: &str, url: &str) | [HttpRequest](#httprequest) | Cria uma requisição com um método HTTP válido e uma URL HTTP(S) absoluta. Rejeita credenciais na URL, fragmentos e espaços. |
| HttpRequest::get(url: &str) | [HttpRequest](#httprequest) | Cria uma requisição GET reutilizável. Use send ou start para enviá-la. |
| HttpRequest::post(url: &str) | [HttpRequest](#httprequest) | Cria uma requisição POST vazia. Escolha o formato do corpo antes do envio. |
| HttpRequest::head(url: &str) | [HttpRequest](#httprequest) | HEAD consulta metadados e omite o corpo da resposta. |
| HttpRequest::put(url: &str) | [HttpRequest](#httprequest) | PUT envia a representação completa do recurso. |
| HttpRequest::patch(url: &str) | [HttpRequest](#httprequest) | PATCH aplica alterações parciais no formato aceito pelo servidor. |
| HttpRequest::delete(url: &str) | [HttpRequest](#httprequest) | DELETE solicita a remoção do recurso indicado. |
| HttpRequest::options(url: &str) | [HttpRequest](#httprequest) | OPTIONS consulta as opções de comunicação disponíveis. |
| HttpRequest::trace(url: &str) | [HttpRequest](#httprequest) | TRACE solicita um diagnóstico de eco. Evite enviar dados sensíveis. |
| HttpRequest::connect(url: &str) | [HttpRequest](#httprequest) | Cria um pedido CONNECT. A API de respostas não expõe túneis. |
| HttpRequest::query_request(url: &str) | [HttpRequest](#httprequest) | QUERY envia uma consulta no corpo. Defina o Content-Type esperado pelo servidor. |
| protocol(version: int) | int | Seleciona 0 (automático), 1, 2 ou 3. Retorna 0 ou -3 para uma seleção inválida. |
| status() | int | Retorna 0 para uma requisição aberta, o erro de criação em caso de falha ou -2 após close. |
| valid() | bool | Verifica se status() é 0 sem se conectar ao servidor. |
| header(name: &str, value: &str) | int | Adiciona um cabeçalho de texto e preserva repetições. Host, Content-Length e outros campos de transporte são reservados. |
| header_bytes(name: &str, value: [Buffer](native_services_buffer.md)) | int | Copia o valor em bytes. Nomes inválidos e caracteres de controle proibidos retornam -3. |
| body(data: [Buffer](native_services_buffer.md)) | int | Substitui o corpo por uma cópia dos bytes. A entrada pode ser liberada após a chamada. |
| body_file(path: &str) | int | Verifica o arquivo e o reabre a cada envio para leitura em blocos. Mantenha-o acessível até o fim da transferência. |
| body_text(text: &str) | int | Substitui o corpo pelos bytes UTF-8 do texto. Defina o tipo de conteúdo em separado. |
| timeout(milliseconds: int) | int | Define o prazo total, incluindo o corpo. O padrão é 30.000 ms. Zero desativa o prazo e valores negativos retornam -3. |
| redirects(limit: int) | int | Segue até esse número de redirecionamentos na mesma origem. O padrão é zero. Valores negativos retornam -3. |
| add_root(certificate: [Buffer](native_services_buffer.md)) | int | Adiciona um certificado de autoridade em DER. DER inválido retorna -12. A verificação permanece ativa. |
| append_body(data: [Buffer](native_services_buffer.md)) | int | Acrescenta uma cópia dos bytes ao corpo em memória. Retorna -3 se o corpo vier de arquivo. |
| json(text: &str) | int | Substitui o corpo pelo texto e adiciona Content-Type application/json. A função não valida o JSON. |
| bearer(key: &str) | int | Adiciona o cabeçalho Authorization com o esquema Bearer. Passe apenas o token. |
| query(name: &str, value: &str) | int | Codifica e acrescenta um par à consulta da URL, preservando os pares anteriores. |
| form_field(name: &str, value: &str) | int | Inicia ou amplia um corpo application/x-www-form-urlencoded. O primeiro campo substitui o corpo de outro formato. |
| part(name: &str, file_name: &str, media_type: &str, data: [Buffer](native_services_buffer.md)) | int | Adiciona uma parte multipart/form-data. Use texto vazio para omitir o nome do arquivo ou o tipo de mídia. |
| cross_origin() | int | Permite mudar de origem se redirects estiver ativo. Cabeçalhos personalizados podem ser encaminhados. Evite segredos nesses campos. |
| system_roots() | int | Inclui os certificados de confiança do sistema junto às raízes da biblioteca. |
| limit(bytes: int) | int | Limita a resposta descomprimida em bytes. Zero remove o limite. Uma resposta maior falha com -6. |
| compressed() | int | Negocia gzip e descomprime a resposta. Os tamanhos conhecidos se referem aos bytes descomprimidos. |
| proxy(url: &str) | int | Por padrão o cliente se conecta diretamente. HTTP/1.1 e HTTP/2 aceitam uma URL de proxy ou texto vazio para as configurações do sistema. HTTP/3 exige SOCKS5 com UDP ASSOCIATE quando há proxy. |
| connect_ahead() | int | Agenda um HEAD em segundo plano para a raiz da origem, sem caminho original, consulta, cabeçalhos ou corpo. O retorno não garante conexão. |
| start() | [HttpResponse](#httpresponse) | Inicia o envio e devolve a resposta em fluxo. Use wait e read_into ou read_line. Fechar a resposta cancela o trabalho pendente. |
| download(path: &str) | [HttpResponse](#httpresponse) | Grava o corpo 2xx no caminho e informa os bytes em body_length. Remove o arquivo incompleto. Para preservar um arquivo anterior, use send_to_file. |
| send_to_file(path: &str, limit: int) | [HttpResponse](#httpresponse) | Grava o corpo 2xx em arquivo temporário e substitui o destino após concluir dentro do limite de bytes. Outros status mantêm o corpo em memória. |
| send_checked(expected_status: int) | int | Envia e armazena o corpo inteiro, confere o status e descarta a resposta. Retorna o tamanho em bytes, -13 se o status divergir ou -3 para um valor esperado fora de 100–599. Propaga erros de transporte. |
| send() | [HttpResponse](#httpresponse) | Aguarda a resposta inteira. Cada envio cria uma resposta independente. Consulte status inclusive em 4xx e 5xx. |
| close() | int | Libera a requisição e invalida suas cópias. Respostas já obtidas continuam disponíveis. |

Use `request.send_checked(200)` para medir uma resposta sem guardar seu identificador. Zero é uma resposta válida com corpo vazio. Reutilize a requisição e feche-a no fim. Para consultar o status recebido, os cabeçalhos ou o corpo, use `send()`. O método `send_checked` está disponível na VM e no AOT com serviços.

## HttpResponse

| Método | Retorno | Comportamento |
|---|---|---|
| valid() | bool | Verifica se a resposta está aberta. Um 404 ou um fluxo pendente ainda pode ser válido. |
| protocol() | int | Aguarda os cabeçalhos e informa 1, 2, 3 ou o erro de transporte. |
| status() | int | Retorna o código HTTP ou um erro negativo. Em fluxos pode aguardar os cabeçalhos. |
| ok() | bool | Retorna verdadeiro para status HTTP de 200 a 299. |
| wait(milliseconds: int) | int | Aguarda o fluxo. Retorna 0 se pendente, 1 com cabeçalhos e 2 se houver bytes ou fim do corpo. Uma resposta em memória retorna 2. |
| read_line(data: [Buffer](native_services_buffer.md)) | int | Lê a próxima linha do fluxo sem CR/LF. Zero indica linha vazia e -15 indica fim. Com -6, tente de novo com mais espaço. |
| body_length() | int | Retorna os bytes armazenados ou salvos, independentemente do cursor. Em fluxo de tamanho desconhecido retorna -15. |
| receive(data: [Buffer](native_services_buffer.md)) | int | Lê o próximo bloco e reduz o destino aos bytes copiados. Com destino não vazio, zero indica fim. |
| read_into(data: [Buffer](native_services_buffer.md)) | int | Lê o próximo bloco sem redimensionar. Reutilize a mesma alocação e consuma apenas os bytes indicados pelo retorno. |
| final_url(data: [Buffer](native_services_buffer.md)) | int | Copia a URL após os redirecionamentos, ajusta o tamanho do destino e retorna a quantidade de bytes. |
| headers(data: [Buffer](native_services_buffer.md)) | int | Copia todos os registros, inclusive repetições, no formato binário descrito na ABI. Retorna os bytes copiados. |
| header(name: &str, data: [Buffer](native_services_buffer.md)) | int | Copia a primeira ocorrência sem diferenciar maiúsculas. Retorna o tamanho ou -15 se ausente. |
| header_at(name: &str, occurrence: int, data: [Buffer](native_services_buffer.md)) | int | Copia a ocorrência pelo índice a partir de zero. Índices negativos retornam -3 e ausentes retornam -15. |
| close() | int | Libera a resposta e cancela leituras pendentes. Todas as cópias ficam inválidas. |

Para ler um corpo grande, aloque um [Buffer](native_services_buffer.md) de tamanho fixo e repita read_into enquanto o retorno for positivo. O cursor avança a cada leitura. Em caso de erro, o tamanho do destino permanece igual. Para cabeçalhos ou linhas, -6 indica espaço insuficiente.

## Exemplo: GET HTTP local com [Buffer](native_services_buffer.md) gerenciado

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

Arquivo executável: [http_buffer_get.mika](../../examples/native/http_buffer_get.mika). Imprime `200`, `5`, `hello`.

## Importações diretas com Rust gerado

`import {HttpRequest} from @http` também funciona com `syntax = "rust"`. Declare o motor no `properties.kson`: `mikasa-http = { path = "../mikasa/crates/mikasa-http" }`.

### Métodos específicos de Rust gerado

Em Rust gerado, use fatias de bytes no lugar de [Buffer](native_services_buffer.md). A resposta é fechada quando sai de escopo. Use `Option` para distinguir ausência de um valor vazio.

| Método | Uso |
|---|---|
| HttpRequest.bodyBytes(data) | Transfere os bytes para o corpo sem fazer uma cópia explícita. |
| HttpRequest.sendLines(cancel, line) | Chama line para cada linha. Retorne false ou ative a flag de cancelamento para interromper. |
| HttpRequest.download(path, progress) | Informa os bytes gravados e o tamanho opcional. Retorne false para cancelar. |
| HttpResponse.bytes() | Empresta o corpo inteiro sem avançar o cursor. |
| HttpResponse.intoBytes() | Consome a resposta e devolve um vetor de bytes. |
| HttpResponse.text() | Decodifica UTF-8 com substituição de sequências inválidas. |
| HttpResponse.header_bytes(name, occurrence) | Obtém os bytes originais da ocorrência indicada, a partir de zero. |
| HttpResponse.headerRecords() | Devolve um vetor com todos os registros binários de cabeçalho. |

### HttpStream

Em Rust gerado, start() devolve um HttpStream. Descartá-lo cancela o trabalho pendente.

| Método | Uso |
|---|---|
| wait(milliseconds) | Espera progresso e devolve 0, 1, 2 ou um erro negativo. |
| protocol() | Informa a versão recebida ou o erro da transferência. |
| status() | Aguarda o código HTTP ou erro de transporte. |
| ok() | Verifica se o status está entre 200 e 299. |
| read_into(output) | Lê um bloco na fatia de saída e retorna o número de bytes. |
| nextLine() | Devolve a próxima linha sem terminador ou None no fim. |
| length() | Devolve o tamanho anunciado ou None. |
| header(name) | Obtém a primeira ocorrência em UTF-8 válido, se houver. |
| header_bytes(name, occurrence) | Obtém os bytes da ocorrência indicada, a partir de zero. |
| headerRecords() | Serializa todos os cabeçalhos inclusive os duplicados. |
| final_url() | Aguarda os cabeçalhos e retorna a URL efetiva. |
| finish() | Consome o fluxo e reúne os bytes ainda não lidos numa resposta. |

## Servidor HTTP/1.1 (Native AOT com serviços)

```mika
import { HttpServer, ServerRequest } from @http
func main() {
    server = HttpServer::listen("127.0.0.1:8080")
    if !server.valid() { println(server.status()); return }
    req = server.accept(10000)
    if req.valid() {
        println(req.target())
        status = req.respond_text(200,"text/plain","Hello",1000)
        println(status)
    }
    _closed = server.close()
}
```

Disponível nas rotas Astra VM, VM com ownership e Native AOT com serviços, sem transpilação
Rust. Execute `astra native-services main.mika`. O [exemplo loopback](../../examples/native/http_server.mika)
testa servidor e cliente reais no mesmo processo. O teste também inclui JIT quando
habilitado; Os dois modos de geração Rust não implementam essas classes.

## HttpServer

| Método | Retorno | Comportamento |
|---|---|---|
| HttpServer::listen(address: &str) | [HttpServer](#httpserver) | Escuta em IPv4 ou IPv6 numérico com porta. Use 127.0.0.1:0 para obter uma porta local livre. |
| HttpServer::listen_https(address: &str, config: TlsConfig) | [HttpServer](#httpserver) | Abre HTTPS em TCP com ALPN h2 e http/1.1. A configuração pode ser fechada depois. |
| HttpServer::listen_http3(address: &str, config: TlsConfig) | [HttpServer](#httpserver) | Abre HTTP/3 sobre UDP com QUIC e TLS 1.3. Requer uma configuração de servidor. |
| status() | int | Retorna 0 se o servidor estiver aberto ou um erro negativo de abertura ou de identificador. |
| valid() | bool | Verifica se o servidor está aberto antes de aceitar conexões. |
| address() | str | Retorna o endereço efetivo, incluindo a porta atribuída. |
| accept(timeout_ms: int) | [ServerRequest](#serverrequest) | Aguarda a requisição completa. O prazo inclui conexão, cabeçalhos e corpo. Verifique se status() retornou -4 por tempo esgotado. |
| close() | int | Para de aceitar conexões e libera o servidor. Feche separadamente as requisições aceitas. |

## ServerRequest

| Método | Retorno | Comportamento |
|---|---|---|
| status() | int | Retorna 0 para uma troca aberta, um erro negativo de accept ou -2 após o encerramento. |
| valid() | bool | Verifica se ainda é possível ler ou responder à requisição. |
| protocol() | int | Versão recebida pelo servidor, 1, 2 ou 3. Retorna -2 após responder ou fechar. |
| method() | str | Retorna o verbo HTTP, como GET ou POST. |
| target() | str | Retorna o caminho e a consulta opcional, como /items?page=2. |
| body_length() | int | Retorna o tamanho do corpo recebido em bytes. Use-o para dimensionar o destino. |
| body_into(output: [Buffer](native_services_buffer.md)) | int | Copia o corpo inteiro e ajusta o destino. Retorna os bytes copiados ou -6 sem escrita parcial. |
| header_into(name: &str, occurrence: int, output: [Buffer](native_services_buffer.md)) | int | Copia um cabeçalho sem diferenciar maiúsculas, com índice a partir de zero. Retorna o tamanho, -15 se ausente ou -6 se faltar espaço. |
| respond(status: int, content_type: &str, body: [Buffer](native_services_buffer.md), timeout_ms: int) | int | Envia bytes e encerra a troca. Aceita status de 200 a 599. Use corpo vazio para 204, 205 e 304. HEAD omite o corpo. |
| respond_text(status: int, content_type: &str, body: &str, timeout_ms: int) | int | Envia texto UTF-8 com as mesmas regras de respond. O tipo de mídia deve conter de 1 a 256 bytes ASCII imprimíveis. |
| close() | int | Descarta uma requisição sem resposta e libera a conexão. Fechar de novo retorna -2. |

### Limites do servidor

As restrições de enquadramento a seguir valem para listen, o servidor HTTP/1.1 sem TLS.

Erros de validação antes do envio deixam a requisição aberta. Uma tentativa de escrita consome a requisição, mesmo quando falha.

- Até 16 KiB de headers, 64 campos, 1 MiB de corpo, 32 handles e prazo de 1–60.000 ms.
  Status negativos: -2 handle inválido, -3 argumento, -4 timeout, -5 I/O, -6 buffer insuficiente,
  -11 limite, -13 framing inválido, -15 header ausente. Buffer pequeno não recebe escrita parcial.
  Rejeita Content-Length duplicado, Transfer-Encoding, Expect, upgrade, Host ausente,
  linhas sem CRLF e target em forma absoluta.

## HTTP/2, HTTP/3 e QUERY

Use `protocol(0)` para negociação automática de HTTP/1.1 ou HTTP/2 em HTTPS. Use `1` para HTTP/1.1, `2` para exigir HTTP/2 (conhecimento prévio no HTTP sem TLS) ou `3` para HTTP/3 com QUIC, TLS 1.3 e ALPN h3. Verifique o retorno antes de enviar. Uma seleção inválida preserva a configuração anterior. A resposta informa a versão recebida. Em HTTP/3, use uma URL https com porta UDP acessível.

A biblioteca reutiliza a conexão QUIC quando a origem e a configuração TLS coincidem. Para aceitar gzip, chame `compressed()`. O limite definido com `limit(bytes)` é aplicado ao conteúdo descomprimido. Use `redirects(n)` para seguir até n redirecionamentos HTTPS. A mudança de origem exige `cross_origin()`. A biblioteca remove Authorization e Cookie nessa mudança. Evite chaves em cabeçalhos personalizados.

Para usar um proxy com HTTP/3, configure `proxy("socks5://127.0.0.1:1080")` com um serviço que aceite UDP ASSOCIATE sem autenticação. O proxy resolve o destino. O cliente verifica o certificado do servidor original. O transporte QUIC rejeita proxy HTTP comum, seleção automática de proxy e túneis CONNECT com -3. A falha não causa uma conexão direta por fora do proxy.

O método [QUERY](https://www.rfc-editor.org/rfc/rfc10008.html) aceita uma consulta no corpo. O servidor define o formato e pode anunciá-lo em Accept-Query. Use `query_request` para o verbo e `query` para adicionar um parâmetro à URL. O exemplo requer uma API que aceite JSON e um certificado confiável.

```mika
import { HttpRequest, HttpResponse } from @http
func main() {
    req = HttpRequest::query_request("https://api.example.com/search")
    if req.protocol(2) != 0 { req.close(); return }
    req.query("lang","pt")
    req.json("{\"active\":true}")
    result = req.send()
    println(result.status())
    println(result.protocol())
    result.close()
    _closed = req.close()
}
```

## Servidor HTTPS local

Salve o exemplo abaixo em `https_server.mika`. Use [TlsConfig](native-tls-classes.md) para carregar a cadeia PEM, começando pelo certificado do servidor, e a chave privada correspondente. O exemplo aceita arquivos menores que 64 KiB. Para testar localmente, crie um par temporário em uma pasta vazia. Proteja a chave e mantenha-a fora do repositório.

```sh
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" -keyout key.pem -out chain.pem
mikasa run --services https_server.mika
```

```mika
import { HttpServer, ServerRequest } from @http
import { TlsConfig } from @tls
import { Buffer } from @buffer
import { File } from @io

func Buffer load_bytes(path: &str) {
    data = Buffer::alloc(65536)
    file = File::open_read(path)
    if !file.valid() { data.free(); return data }
    mut used = 0
    mut n = 1
    while n > 0 && used < data.length() {
        n = file.read_into_at(data,used,data.length()-used)
        if n > 0 { used += n }
    }
    file.close()
    if n < 0 || used == data.length() { data.free(); return data }
    data.truncate(used)
    return data
}

func main() {
    chain = load_bytes("chain.pem")
    key = load_bytes("key.pem")
    if !chain.valid() || !key.valid() { println("Cannot read TLS files"); return }
    config = TlsConfig::server_pem(chain,key)
    key.fill(0)
    key.free()
    chain.free()
    if !config.valid() { println(config.status()); return }
    server = HttpServer::listen_https("127.0.0.1:8443",config)
    config.close()
    if !server.valid() { println(server.status()); return }
    println(server.address())
    mut serving = true
    while serving {
        req = server.accept(30000)
        if !req.valid() { serving = false }
        else {
            println(req.method())
            println(req.protocol())
            if req.target() == "/hello" {
                _sent = req.respond_text(200,"text/plain","Hello, Mikasa!",5000)
            } else {
                _missing = req.respond_text(404,"text/plain","Unknown path",5000)
            }
        }
    }
    _closed = server.close()
}
```

Em outro terminal, na mesma pasta, faça a requisição antes de 30 segundos de inatividade. Use um curl compilado com o protocolo indicado.

```sh
curl --http2 --cacert chain.pem https://127.0.0.1:8443/hello
curl --http1.1 --head --cacert chain.pem https://127.0.0.1:8443/hello
```

Para HTTP/3, substitua `listen_https` por `listen_http3`, reinicie o programa e execute `curl --http3-only --cacert chain.pem https://127.0.0.1:8443/hello`. TCP e UDP podem usar o mesmo número de porta em servidores distintos. O exemplo imprime o método e o protocolo de cada requisição. A resposta a HEAD omite o corpo. Em produção, use uma cadeia assinada para o nome real do serviço.

Os dois listeners seguros aceitam até 32 conexões simultâneas por servidor e até 32 requisições na fila. A conexão expira após 60 segundos. A aplicação recebe uma requisição por chamada de accept. O envio entrega a resposta ao transporte assíncrono e consome o identificador. O retorno zero confirma a entrega à fila local. O cliente pode se desconectar antes de ler os dados.
