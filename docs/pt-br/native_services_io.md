# Biblioteca @io: E/S, arquivos e processos

[English](../en/native_services_io.md) · [Referência do repositório](../native_services_io.md)

A biblioteca `@io` oferece arquivos binários com vários identificadores, diretórios, ambiente isolado, subprocessos e fluxos padrão. Funciona no interpretador, VM com verificação de ownership, JIT Cranelift e AOT hospedado Windows PE/Linux ELF; não é AOT independente. Veja o [guia de serviços](native-services.md). O JIT exige a feature jit. A entrada e a saída usam o banco binário verificado de 1 MiB: endereços são deslocamentos em bytes, nunca ponteiros. A entrada textual UTF-8 tem comprimento explícito e não permite NUL embutido, salvo o separador do manifesto de processo. Todos os argumentos e retornos nas assinaturas abaixo são int (i64). Chamadas de leitura podem retornar menos bytes ou 0 no fim; a capacidade de escrita é explícita.

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
```

## API completa (operações 200–228)

| Operação | Assinatura (retorna `int`) | Sucesso |
|---|---|---|
| 200 | `file_open(path: int, length: int, flags: int)` | Identificador positivo de arquivo |
| 201 | `file_read(handle: int, offset: int, length: int)` | Bytes lidos; 0 no fim |
| 202 | `file_write_all(handle: int, offset: int, length: int)` | Comprimento escrito |
| 203 | `file_seek(handle: int, delta: int, whence: int)` | Posição absoluta em bytes |
| 204 | `file_flush(handle: int)` | 0 |
| 205 | `io_close(handle: int)` | 0 (arquivo ou resultado de processo) |
| 206 | `path_metadata(path: int, length: int, offset: int, capacity: int)` | 24 bytes |
| 207 | `file_metadata(handle: int, offset: int, capacity: int)` | 24 bytes |
| 208 | `dir_create(path: int, length: int, recursive: int)` | 0 |
| 209 | `dir_list(path: int, length: int, offset: int, capacity: int)` | Quantidade de bytes |
| 210 | `file_unlink(path: int, length: int)` | 0 |
| 211 | `dir_remove(path: int, length: int)` | 0 |
| 212 | `env_get(key: int, key_len: int, offset: int, capacity: int)` | Comprimento do valor em bytes |
| 213 | `env_set(key: int, key_len: int, value: int, value_len: int)` | 0 |
| 214 | `env_unset(key: int, key_len: int)` | 0 |
| 215 | `process_run(manifest: int, length: int, timeout_ms: int)` | Identificador positivo do resultado do processo |
| 216 | `process_status(handle: int)` | Código de saída, ou -256 se encerrado por sinal no Unix |
| 217 | `process_stdout(handle: int, stream_offset: int, offset: int, capacity: int)` | Bytes copiados de stdout |
| 218 | `process_stderr(handle: int, stream_offset: int, offset: int, capacity: int)` | Bytes copiados de stderr |
| 219 | `file_sync(handle: int)` | 0 |
| 220 | `file_set_len(handle: int, length: int)` | 0 |
| 221 | `file_rename(old_path: int, old_length: int, new_path: int, new_length: int)` | 0 |
| 222 | `process_output_len(handle: int, stream: int)` | Comprimento do fluxo capturado |
| 223 | `process_run_with_input(manifest: int, length: int, input_descriptor: int, timeout_ms: int)` | Identificador positivo do resultado do processo |
| 224 | `stdin_read(offset: int, capacity: int)` | Bytes lidos; 0 no fim |
| 225 | `stdout_write(offset: int, length: int)` | Comprimento escrito |
| 226 | `stderr_write(offset: int, length: int)` | Comprimento escrito |
| 227 | `stdout_flush()` | 0 |
| 228 | `stderr_flush()` | 0 |

## Modos de arquivo, buffers e metadados

As flags de abertura são somadas: leitura=1, escrita=2, acréscimo=4,
truncamento=8, criação=16, criação exclusiva=32. É necessário solicitar
leitura ou escrita; flags que modificam o arquivo exigem escrita. Acréscimo
e truncamento são mutuamente exclusivos. Por exemplo, 35 significa
leitura + escrita + criação exclusiva (falha se o caminho já existir).
O parâmetro whence de seek é 0 para posição absoluta (não negativa), 1 para
a posição atual ou 2 para o fim do arquivo.

`file_read` pode retornar menos bytes que a capacidade; repita a leitura
até obter a quantidade desejada ou chegar ao fim. `file_write_all` tenta
escrever todos os bytes; em caso de erro, parte deles pode já ter sido escrita.
`file_flush` é o flush da API de arquivo, não uma garantia de durabilidade
(não há buffer adicional no serviço); `file_sync` solicita ao SO a persistência
dos dados e metadados. `file_set_len` trunca ou estende o arquivo. A substituição
por renomeação, as permissões e as alterações concorrentes seguem as regras
do SO hospedeiro; a remoção de diretório não é recursiva.

Os metadados ocupam 24 bytes, com três campos i64 assinados em little-endian:

| Deslocamento relativo em bytes | Significado |
|---|---|
| 0 | 1 arquivo regular, 2 diretório, 3 link simbólico, 0 outro |
| 8 | Comprimento do arquivo em bytes |
| 16 | Data de modificação em nanossegundos Unix assinados, i64::MIN se indisponível |

`path_metadata` não segue links simbólicos. `dir_create` aceita recursive=0
(cria apenas o diretório) ou 1 (cria os diretórios pais). `dir_list` retorna os
nomes UTF-8 ordenados, cada um terminado por um NUL, sem cabeçalho nem
terminador adicional. Capacidade insuficiente retorna -6 sem lista parcial.
Nomes que não são UTF-8 retornam -10.

### Exemplo: arquivo binário

Execute em um diretório gravável. A criação exclusiva preserva arquivos
preexistentes com o mesmo nome; somente o arquivo novo do exemplo é removido.

```mika
import { buffer_write_text, buffer_set, buffer_get, buffer_read_i64 } from @buffer
import { file_open, file_write_all, file_seek, file_read, file_metadata, io_close, file_unlink } from @io

func main() {
    n = buffer_write_text(0,"native-io-example.bin")
    h = file_open(0,n,35)
    if h <= 0 {
        println(h)
        return
    }
    buffer_set(128,0)
    buffer_set(129,255)
    println(file_write_all(h,128,2))
    println(file_metadata(h,256,24))
    println(buffer_read_i64(256 + 8))
    println(file_seek(h,0,0))
    count = file_read(h,128,2)
    if count == 2 {
        println(buffer_get(128))
        println(buffer_get(129))
    }
    println(io_close(h))
    println(file_unlink(0,n))
}
```

## Ambiente isolado da execução

As leituras herdam o ambiente do hospedeiro por padrão. As substituições e
remoções pertencem à execução lógica, não ao processo hospedeiro global.
Subprocessos iniciados por essa execução herdam essas alterações. No Windows,
chaves ASCII são normalizadas para maiúsculas. O limite é de 1024 alterações,
com 64 KiB por par chave/valor. As chaves não podem ser vazias nem conter o
sinal de igualdade ou NUL. Valores vazios são diferentes de chaves ausentes.

### Exemplo: ambiente e stdout binário

```mika
import { buffer_write_text } from @buffer
import { env_set, env_get, env_unset, stdout_write, stdout_flush } from @io

func main() {
    key_len = buffer_write_text(0,"MIKASA_EXAMPLE")
    val_len = buffer_write_text(128,"hello")
    if env_set(0,key_len,128,val_len) == 0 {
        n = env_get(0,key_len,256,64)
        if n >= 0 {
            stdout_write(256,n)
            stdout_flush()
        }
        env_unset(0,key_len)
    }
}
```

## Subprocessos e fluxos padrão

O manifesto é UTF-8: executável seguido de zero ou mais argumentos explícitos,
separados por bytes NUL. Um NUL no final representa um último argumento vazio,
não um terminador. O comprimento máximo do manifesto é de 65.536 bytes.
Nenhum shell implícito é inserido; no Windows é exigida a extensão explícita
.exe ou .com para evitar execução implícita de arquivos batch. A resolução do
programa e o diretório de trabalho seguem o SO hospedeiro. A operação 215
fecha stdin; a operação 223 fornece entrada finita.

A execução é síncrona, com timeout de 1 a 60.000 ms contado após a criação do
processo. Ao exceder o tempo ou o limite de saída, o serviço tenta encerrar e
recolher o filho direto, mas não gerencia toda a árvore de descendentes.
stdout e stderr capturados são fluxos binários independentes; leia-os por
deslocamento em bytes com `process_stdout` e `process_stderr`.
Use `process_output_len` com fluxo 0 para stdout ou 1 para stderr. A captura
combinada é limitada a 8 MiB por resultado e 32 MiB em todos os resultados
ativos. A captura usa arquivos temporários privados, verificados periodicamente
e com leitura limitada; não é uma cota rígida de disco. A limpeza ocorre sempre
que possível. Códigos de saída do Windows são inteiros não negativos de 32 bits
sem sinal; -256 significa especificamente encerramento sem código de saída no
Unix, não um erro comum do serviço.

Em `process_run_with_input`, o descritor de stdin contém dois campos i64
assinados em little-endian: no deslocamento relativo 0, o deslocamento da origem
no banco; no deslocamento 8, o comprimento em bytes. A capacidade é limitada ao
banco de 1 MiB. A entrada é escrita em arquivo temporário antes de iniciar o
filho e posicionada no início; um filho que não leia stdin não bloqueia um
escritor de pipe. O fim de arquivo ocorre após toda a entrada finita.

As operações 224–228 acessam os fluxos padrão reais do processo hospedeiro.
No AOT hospedado são os fluxos do broker, não o pipe privado de protocolo do
processo convidado. `stdin_read` bloqueia até obter entrada, fim de arquivo ou
erro do SO; não possui prazo por leitura, e o timeout externo do AOT não garante
o cancelamento de uma chamada bloqueada no broker. Escritas podem ter êxito
parcial se ocorrer erro do SO. Use flush explícito para liberar a saída
armazenada em buffer. Arquivos e pipes redirecionados aceitam bytes binários,
mas um console real do Windows pode exigir UTF-8 válido. Nenhum terminal novo
é aberto.

### Exemplo: executável explícito, argumento, stdin finito e stdout capturado

O executável atual é o hospedeiro Astra ao usar os comandos acima. O exemplo
solicita sua versão, sem alterações; a entrada finita é fornecida mesmo que o
programa escolhido não a consuma. Nenhum shell é usado.

```mika
import { buffer_write_text, buffer_set, buffer_write_i64 } from @buffer
import { current_exe } from @system
import { process_run_with_input, process_status, process_stdout, io_close, stdout_write, stdout_flush } from @io

func main() {
    n = current_exe(0,4096)
    if n <= 0 { return }
    buffer_set(n,0)
    arg_len = buffer_write_text(n + 1,"--version")
    body_len = buffer_write_text(8192,"example input")
    buffer_write_i64(9000,8192)
    buffer_write_i64(9008,body_len)
    h = process_run_with_input(0,n + 1 + arg_len,9000,3000)
    if h > 0 {
        println(process_status(h))
        copied = process_stdout(h,0,16384,4096)
        if copied > 0 {
            stdout_write(16384,copied)
            stdout_flush()
        }
        io_close(h)
    } else {
        println(h)
    }
}
```

## Identificadores, erros e limites

Os identificadores são valores i64 positivos, crescentes e exclusivos de uma
execução. Até 1024 recursos podem ficar ativos; identificadores fechados ou de
tipo incorreto são rejeitados. Feche arquivos e resultados de processo com
`io_close`; ao encerrar a execução, seus recursos ativos são liberados.
Identificadores não são descritores do SO nem IDs globais. Falhas esperadas
retornam estes códigos inteiros:

| Código | Significado |
|---|---|
| -1 | Argumentos ou faixa do banco inválidos |
| -2 | Caminho ou chave de ambiente ausente |
| -3 | Permissão negada |
| -4 | Já existe |
| -5 | Outra falha de E/S do SO |
| -6 | Capacidade de saída insuficiente |
| -7 | Identificador ausente, encerrado ou de tipo incorreto |
| -8 | Timeout do subprocesso |
| -9 | Limite do serviço ou valor não representável |
| -10 | UTF-8 inválido |

Operações desconhecidas provocam erro de execução. Use somente programas
confiáveis: o serviço concede E/S do hospedeiro, não é uma sandbox de arquivos
ou subprocessos. A execução protegida não autoriza essas operações e funções
Pure não podem acessar o gateway. O exemplo de composição em loopback local
também testa arquivo, ambiente e E/S binária nos modos de execução suportados.

## API de alto nível

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

- `file_open_path(path: &str, flags: int) -> int`
- `file_read_into(handle: int, data: Buffer) -> int`
- `file_write_from(handle: int, data: Buffer) -> int`
- `file_unlink_path(path: &str) -> int`
- `dir_create_path(path: &str, recursive: int) -> int`
- `stdout_write_from(data: Buffer) -> int`
- `stdin_read_into(data: Buffer) -> int`
- `env_get_into(key: &str, data: Buffer) -> int`
- `env_set_text(key: &str, value: &str) -> int`
- `write_file_buffer(path: &str, data: Buffer) -> int`

```mika
import { Buffer } from @buffer
import { write_file_buffer } from @io
func main() {
    content = Buffer::from("hello")
    println(write_file_buffer("example.txt",content))
    content.free()
}
```
