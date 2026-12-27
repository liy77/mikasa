# Classes de configuração, listener e stream TLS

[English](../en/native-tls-classes.md)

Importe `TlsConfig`, `TlsListener` e `TlsStream` de `@tls`. Usam TCP
nativo verificado com Rustls na VM, fonte com ownership verificado, JIT
Cranelift e AOT PE/ELF hospedado. A validação de confiança e hostname continua
obrigatória. Veja a [ABI TLS completa](native_services_tls.md).

## TlsConfig

| Método | Resultado |
|---|---|
| TlsConfig::client() | Cliente com raízes públicas WebPKI inclusas |
| TlsConfig::private_client() | Cliente com confiança vazia; adicione CA privada para concluir handshake |
| TlsConfig::server(certificate: Buffer, private_key: Buffer) | Configuração de servidor com certificado folha DER e chave |
| TlsConfig::server_chain(chain: Buffer, private_key: Buffer) | Cadeia DER precedida de comprimentos e chave DER |
| TlsConfig::server_pem(chain: Buffer, private_key: Buffer) | Lê uma cadeia PEM em ordem folha-primeiro e chave PEM sem senha. Um par incompatível falha com -12. |
| status(), valid() | 0 ativo, erro negativo; validade booleana |
| add_root(certificate: Buffer) | Adiciona CA DER confiável ao cliente |
| alpn(protocol) | Define um ID ALPN de 1–255 bytes; vazio limpa lista |
| alpn_list(wire: Buffer) | Define múltiplos IDs ALPN em sequência com comprimento de um byte |
| connect(address, verified_name, timeout_ms) | TlsStream verificado a partir do cliente |
| listen(address) | TlsListener a partir do servidor |
| close() | Libera somente configuração |

Não existe opção de aceitar qualquer certificado. A confiança vazia falha de
forma segura. Endereço TCP e nome DNS/IP validado são distintos. O servidor
aceita chave DER PKCS#8/SEC1/PKCS#1 e certificados DER. A cadeia começa
pelo certificado folha; cada certificado é precedido de quatro bytes LE de
comprimento. Não reutilize chaves públicas de teste em produção. Libere os
Buffers de chave privada após criar a configuração. Listener ou stream
conectado retém sua configuração mesmo se o identificador original for fechado.

## TlsListener

| Método | Resultado |
|---|---|
| status(), valid() | Status do identificador ativo e bool |
| local_address(output: Buffer) | Endereço real vinculado (porta 0 é efêmera) |
| accept(timeout_ms) | Novo TlsStream servidor após handshake |
| close() | Libera listener, sem fechar streams aceitos |

## TlsStream

| Método | Resultado |
|---|---|
| status(), valid() | Identificador registrado, não prova que peer permanece conectado |
| receive(output: Buffer), read_into(output: Buffer) | Lê trecho, 0 no fim; primeiro trunca e segundo preserva capacidade |
| write(data: Buffer), write_all(data: Buffer) | Escrita parcial ou repete até concluir |
| read_timeout(milliseconds), write_timeout(milliseconds) | Prazo por operação |
| local_address(output: Buffer), peer_address(output: Buffer) | Endereços de socket |
| alpn(output: Buffer), version(), cipher() | Bytes ALPN negociados, IDs numéricos de versão/cifra TLS |
| flush() | Libera saída criptografada pendente |
| shutdown() | Envia close-notify; ainda é necessário fechar |
| close() | Libera stream |

Contagens e status mantêm a API TLS subjacente. No sucesso de leitura/endereço/
ALPN, Buffer é truncado para a quantidade escrita; em erro permanece intacto.
write_all pode ter enviado parte dos bytes antes de um erro posterior; o prazo
configurado aplica-se a cada escrita nativa, não à mensagem inteira.
Cada configuração/listener/stream é separado; cópias compartilham o identificador,
e fechar uma invalida as demais. A operação interna somente de leitura 620
retorna tipo (1 cliente, 2 servidor, 3 listener, 4 stream, -2 encerrado).
Não tenta handshake nem consulta estado de rede. Sem mTLS, desvio inseguro
de certificado, compartilhamento concorrente com workers nativos ou integração
com confiança do SO.

## Exemplo: TLS com CA privada verificada usando File e Buffer

Um servidor TLS escuta em `127.0.0.1:8443` com certificado válido para `localhost`. Coloque a CA DER confiável em `ca.der`. `File` lê o certificado em um Buffer gerenciado e `TlsConfig::private_client` verifica o peer.

```mika
// Local TLS server: 127.0.0.1:8443, DNS identity localhost.
// ca.der is the trusted CA in the working directory.
import { File } from @io
import { TlsConfig, TlsStream } from @tls
import { Buffer } from @buffer

func main() {
    file = File::open_read("ca.der")
    if !file.valid() { println(file.status()) return }
    ca = Buffer::alloc(65536)
    mut total = 0
    mut count = 1
    while count > 0 && total < ca.length() {
        count = file.read_into_at(ca,total,ca.length()-total)
        if count > 0 { total += count }
    }
    file.close()
    if total <= 0 || count < 0 { println(count); ca.free(); return }
    ca.truncate(total)
    config = TlsConfig::private_client()
    if !config.valid() { println(config.status()); ca.free(); return }
    added = config.add_root(ca)
    ca.free()
    if added != 0 { println(added); config.close(); return }

    stream = config.connect("127.0.0.1:8443","localhost",5000)
    config.close()
    println(stream.valid())
    if stream.valid() {
        println(stream.version())
        stream.shutdown()
        stream.close()
    } else { println(stream.status()) }
}
```

Arquivo executável: [tls_buffer_client.mika](../../examples/native/tls_buffer_client.mika). Imprime a verificação da conexão e a versão TLS.

### Subfaixas de Buffer gerenciado

`TlsStream.read_into_at(buffer,index,count)`, `write_from_at` e `write_all_from_at`
operam sobre uma faixa de bytes existente e validada sem copiar para Buffer
intermediário. Faixas inválidas retornam -3, buffers encerrados -2. A recepção
preserva os bytes fora da faixa, podendo retornar uma contagem menor.
`write_all_from_at` pode enviar parte dos bytes antes de erro e observa o timeout
já configurado por escrita. A verificação de certificados e a negociação TLS
não mudam. O teste loopback usa sentinelas ao redor da carga binária.

## HTTPS com HTTP/2 e HTTP/3

Passe a configuração para HttpServer::listen_https ou HttpServer::listen_http3. Cada listener usa uma cópia independente e configura ALPN. [Gerar certificados, servir e testar com curl](native-http-classes.md).
