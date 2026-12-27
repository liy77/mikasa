# @tls — Cliente e servidor TLS

**API recomendada:** [Classes TLS](native-tls-classes.md), com instâncias independentes e Buffers gerenciados.

[English](../en/native_services_tls.md)

`@tls` implementa streams TLS 1.2/1.3 síncronos e reais sobre TCP, com rustls 0.23 e o provedor ring. É independente da API `http_guarded` com restrição de origem; não altera sua política. Importe funções nomeadas de `@tls` (alias `tls`) e auxiliares binários de `@buffer`. O banco de 1.048.576 bytes é privado de cada execução. Deslocamentos e comprimentos são quantidades de bytes i64 com sinal; intervalos físicos inválidos causam erro fatal. Textos usam UTF-8 sem NUL; dados TLS podem conter bytes arbitrários. Handles positivos são opacos, não sockets do sistema nem ponteiros. Resultados negativos são erros; verifique antes de usar e feche todos os recursos.

## Execução

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
mikasa vm native-services main.mika
```

Disponível na VM Astra, VM com ownership verificado, JIT Cranelift (requer recurso `jit`) e AOT x86-64 PE/ELF real e verificado por `native-services`. Este último executa código de máquina com acompanhante explícito para I/O do host, não tradução Rust nem fallback para interpretador. Não é um executável independente. `--wsl` executa ELF enquanto os serviços permanecem no host Windows. O acompanhante possui prazo de processo padrão de 120 segundos (`--timeout-seconds`). São serviços irrestritos do host, não sandbox; execute apenas programas confiáveis. Workers nativos não podem compartilhar o banco concorrentemente. Consulte [serviços compartilhados](native-services.md).

## API completa

Todas as funções retornam `int`; o número da operação identifica o ABI, mas prefira a função nomeada.

| Op | Assinatura pública | Retorno em caso de sucesso |
| ---: | --- | --- |
| 600 | `func int tls_client_config(bundled_roots: int)` | Cria configuração cliente (0: raízes vazias; 1: raízes incluídas) → handle |
| 601 | `func int tls_add_root(config: int, offset: int, length: int)` | Adiciona CA DER confiável → 0 |
| 602 | `func int tls_server_config(certificate: int, certificate_len: int, key: int, key_len: int)` | Cria configuração servidor com certificado final e chave DER → handle |
| 603 | `func int tls_set_alpn(config: int, offset: int, length: int)` | Define/limpa ALPN → 0 |
| 604 | `func int tls_connect(config: int, address: int, length: int, descriptor: int)` | Conecta e conclui handshake verificado → handle de stream |
| 605 | `func int tls_listen(config: int, address: int, length: int)` | Abre listener TLS → handle de listener |
| 606 | `func int tls_accept(listener: int, timeout_ms: int)` | Aceita e conclui handshake TLS → handle de stream |
| 607 | `func int tls_read(handle: int, offset: int, capacity: int)` | Lê texto claro → quantidade de bytes, 0 no EOF normal/capacidade zero |
| 608 | `func int tls_write(handle: int, offset: int, length: int)` | Escreve texto claro → quantidade parcial, até 16 KiB |
| 609 | `func int tls_shutdown(handle: int)` | Envia TLS close_notify → 0 |
| 610 | `func int tls_close(handle: int)` | Fecha configuração/listener/stream → 0 |
| 611 | `func int tls_local_addr(handle: int, offset: int, capacity: int)` | Endereço local (listener/stream) → quantidade de bytes UTF-8 |
| 612 | `func int tls_peer_addr(handle: int, offset: int, capacity: int)` | Endereço remoto (stream) → quantidade de bytes UTF-8 |
| 613 | `func int tls_read_timeout(handle: int, timeout_ms: int)` | Define timeout de leitura → 0 |
| 614 | `func int tls_write_timeout(handle: int, timeout_ms: int)` | Define timeout de escrita → 0 |
| 615 | `func int tls_alpn(handle: int, offset: int, capacity: int)` | Bytes ALPN negociados, 0 se ausente |
| 616 | `func int tls_version(handle: int)` | Versão IANA numérica (0x0303/0x0304) |
| 617 | `func int tls_cipher(handle: int)` | Suíte criptográfica IANA numérica |
| 618 | `func int tls_flush(handle: int)` | Descarrega saída TLS pendente → 0 |
| 619 | `func int tls_server_chain_config(chain: int, chain_len: int, key: int, key_len: int)` | Cria configuração servidor com cadeia DER (certificado final primeiro) e chave DER → handle |

## Configuração cliente/servidor e validação

Use `tls_client_config(1)` para raízes Mozilla/WebPKI incluídas ou `tls_client_config(0)` para repositório vazio, depois `tls_add_root` para adicionar raízes DER confiáveis. O cliente verifica cadeia, validade e SAN DNS/IP; não existe modo inseguro nem aceitação indiscriminada. O endereço TCP e o nome verificado são independentes. Servidores TLS recebem certificados e chaves DER do chamador; não autenticam certificado de cliente. Para servir TLS, carregue certificado e chave no banco, crie configuração servidor e ALPN opcional, abra com `tls_listen`, consulte o endereço escolhido por `tls_local_addr` (porta 0 para porta efêmera), depois `tls_accept`. Outra execução cliente conecta; o stream retornado aceita leitura/escrita. O listener mantém snapshot da configuração mesmo após fechar o handle original. Até 1.024 handles TLS simultâneos por execução, não reutilizados; até 512 raízes.

## Descritores e formatos binários

`tls_connect` recebe `host:porta` em UTF-8 (IPv6 entre colchetes) e descritor de 24 bytes com três campos i64 com sinal em little-endian. O nome verificado DNS/IP não inclui porta nem colchetes IPv6. Endereço/nome têm 1 a 1.024 bytes. Use `buffer_write_i64`.

| Posição | Campo |
| ---: | --- |
| +0 | Deslocamento do nome verificado no banco |
| +8 | Comprimento em bytes do nome |
| +16 | Timeout de conexão e handshake (ms) |

`tls_set_alpn`: concatene comprimentos de um byte não nulos seguidos dos bytes do protocolo, protocolos distintos e não vazios, até 4 KiB; comprimento total zero limpa a lista. `tls_alpn` devolve bytes negociados sem prefixo. Certificados DER e chaves privadas PKCS#1/PKCS#8/SEC1 em DER têm até 64 KiB cada. `tls_server_chain_config` recebe até 16 certificados DER começando pelo final (leaf), cada um precedido por comprimento sem sinal de 4 bytes em little-endian; inclua intermediários. Limpe os bytes da chave privada após usar; o banco não é um cofre de segredos.

## Exemplo: cliente local com TlsConfig e File

Execute contra um servidor TLS em `127.0.0.1:8443` cujo certificado seja válido para `localhost`; coloque a CA DER confiável em `ca.der` no diretório de trabalho. Abra com `File::open_read`, leia em Buffer gerenciado e use `TlsConfig::private_client` com validação antes de conectar. Não instale a CA de teste determinística globalmente.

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

Arquivo executável: [tls_buffer_client.mika](../../examples/native/tls_buffer_client.mika). Imprime `true` e 771 (TLS 1.2) ou 772 (TLS 1.3) em sucesso, depois fecha o stream.

## Leitura, escrita e timeouts

Leituras e escritas são parciais (escritas de até 16 KiB); repita usando a quantidade retornada e avançando os deslocamentos. Falha de escrita após aceitar texto claro deixa a entrega incerta e inutiliza a conexão; não reenvie cegamente. `tls_shutdown` envia close_notify e bloqueia novas escritas, mas permite leituras; EOF abrupto sem close_notify é falha TLS em vez de EOF normal. `tls_close` libera transporte do sistema mesmo sem close_notify. `tls_flush` descarrega saída pendente.

Timeouts: 0 significa infinito; caso contrário 1 a 86.400.000 ms. Conexão usa prazo único para endereços resolvidos e handshake, embora o DNS do sistema possa bloquear. O accept compartilha prazo entre aceitação TCP e handshake. Streams conectados usam timeout padrão de 30 segundos para leitura/escrita, cobrindo todos os registros TLS da chamada.

## Erros e limites

| Código | Significado |
| ---: | --- |
| -1 | Outra falha do sistema |
| -2 | Handle/tipo inválido |
| -3 | Entrada inválida |
| -4 | Timeout |
| -6 | Capacidade de saída insuficiente |
| -7 | Conexão recusada |
| -8 | Endereço indisponível/em uso |
| -9 | Desconexão/reset ou escrita encerrada |
| -10 | Permissão negada |
| -11 | Limite de handles/raízes |
| -12 | Validação de certificado ou erro de protocolo TLS |

Intervalos inválidos causam erro fatal separadamente. Quantidades de saída não incluem NUL. Não há mTLS, integração com repositório de confiança do sistema, política de revogação/OCSP personalizada, exportação de chaves, controle de cache de sessão, acesso concorrente/não bloqueante a streams ou adoção TLS de sockets existentes. Os [testes locais do runtime TLS](../../crates/astra-vm/src/native_services/tls.rs) exercitam IPv4/IPv6 reais (quando disponível), SAN DNS/IP, troca binária, ALPN, prazos, fechamento ordenado, identidades erradas, CA desconhecida e certificado expirado. Não contatam host externo. O [exemplo HTTPS local](../../examples/native/service_https_loopback.mika) exercita TLS real validado via HTTP. Relacionados: [HTTP(S)](native_services_http.md), [TCP/UDP](native_services_net.md), [QUIC](native_services_quic.md), [MQTT](native_services_mqtt.md), [I/O](native_services_io.md).

## API de alto nível

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

- `tls_connect_to(config: int, address: &str, name: &str, timeout_ms: int) -> int`
- `tls_read_into(handle: int, data: Buffer) -> int`
- `tls_write_from(handle: int, data: Buffer) -> int`
- `tls_add_root_buffer(handle: int, data: Buffer) -> int`
- `tls_local_into(handle: int, data: Buffer) -> int`

## PEM

621 · TlsConfig::server_pem(chain: Buffer, private_key: Buffer). Lê uma cadeia PEM em ordem folha-primeiro e chave PEM sem senha. Um par incompatível falha com -12. Até 16 certificados de 64 KiB, cadeia PEM de até 1 MiB e chave PEM de até 64 KiB. Apague os bytes da chave após o uso.
