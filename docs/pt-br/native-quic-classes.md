# Classes de endpoint, conexão e stream QUIC

[English](../en/native-quic-classes.md)

Importe `QuicEndpoint`, `QuicConnection` e `QuicStream` de `@quic`.
Encapsulam QUIC v1 real (Quinn/Rustls TLS 1.3) sobre UDP na VM, fonte com
ownership verificado, JIT e AOT PE/ELF hospedado. Não implementam HTTP/3
nem expõem modo plano/inseguro. Veja a [ABI QUIC completa](native_services_quic.md).

## QuicEndpoint

| Método | Resultado |
|---|---|
| QuicEndpoint::client(address, alpn) | Vincula cliente com confiança pública WebPKI |
| QuicEndpoint::clientWithRoot(address, alpn, certificate: Buffer) | Usa uma CA privada DER confiável |
| QuicEndpoint::clientWithRoots(address, alpn, roots: Buffer) | Lista de CAs DER prefixadas por comprimento; vazio seleciona confiança pública |
| QuicEndpoint::server(address, alpn, certificate: Buffer, privateKey: Buffer) | Vincula servidor QUIC com certificado folha e chave DER |
| QuicEndpoint::serverChain(address, alpn, chain: Buffer, privateKey: Buffer) | Servidor com lista de cadeia DER folha primeiro |
| status(), valid() | Status de endpoint registrado e bool |
| localAddress(output: Buffer) | Endereço real vinculado |
| connect(address, verifiedName, timeout_ms) | Conexão verificada |
| accept(timeout_ms) | Conexão de entrada após autenticação TLS |
| close(), closeWith(errorCode, reason) | Fecha endpoint e seus descendentes |

Ambos os lados devem concordar no ALPN de 1–255 bytes. Endereços de socket são
numéricos e distintos do nome verificado; porta 0 é efêmera. A lista de raízes
do cliente substitui confiança pública se não estiver vazia. Registros da
cadeia/lista têm quatro bytes LE sem sinal de comprimento DER, seguidos de DER.
Construtores de certificado único fazem esse empacotamento automaticamente.
Não há mTLS.

## QuicConnection

| Método | Resultado |
|---|---|
| status(), valid() | Conexão registrada (não prova disponibilidade do peer) |
| peerAddress(output: Buffer) | Endereço numérico do peer |
| openBidi(timeout_ms), acceptBidi(timeout_ms) | Stream bidirecional |
| openUni(timeout_ms), acceptUni(timeout_ms) | Stream unidirecional de escrita/leitura |
| maxDatagram() | Máximo de bytes de datagrama negociado, ou 0 se não suportado |
| sendDatagram(data: Buffer, timeout_ms) | Envia datagrama sem garantia de entrega |
| receiveDatagram(data: Buffer, timeout_ms) | Recebe um datagrama completo |
| close(), closeWith(errorCode, reason) | Fecha conexão e seus streams |

## QuicStream

| Método | Resultado |
|---|---|
| status(), valid() | Stream registrado (não prova que ambas as metades continuam abertas) |
| receive(data: Buffer, timeout_ms), readInto(data: Buffer, timeout_ms) | Lê trecho, 0 no fim |
| write(data: Buffer, timeout_ms), writeAll(data: Buffer, timeout_ms) | Escrita parcial ou repetida |
| finish() | FIN na metade de escrita |
| reset(errorCode), stop(errorCode) | Aborta metade de envio ou recepção |
| close() | Libera stream |

Métodos de leitura/recepção requerem Buffer com capacidade suficiente;
receive, endereço e saída de datagrama truncam no sucesso, readInto preserva
capacidade. writeAll repete escritas parciais, com o timeout aplicado a cada
escrita nativa. Motivo de fechamento usa UTF-8 de até 1024 bytes e errorCode
deve caber em VarInt QUIC (0–2^62−1). Todos os timeouts são 1–60.000 ms.
Argumento local inválido retorna -3; identificador encerrado ou de tipo
incorreto retorna -2. Erros de transporte bruto, validação TLS, timeout e
metade de stream incompatível mantêm a semântica de erro de execução do
QUIC original (sem downgrade silencioso nem códigos negativos fabricados).
A validade de identificador não monitora saúde da conexão. A operação 423
somente de leitura informa endpoint=1, conexão=2, stream=3 ou encerrado=-2
sem criar runtime ou fazer E/S.

Cópias compartilham identificador; fechar invalida as demais. Fechar endpoint
invalida conexões e streams; fechar conexão invalida seus streams. Endpoints
cliente/servidor independentes e streams abertos têm IDs próprios. Não há
compartilhamento de estado com workers nativos.

## Exemplo: endpoint local independente

Vincula um socket QUIC real em loopback com porta efêmera; não conecta nem
faz handshake TLS. O exemplo easy_quic_class_loopback.mika usa o peer
native_quic_service verificado existente, CA de teste confiável, stream real e
eco binário. Nunca use chave privada de teste em produção.

```mika
import { QuicEndpoint } from @quic
import { Buffer } from @buffer

func main() {
    endpoint = QuicEndpoint::client("127.0.0.1:0","mika-quic/1")
    if endpoint.valid() {
        addr = Buffer::alloc(128)
        if endpoint.localAddress(addr) > 0 { println(addr.toString()) }
        addr.free()
        endpoint.close()
    } else { println(endpoint.status()) }
}
```
