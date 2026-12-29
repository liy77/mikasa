# Classes de filesystem (@fs)

[English](../en/native-fs-classes.md)

A biblioteca `@fs` oferece a classe `Fs` para arquivos e diretórios, `FileInfo` para metadados e a classe gerenciada `File` para I/O em fluxo. As funções limitadas `read_text_bounded`, `write_text_atomic`, `list_sorted` e `join_path` continuam disponíveis no nativo independente, VM e Rust conforme a documentação.

Os métodos escalares de Fs usam o filesystem real do sistema no AOT gerenciado, VM/JIT e Rust gerado. A classe gerenciada `File` e métodos binários `Buffer` usam o runtime de serviços explícito do Astra, sem transpilar silenciosamente para Rust. Execute o mesmo fonte escalar:

```sh
mikasa run --services examples/native/fs_classes.mika
mikasa run --backend vm examples/native/fs_classes.mika
mikasa run --backend rust examples/native/fs_classes.mika
```

## Escreva e inspecione

Execute em um diretório novo descartável. Todas as operações retornam resultados reais do sistema.

```mikasa
import { Fs } from @fs

func main() {
    println(Fs::write_text("hello.txt","hello") == 5)
    println(Fs::append_text("hello.txt","!") == 1)
    info = Fs::stat("hello.txt")
    println(info.is_file() && info.size == 6)
}
```

## API

| Método | Resultado |
| --- | --- |
| `Fs::stat(path)` | FileInfo (code, kind, size, modified_ns; não segue links simbólicos) |
| `Fs::exists(path)` | bool; false em erro, stat informa motivo |
| `Fs::mkdir(path, recursive)` | 0 em sucesso; permite criar pais |
| `Fs::write_text(path, text)` | Bytes UTF-8 escritos; cria ou trunca |
| `Fs::append_text(path, text)` | Bytes anexados; cria se não existir |
| `Fs::copy(source, target)` | Bytes copiados; destino exclusivo, não sobrescreve |
| `Fs::rename(source, target)` | 0; comportamento de substituição depende do SO |
| `Fs::remove_file(path)` | 0; remove um arquivo |
| `Fs::remove_dir(path)` | 0; remoção não recursiva |
| `info.valid(), is_file(), is_directory(), is_symlink()` | bool |
| `Fs::read_bytes(path, limit)` | Buffer gerenciado Astra, handle inválido em erro ou limite |
| `Fs::write_bytes(path, buffer)` | Bytes gerenciados Astra escritos |
| `Fs::list_into(path, buffer)` | Nomes UTF-8 ordenados separados por NUL; número de bytes |

Status -1 inválido, -2 não encontrado, -3 permissão, -4 já existe, -5 I/O, -6 capacidade, -7 handle inválido, -9 limite, -10 codificação. Em FileInfo, code 0 é sucesso; demais campos não têm significado quando há erro. kind 1 arquivo regular, 2 diretório, 3 link, 0 outros. Timestamp indisponível usa o mínimo de i64. Caminhos de até 32 KiB; escrita textual e leitura binária não têm teto fixo, e read_bytes reserva só o que o arquivo ocupa; continuam valendo os limites do pool Buffer, incluindo falha por esgotamento. Copy usa transferência eficiente do SO onde disponível; uma falha pode deixar um novo arquivo parcial. Para substituição atômica use `write_text_atomic`, não truncamento/escrita.

## Arquivos binários

```mikasa
import { Fs } from @fs
import { Buffer } from @buffer

func main() {
    payload = Buffer::from_bytes([0,255,1,66])
    println(Fs::write_bytes("sample.bin",payload))
    payload.free()
    output = Fs::read_bytes("sample.bin",64)
    if output.valid() {
        println(output.get(1))
        output.free()
    }
}
```

[Teste binário](../../examples/native/fs_bytes.mika) mostra leitura limitada, recusa de overflow e listagem ordenada no Astra. O [exemplo escalar](../../examples/native/fs_classes.mika) usa o mesmo fonte no nativo/VM/Rust. Consulte a [API de I/O completa](native_services_io.md) para handles independentes, leitura/escrita/seek/flush/sync, processos e streams padrão. As APIs têm autoridade normal do host; não são sandbox.

## Registros exatos e cursor de arquivo

`File.read_exact_into(buffer)` e `read_exact_into_at(buffer,index,count)` usam uma chamada de
serviço e retornam o número de bytes ou -6 no EOF inesperado. Um registro incompleto avança
o cursor pelos bytes realmente lidos, mas não modifica o destino. `read_into_at` e `write_from_at`
rejeitam índices negativos/inválidos e buffers encerrados antes de tocar no arquivo.
`File.rewind()`, `seek_end(delta)`, `write_text(text)` e `info() -> FileInfo` simplificam
movimento do cursor, escrita de texto e metadados do handle aberto. O
[exemplo executável](../../examples/native/io_exact.mika) verifica registro incompleto,
destino intacto, cursor, metadados e leitura exata de uma subfaixa. Esses métodos File usam
o runtime de serviços verificado, não AOT standalone nem Rust gerado.
