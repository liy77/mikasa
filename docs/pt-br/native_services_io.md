# Biblioteca @io: E/S, arquivos e processos

[English](../en/native_services_io.md) · [Referência do repositório](../native_services_io.md)

A biblioteca `@io` oferece arquivos binários com vários identificadores, diretórios, ambiente isolado, subprocessos e fluxos padrão. Funciona no interpretador, VM com verificação de ownership, JIT Cranelift e AOT hospedado Windows PE/Linux ELF; não é AOT independente. Veja o [guia de serviços](native-services.md). O JIT exige a feature jit. A entrada e a saída usam o banco binário verificado (área direta de 1 MiB e pool gerenciado de 31 MiB): endereços são deslocamentos em bytes, nunca ponteiros. A entrada textual UTF-8 tem comprimento explícito e não permite NUL embutido, salvo o separador do manifesto de processo. Todos os argumentos e retornos nas assinaturas abaixo são int (i64). Chamadas de leitura podem retornar menos bytes ou 0 no fim; a capacidade de escrita é explícita.

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
```

## API completa (operações 200–230)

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
| 229 | `file_copy(source: int, source_length: int, target: int, target_length: int)` | Bytes copiados; destino não pode existir |
| 230 | `stdin_pending()` | Bytes disponíveis no pipe; 0 quando está ocioso. Retorna 1 como sinal de prontidão para EOF ou arquivo redirecionado. Terminais não são consultados. Use somente `stdin_read`/`stdin_read_into` para consumir esse fluxo; não misture com leitura de linha do stdio. |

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

### Exemplo: arquivo binário com File e Buffer

Execute em diretório gravável, vazio e descartável. `File::open_exclusive` nunca sobrescreve arquivo existente; escreve e lê Buffers binários gerenciados e remove somente o arquivo novo que criou.

```mika
// Use an empty writable directory; never overwrite an existing file.
import { File } from @io
import { Buffer } from @buffer

func main() {
    file = File::open_exclusive("buffer-example.bin")
    if !file.valid() { println(file.status()) return }
    data = Buffer::from_bytes([0,255,65,66])
    println(file.write_from(data) == data.length())
    println(file.seek(0,0) == 0)
    received = Buffer::alloc(data.length())
    println(file.read_into(received) == 4 && received.get(1) == 255)
    data.free()
    received.free()
    println(file.close() == 0)
    println(File::remove("buffer-example.bin") == 0)
}
```

Arquivo executável: [file_buffer_roundtrip.mika](../../examples/native/file_buffer_roundtrip.mika). Cinco verificações imprimem `true`.

## Ambiente isolado da execução

As leituras herdam o ambiente do hospedeiro por padrão. As substituições e
remoções pertencem à execução lógica, não ao processo hospedeiro global.
Subprocessos iniciados por essa execução herdam essas alterações. No Windows,
chaves ASCII são normalizadas para maiúsculas. O limite é de 1024 alterações,
com 64 KiB por par chave/valor. As chaves não podem ser vazias nem conter o
sinal de igualdade ou NUL. Valores vazios são diferentes de chaves ausentes.

### Exemplo: ambiente e stdout binário com Buffer

Os helpers gerenciados de ambiente recebem chaves em texto e armazenam em Buffer; stdout recebe apenas os dados inicializados exatos. O overlay de ambiente lógico é descartado ao terminar a execução.

```mika
import { Buffer } from @buffer
import { env_set_text, env_get_into, stdout_write_from, stdout_flush } from @io

func main() {
    if env_set_text("MIKASA_EXAMPLE","hello") == 0 {
        result = Buffer::alloc(64)
        n = env_get_into("MIKASA_EXAMPLE",result)
        if n >= 0 {
            result.truncate(n)
            stdout_write_from(result)
            stdout_flush()
        }
        result.free()
    }
}
```

Arquivo executável: [env_buffer_example.mika](../../examples/native/env_buffer_example.mika). Imprime `hello`.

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
intervalo ativo do banco. A entrada é escrita em arquivo temporário antes de iniciar o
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

### Exemplo: Process e entrada finita por Buffer

Execute o próprio executável Astra confiável com argumento explícito `--version` e stdin finito. O manifesto é executável UTF-8 + NUL + argumento, armazenado em Buffer. Nenhum shell é usado. `Process` expõe status e stdout capturado.

```mika
import { Process } from @io
import { System } from @system
import { Buffer } from @buffer

func main() {
    executable = System::executable_path()
    n = executable.byte_len()
    manifest = Buffer::alloc(n+10)
    manifest.write(executable,0)
    manifest.set(n,0)
    manifest.write("--version",n+1)
    input = Buffer::from("finite input")
    process = Process::run_buffer_with_input(manifest,input,5000)
    manifest.free()
    input.free()
    if !process.valid() { println(process.status()) return }
    println(process.status())
    output = Buffer::alloc(4096)
    copied = process.stdout(output,0)
    if copied > 0 {
        output.truncate(copied)
        println(output.to_string())
    }
    output.free()
    process.close()
    return
}
```

Arquivo executável: [process_buffer_example.mika](../../examples/native/process_buffer_example.mika). Imprime status `0` e versão da Astra.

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

## Helpers procedurais com Buffer (compatibilidade)

Estas funções recebem strings ou objetos Buffer da biblioteca [@buffer](native_services_buffer.md), sem escolher offsets globais. O contrato de handles e status é o mesmo das operações abaixo.

- `file_open_path(path: &str, flags: int) -> int`
- `file_read_into(handle: int, data: Buffer) -> int`
- `file_write_from(handle: int, data: Buffer) -> int`
- `file_unlink_path(path: &str) -> int`
- `dir_create_path(path: &str, recursive: int) -> int`
- `stdout_write_from(data: Buffer) -> int`
- `stdin_read_into(data: Buffer) -> int`
- `stdin_pending() -> int`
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

## Classes gerenciadas File e Process

Importe File e Process de @io; File também é um export nomeado de @fs. Elas oferecem o mesmo serviço real de sistema operacional nos modos VM, VM com ownership, JIT opcional e AOT PE/ELF com broker, sem exigir offsets de bytes. Importe Buffer de @buffer. As funções existentes e seus códigos de retorno continuam disponíveis.

File e Process guardam um handle de serviço. Aberturas ou execuções independentes criam recursos independentes. Copiar um objeto cria um alias do mesmo handle; close invalida seus aliases. Não há fechamento RAII automático: chame close exatamente uma vez por recurso aberto com sucesso. Um construtor que falha conserva o erro negativo em status(); valid() retorna false. Após fechar o recurso, valid() retorna false e status() retorna -7.

### File

Todos os métodos retornam int (status ou bytes), exceto os construtores e valid(). O handle não é um descritor de arquivo do sistema operacional.

| Método | Argumentos | Resultado |
| --- | --- | --- |
| File::open | path: &str, flags: int | File usando as flags brutas descritas acima |
| File::open_read | path: &str | File; somente leitura (1) |
| File::open_write | path: &str | File; escrita/criação/truncamento (26), sobrescreve conteúdo anterior |
| File::open_append | path: &str | File; escrita/acréscimo/criação (22) |
| File::open_exclusive | path: &str | File; leitura/escrita/criação exclusiva (35), preserva arquivo existente |
| File::remove | path: &str | 0 ao remover; negativo em falha |
| valid | nenhum | bool; verifica recurso aberto e com seek |
| status | nenhum | 0 para arquivo válido com seek; erro de abertura ou da verificação caso contrário |
| read_into | data: Buffer | Bytes lidos, possivelmente 0 no fim do arquivo |
| read_into_at | data: Buffer, index: int, count: int | Bytes lidos para intervalo verificado do buffer |
| write_from | data: Buffer | Bytes escritos (toda a entrada quando bem-sucedido) |
| write_from_at | data: Buffer, index: int, count: int | Bytes escritos a partir do intervalo verificado |
| seek | delta: int, whence: int | Posição absoluta; 0=início, 1=atual, 2=fim |
| position | nenhum | Posição de byte atual, sem avançar |
| flush | nenhum | 0 em sucesso; não garante durabilidade |
| sync | nenhum | 0 em sincronização bem-sucedida pelo SO |
| set_length | length: int | 0 ao truncar ou estender |
| metadata_into | output: Buffer | 24 bytes no formato de metadados acima |
| close | nenhum | 0; invalida esse handle e suas cópias |

A consulta status/valid faz seek relativo zero: destina-se a arquivos regulares com seek e não altera a posição. Um fluxo especial sem seek pode falhar na verificação. Leitura e escrita preservam o tamanho alocado do Buffer: utilize o número retornado e leia ou escreva apenas o intervalo pretendido. A classe File preserva a semântica de leitura parcial e falhas de escrita do serviço bruto. Handles de Buffer inválidos e intervalos fora dos limites são verificados pelo Buffer (e podem causar trap); uma abertura File que falhou retorna seu erro original sem acessar o Buffer.

### Process

Process representa o resultado de um subprocesso concluído, não um processo vivo nem PID. Cada construtor inicia e aguarda sincronicamente um executável real com os limites de tempo e saída acima. Nenhum shell é inserido. O manifesto contém o executável e os argumentos UTF-8 separados por NUL, não um comando shell nem JSON. Um manifesto Buffer pode guardar exatamente os mesmos bytes. Não há aspas, divisão de argumentos ou execução de batch implícitas. Para stdin, as variantes WithInput enviam o conteúdo finito do Buffer seguido de EOF.

| Método | Argumentos | Resultado |
| --- | --- | --- |
| Process::run | manifest: &str, timeout_ms: int | Resultado Process ou erro de serviço negativo armazenado |
| Process::run_buffer | manifest: Buffer, timeout_ms: int | Mesmo resultado, manifesto em bytes |
| Process::run_with_input | manifest: &str, input: Buffer, timeout_ms: int | Resultado com stdin finito |
| Process::run_buffer_with_input | manifest: Buffer, input: Buffer, timeout_ms: int | Mesmo com manifesto Buffer |
| valid | nenhum | bool, indica se o handle do resultado existe (não se o código de saída é 0) |
| status | nenhum | Código de saída; -256 para término Unix sem código; erro de serviço negativo em falha |
| stdout_len | nenhum | Quantidade de bytes de stdout capturados |
| stderr_len | nenhum | Quantidade de bytes de stderr capturados |
| stdout | output: Buffer, stream_offset: int | Bytes copiados de stdout |
| stderr | output: Buffer, stream_offset: int | Bytes copiados de stderr |
| close | nenhum | 0; libera os fluxos capturados e invalida aliases |

Os métodos de saída conservam a capacidade do Buffer e copiam no máximo esse número de bytes a partir do offset do fluxo. Utilize o número retornado e decodifique apenas saída UTF-8 conhecida. Os dois resultados podem coexistir e ser lidos de forma independente até o fechamento dos seus handles. A classe de resultados concluídos não oferece spawn assíncrono, espera interativa, stdin interativo nem gerenciamento de processos descendentes.

### Exemplo completo: dois arquivos e resultados de subprocesso

Execute em uma pasta de trabalho descartável usando um dos modos de execução acima. Este exemplo versionado cria dois arquivos exclusivamente, verifica posições e bytes independentes, fecha os handles e remove apenas os próprios arquivos criados. Depois executa dois subprocessos reais com o executável do host atual, passando --version como argumento separado, verifica resultados independentes e imprime verificações de relógio. Veja [io_objects.mika](../../examples/native/io_objects.mika).

```mika
// Use a disposable writable directory. Files are created exclusively.
import { File, Process } from @io
import { System } from @system
import { Buffer } from @buffer

func main() {
    left = File::open_exclusive("managed-file-left.bin")
    right = File::open_exclusive("managed-file-right.bin")
    if !left.valid() || !right.valid() {
        if left.valid() { left.close(); File::remove("managed-file-left.bin") }
        if right.valid() { right.close(); File::remove("managed-file-right.bin") }
        println(false)
        return
    }
    data = Buffer::from_bytes([0,255,65,66])
    println(left.status() == 0 && right.status() == 0)
    println(left.write_from(data) == 4 && right.write_from_at(data,2,2) == 2)
    println(left.position() == 4 && right.position() == 2)
    println(left.seek(0,0) == 0 && right.position() == 2)
    received = Buffer::alloc(4)
    println(left.read_into(received) == 4 && received.get(0) == 0 && received.get(1) == 255)
    println(right.seek(0,0) == 0)
    println(right.read_into_at(received,1,2) == 2 && received.get(1) == 65 && received.get(2) == 66)
    info = Buffer::alloc(24)
    println(left.metadata_into(info) == 24 && info.read_int64_le(8) == 4)
    println(left.flush() == 0 && left.sync() == 0 && right.set_length(1) == 0)
    alias = left
    println(left.close() == 0 && !alias.valid() && alias.status() == -7 && right.valid())
    println(right.close() == 0)
    println(File::remove("managed-file-left.bin") == 0 && File::remove("managed-file-right.bin") == 0)
    println(File::open_read("managed-file-left.bin").status() == -2)
    data.free()
    received.free()
    info.free()

    // Run the current host executable with one explicit argument, no shell.
    exe = System::executable_path()
    n = exe.byte_len()
    manifest = Buffer::alloc(n + 10)
    manifest.write(exe,0)
    manifest.set(n,0)
    manifest.write("--version",n+1)
    p1 = Process::run(manifest.to_string(),5000)
    input = Buffer::from("finite input")
    p2 = Process::run_buffer_with_input(manifest,input,5000)
    println(p1.valid() && p2.valid() && p1.status() == 0 && p2.status() == 0)
    output = Buffer::alloc(256)
    count = p1.stdout(output,0)
    println(count > 0 && count == p1.stdout_len() && p1.stderr_len() == 0)
    println(p1.close() == 0 && !p1.valid() && p1.status() == -7 && p2.valid())
    println(p2.stdout(output,0) > 0 && p2.close() == 0)
    println(Process::run("",1000).status() == -1)
    manifest.free()
    input.free()
    output.free()

    stamp = System::monotonic_nanos()
    println(System::sleep_millis(1) == 0 && System::monotonic_nanos() >= stamp)
    println(System::process_id() > 0 && System::available_parallelism() > 0)
    println(System::platform().byte_len() > 0 && System::architecture().byte_len() > 0)
}
```
