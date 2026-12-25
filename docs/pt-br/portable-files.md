# Arquivos com limites e caminhos portáveis

[English](../en/portable-files.md)

As funções abaixo estão no módulo **fs** do transpilador Rust do Mikasa, da VM do Astra, do AOT nativo direto e do JIT com a opção ativada. Os atalhos já existentes mantêm o comportamento. O modo com ownership verificado ainda não oferece estas funções do sistema de arquivos do host. O nativo e o JIT aceitam os quatro imports nomeados abaixo.

| Função | Resultado |
| --- | --- |
| join_path(base, relative, style) | Result<String,String> |
| read_text_bounded(path, max_bytes) | Result<String,String> |
| list_sorted(path, max_entries) | Result<Vec<String>,String> |
| write_text_atomic(path, text) | Result<(),String> |

- **join_path** aplica os separadores do estilo posix, windows ou host. Aceita só um segundo caminho relativo, sem segmento de diretório pai ou prefixo de unidade/dispositivo do Windows. A operação é textual, não resolve os caminhos reais nem assegura que o alvo esteja contido numa pasta. Preserva a base, exceto pela forma das barras no estilo Windows. Outras regras de nomes e permissões cabem ao sistema.
- **read_text_bounded** lê um arquivo regular sem redirecionamento no componente final, com limite de 0 a 16 MiB. Texto vazio é sucesso. UTF-8 inválido e tamanho excedido são erros distintos. Um arquivo já maior que o limite é recusado, e se crescer durante a leitura a função lê no máximo o limite mais um byte para detectar o excesso. Não é uma fotografia coerente de um arquivo em escrita concorrente.
- **list_sorted** retorna os nomes UTF-8 imediatos, e não caminhos, em ordem comum de strings. Entrega a lista completa ou um erro. O limite do chamador é de até 4.096 entradas e até 1 MiB no total dos nomes. Não é uma fotografia de um diretório em mudança.
- **write_text_atomic** grava até 16 MiB de UTF-8 em uma pasta temporária nova ao lado do destino, sincroniza o arquivo temporário e realiza a substituição por uma única renomeação no mesmo sistema de arquivos. Se a preparação ou a renomeação falhar, não trunca o arquivo anterior nem publica uma substituição parcial. A limpeza da pasta temporária é feita quando possível. Não garante durabilidade após queda de energia, não coordena escritores concorrentes e não conserva modo, ACL ou identidade do arquivo anterior. Regras do sistema ou do compartilhamento podem impedir a substituição.

Os códigos incluem `invalid_path`, `invalid_byte_limit`, `byte_limit_exceeded`, `invalid_entry_limit`, `entry_limit_exceeded`, `invalid_utf8`, `invalid_utf8_name`, `not_found`, `not_regular_file`, `not_directory`, `permission_denied` e `io_error`. O retorno de erro não mostra o caminho nem o conteúdo recebido. Examine o Result antes de tratar uma escrita como concluída.

As três últimas funções requerem o efeito `fs` quando o código declara `needs`; `join_path` é pura. A anotação não concede permissões do sistema. As chamadas operam com a autoridade normal do processo. Verificar o componente final não impede corridas nas pastas acima dele nem substitui isolamento do sistema operacional.

Caminhos relativos seguem o diretório de trabalho do processo. O Astra começa na pasta da chamada; o Rust gerado e executado pelo Mikasa normalmente começa em `dist/rust`. Para comparar os backends no sistema real, use os mesmos caminhos absolutos autorizados. Arquivos de teste do Astra mantêm caminhos virtuais próprios.


## Exemplo completo: operações com arquivos

Use os atalhos de @fs para operações simples no transpilador Rust e VM comum. O exemplo completo exibido na página da biblioteca cria uma pasta exclusiva em um diretório de trabalho descartável, verifica as operações e remove apenas os arquivos que criou. Não o execute em um diretório compartilhado. AOT direto e JIT aceitam o subconjunto nomeado de quatro operações abaixo, sem implicar suporte às demais funções legadas.

No modo VM comum, read_lines é um alias de read; copy e rename executam as operações do sistema operacional e retornam bool. O atalho legado list conserva sua representação histórica por backend: no Rust, texto com caminhos separados por nova linha; na VM, vetor de nomes. Para uma lista ordenada e com limites, use list_sorted.

Este programa com arquivos virtuais usa as quatro operações verificadas; a execução de teste abaixo não altera os arquivos originais.

```mika
import { join_path, read_text_bounded, list_sorted, write_text_atomic } from @fs

#[needs()]
func String example_path() {
    return match join_path("C:/assets", "ui/inventory.mui", "windows") {
        Ok(path) => path,
        Err(code) => code
    }
}

#[needs(fs, io)]
func main() {
    println(example_path())
    println(match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => text,
        Err(code) => code
    })
    match read_text_bounded("fixture/z.txt", 1) {
        Ok(_) => { println("unexpected") },
        Err(code) => { println(code) }
    }
    match list_sorted("fixture", 2) {
        Ok(entries) => {
            println(entries[0])
            println(entries[1])
        },
        Err(code) => { println(code) }
    }
    match list_sorted("fixture", 1) {
        Ok(_) => { println("unexpected") },
        Err(code) => { println(code) }
    }
    match write_text_atomic("fixture/z.txt", "replacement") {
        Ok(_) => {},
        Err(code) => { println(code) }
    }
    println(match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => text,
        Err(code) => code
    })
}
```

## Teste com arquivos virtuais

A partir da raiz do repositório:

    astra test examples/mikasa/portable-fs.mika --file fixture/a.txt=examples/mikasa/portable-fs-a.txt --file fixture/z.txt=examples/mikasa/portable-fs-z.txt

O exemplo lista a.txt antes de z.txt, informa os dois limites rejeitados e substitui z.txt pelo texto replacement no ambiente virtual. Não altera as fontes dos arquivos de teste no disco. Não rode a mutação num diretório real se não quiser substituir o arquivo. O teste de integração roda os dois backends reais em diretórios descartáveis:

    python tests/portable_files_cli.py --mikasa path-to-mikasa --astra path-to-astra

## Perfil JIT de leitura com autorização explícita

Com o recurso `jit`, `astra jit-hosted-file` executa o mesmo subconjunto fechado em código de máquina gerado por Cranelift. O host confere e compila a fonte antes de ler o único caminho autorizado. O programa recebe um conjunto fixo de bytes UTF-8 para a execução; não pode abrir outros arquivos, listar ou escrever. A saída tem limite de 64 KiB e só é entregue após sucesso. Não usa VM ou WSL e não é uma sandbox. O JIT comum, com o recurso `jit`, já executa as funções nomeadas de `fs` acima; este perfil hospedado continua sendo só a leitura autorizada de um arquivo.

```sh
astra jit-hosted-file tests/fixtures/hosted_file_main.mika --allow-read examples/mikasa/portable-fs-a.txt --trace
```

O limite fica no código como um literal de 0 a 65.536 bytes; o convidado não fornece caminho. Os códigos de erro são os mesmos do perfil nativo hospedado. O log identifica o caminho de execução sem imprimir o conteúdo do arquivo.

## Listar e substituir com o AOT hospedado

Use `astra native-hosted-list FILE.mika --allow-list ABSOLUTE_DIR --trace` para autorizar exatamente um diretório. A listagem não percorre subdiretórios nem lê arquivos. O resultado contém nomes ordenados e exige até 64 KiB de JSON UTF-8; uma entrada inválida ou um limite excedido recusa toda a lista.

```mikasa
import { list_names_limit, list_json } from hosted_file
func main() {
    match list_names_limit(128) {
        Ok(size) => list_json(),
        Err(code) => println("list failed: {}", code),
    }
}
```

Use `astra native-hosted-write FILE.mika --allow-write ABSOLUTE_FILE --trace` para substituir um único arquivo com texto literal UTF-8 (até 64 KiB). O host grava e sincroniza um temporário no mesmo diretório e só renomeia depois do sucesso do ramo nativo. Pode criar um destino ausente. Sem truncar, excluir ou copiar como alternativa; visibilidade atômica não garante durabilidade após queda de energia.

```mikasa
import { write_text_atomic } from hosted_file
func main() {
    match write_text_atomic("saved by Mikasa") {
        Ok(bytes) => println(bytes),
        Err(code) => println("write failed: {}", code),
    }
}
```

### Usar as mesmas importações de fs

As rotas hospedadas aceitam uma única operação e um match exaustivo em main. O nome literal deve corresponder ao último componente do caminho absoluto autorizado separadamente. Não é uma permissão implícita. read_text_bounded aceita de 0 a 65536 bytes; list_sorted aceita de 0 a 4096 entradas e o índice projetado precisa existir. write_text_atomic recebe texto literal. A autorização não segue links e não concede acesso geral ao sistema.

```mikasa
import { read_text_bounded } from @fs
func main() {
    match read_text_bounded("notes.txt", 4096) {
        Ok(text) => println(text),
        Err(code) => println(code),
    }
}
```

```sh
astra native-hosted-file main.mika --allow-read /absolute/path/notes.txt --trace
```

Para comparar com a VM, execute-a a partir do diretório do arquivo. O adaptador hospedado não cobre caminhos dinâmicos, várias operações, AOT independente nem JIT.

## File: API gerenciada

O módulo @fs também disponibiliza File para os serviços nativos de I/O compartilhados. Use File::openRead(path), File::open(path, flags), os métodos readInto(Buffer), writeFrom(Buffer), seek, sync e close sem offsets brutos. Essa é a mesma classe de @io, não uma mudança nos retornos das funções legadas de @fs. Consulte a [API da classe File, códigos de erro e exemplo de duas instâncias](native_services_io.md).

### Leitura limitada (2026-12-25)

Duas rodadas independentes de 60 amostras no Linux x86-64, AMD EPYC 9V74, CPU 2, usam o mesmo arquivo ASCII de 4 KiB lido 101 vezes e conferem cada byte da saída. Mediana / p95 em milissegundos:

| Programa | Principal | Repetição | Executável |
|---|---:|---:|---:|
| Mikasa (SSE2) | 0,8573 / 1,1479 | 0,8738 / 1,1131 | 12,47 KiB |
| Mikasa (anterior) | 0,8693 / 1,2305 | 0,9031 / 1,1142 | 12,39 KiB |
| Blood | 0,9809 / 1,4688 | 1,0135 / 1,2924 | 149,05 KiB |
| Rust | 1,0398 / 1,4028 | 1,0687 / 1,2647 | 4,41 MiB |
| C | 0,9848 / 1,1881 | 1,0365 / 1,2700 | 15,95 KiB |

O Mikasa teve a menor mediana nas duas rodadas. O runtime nativo verifica 64 bytes ASCII por vez com SSE2 e usa o validador UTF-8 existente para os demais caracteres e o trecho final. A abertura a cada leitura, os limites e a validação foram preservados; não há cache do conteúdo do arquivo. A espera de subprocessos com timeout do Python adicionava aproximadamente 1 ms por consulta periódica em algumas execuções. O script atualizado usa espera bloqueante com prazo imposto por sinal para **todos** os concorrentes. As medições com espera antiga e as do WSL2 estão preservadas; não misture máquinas ou métodos de espera. C valida apenas ASCII, não UTF-8 geral: o resultado não implica superioridade em qualquer operação de arquivos.

[Dados principais](../benchmarks/fs-read-blocking-first-2026-12-25.json) · [Repetição](../benchmarks/fs-read-blocking-repeat-2026-12-25.json) · [Controles de espera antiga](../benchmarks/fs-read-polling-controls-2026-12-25.json) · [Medições anteriores no WSL2](../benchmarks/fs-read-confirmation-2026-12-25.json) · [Reprodução](../../scripts/benchmarks/fs/README.md).

### Substituição atômica sincronizada (Linux overlay, 2026-12-25)

As mesmas dez substituições de 54 bytes foram medidas duas vezes no Linux x86-64, AMD EPYC 9V74, CPU 2, no sistema de arquivos overlay da nuvem. Três aquecimentos e 60 amostras intercaladas por rodada; todos os bytes finais conferidos. Mediana / p95 em milissegundos:

| Programa | Principal | Repetição | Executável |
|---|---:|---:|---:|
| Mikasa (O_SYNC) | 4,4275 / 5,1455 | 4,3373 / 6,6920 | 12,34 KiB |
| Mikasa (anterior) | 4,4562 / 5,3387 | 4,4424 / 6,6342 | 12,27 KiB |
| Blood | 4,8694 / 6,5471 | 4,8126 / 6,5080 | 131,48 KiB |
| Rust | 4,8748 / 6,1937 | 5,0728 / 6,7441 | 4,40 MiB |
| C | 4,7931 / 5,8466 | 4,6459 / 7,9856 | 15,82 KiB |

O Mikasa teve a menor mediana nas duas rodadas. No Linux x86-64, o backend nativo usa [escrita sincronizada de integridade integral do arquivo (O_SYNC)](https://man7.org/linux/man-pages/man2/open.2.html) para conteúdo não vazio de até 4 KiB, com fsync explícito para conteúdos vazios e maiores. Criação exclusiva do temporário, sincronização de dados e metadados do arquivo, fechamento antes da renomeação e substituição atômica permanecem. Falhas no fechamento impedem a substituição. Assim como no teste original, o diretório pai não é sincronizado. A versão anterior e os concorrentes chamam fsync explicitamente. Não é uma prova de durabilidade após falha; o resultado no overlay da nuvem não representa o ext4 nem o Windows. O histórico com medidas do ext4 e p95s foi preservado.

[Dados principais](../benchmarks/fs-write-osync-first-2026-12-25.json) · [Repetição](../benchmarks/fs-write-osync-repeat-2026-12-25.json) · [Reprodução](../../scripts/benchmarks/fs/README.md).

### Histórico: substituição atômica sincronizada (WSL2 ext4, 2026-12-25)

No WSL2 Ryzen 7 5700G, CPU 2, ext4, cada processo substituiu dez vezes o mesmo arquivo de 54 bytes, criando arquivo temporário exclusivo e fazendo escrita, `fsync` do arquivo, fechamento e renomeação. O diretório pai não foi sincronizado. A inicialização do processo está incluída; compilação e verificação estão fora da medição. Os bytes foram conferidos após cada execução. Foram três aquecimentos e 30 amostras; uma repetição independente usou 40. Mediana / p95 em milissegundos:

| Programa | Principal | Repetição | Bytes do executável |
|---|---:|---:|---:|
| Mikasa | 22.6915 / 60.9580 | 22.0751 / 26.6427 | 12483 |
| Blood | 23.0479 / 34.5499 | 22.2161 / 29.6582 | 220552 |
| Rust | 22.9269 / 31.3447 | 22.3723 / 27.2039 | 4503800 |
| C | 21.8690 / 30.3387 | 20.9171 / 25.7813 | 16216 |

C teve a menor mediana nas duas rodadas; as diferenças entre Mikasa e Blood são pequenas diante da variação entre execuções. Mikasa usa sua biblioteca nativa; os demais programas fazem as operações diretamente e diferem em permissões, tratamento de erros, limpeza, tentativas e durabilidade. Não é um teste de consistência após falha nem um resultado universal. [Dados completos](../benchmarks/fs-write-synced-2026-12-25.json), [repetição](../benchmarks/fs-write-synced-repeat-2026-12-25.json), [método e reprodução](../../scripts/benchmarks/fs/README.md).
