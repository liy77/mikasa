# Arquivos ZIP (@zip)

[English](../en/native_services_zip.md)

`@zip` cria, enumera, verifica e extrai arquivos ZIP32 reais inteiramente em memória. Suporta membros armazenados (método 0) e DEFLATE (método 8), nomes UTF-8, caminhos relativos aninhados, CRC-32 e descritores de dados padrão de 32 bits. A compressão usa libdeflate 1.27.1 (níveis 0–12); a descompressão usa zlib-rs 0.6.10 estrito. O ZIP não abre nem segue caminhos do sistema de arquivos. Importe `@buffer` para acesso binário e [I/O nativo](native_services_io.md) somente se desejar salvar os bytes do arquivo.

É um serviço nativo verificado para Astra VM, VM com ownership, JIT e AOT hospedado (`astra native-services FILE.mika`). O AOT executa código de máquina x86-64 PE/ELF real com o runtime intermediário; não é transpilação Rust nem execução ZIP no modo independente `astra native`. Consulte [serviços nativos compartilhados](native-services.md).

## Classe ZipArchive (recomendada)

Importe `ZipArchive` de `@zip` para uma instância de arquivo com memória gerenciada própria. Crie um membro a partir de texto ou bytes ou abra um Buffer contendo um ZIP existente. A classe não expõe offsets do banco nem descritores.

```mika
import { Buffer } from @buffer
import { ZipArchive } from @zip

func main() {
    archive = ZipArchive::createText("hello.txt","Hello from Mikasa!",1024,12)
    if archive.valid() {
        println(archive.count())
        println(archive.verify())
        size = archive.size(0)
        if size >= 0 {
            contents = Buffer::alloc(size)
            written = archive.extract(0,contents)
            if written >= 0 {
                contents.truncate(written)
                println(contents.toString())
            }
            contents.free()
        }
        archive.free()
    }
}
```

Saída esperada: 1, 1, Hello from Mikasa! Veja o [exemplo integrado de múltiplos arquivos e codecs](../../examples/native/compression_archive_classes.mika) para instâncias independentes, aliases e verificações de round trip.

| Fábrica estática | Finalidade |
| --- | --- |
| `ZipArchive::createSingle(name: &str, input: Buffer, capacity: int, level: int) -> ZipArchive` | cria um membro binário; possui uma alocação ZIP limitada pela capacidade |
| `ZipArchive::createText(name: &str, text: &str, capacity: int, level: int) -> ZipArchive` | cria um membro de texto UTF-8, níveis 0–12 |
| `ZipArchive::fromBuffer(input: Buffer) -> ZipArchive` | valida estrutura e copia os bytes exatos em memória própria |
| `ZipArchive::open(input: Buffer) -> ZipArchive` | alias de fromBuffer; abre memória, não caminho do sistema de arquivos |

| Método de instância | Resultado em caso de sucesso / finalidade |
| --- | --- |
| `valid() -> bool` | true depois de uma fábrica bem-sucedida enquanto a alocação estiver viva (não verifica CRC) |
| `status() -> int` | 0 se vivo, status ZIP negativo original ou -4 para handle liberado/inválido |
| `length() -> int` | comprimento exato do ZIP em bytes |
| `count() -> int` | quantidade de membros com estrutura validada |
| `verify() -> int` | arquivo inteiro verificado, retorna quantidade de membros |
| `nameLength(index: int) -> int` | comprimento do nome do membro em bytes |
| `size(index: int) -> int` | tamanho descompactado do membro |
| `name(index: int, output: Buffer) -> int` | bytes exatos do nome escritos |
| `info(index: int, output: Buffer) -> int` | seis palavras i64 de metadados, retorna 48 (capacidade ≥48) |
| `extract(index: int, output: Buffer) -> int` | bytes extraídos após validação de tamanho exato e CRC |
| `copyInto(output: Buffer) -> int` | copia todos os bytes do ZIP para salvar/transferir; retorna seu comprimento |
| `free() -> int` | 0 ao liberar; status negativo para arquivo inválido/já liberado |

As fábricas retornam uma instância inválida quando o formato, caminho, nível ou capacidade provocam um status de erro ZIP; consulte status() antes de acessá-la. Falhas de alocação do pool limitado de Buffer continuam sendo diagnósticos de execução. Cada instância válida possui exatamente uma alocação. fromBuffer/open **criam uma cópia**, portanto liberar um arquivo nunca libera o Buffer do chamador. Copiar um valor ZipArchive cria um alias de sua própria alocação (não um segundo arquivo); liberar um alias invalida todos, e métodos seguintes retornam -4. Para criar outra instância independente, copie os bytes do ZIP para um Buffer de tamanho length(), abra esse Buffer e libere o temporário se desejar. Não há finalizador automático: chame free uma vez por arquivo independente vivo. Buffers de entrada/saída passados aos métodos pertencem ao chamador; trunque a saída após sucesso quando necessário. As APIs procedurais originais abaixo permanecem inalteradas, inclusive criação de vários membros.

## Tutorial com Buffer gerenciado (recomendado)

Para um único arquivo ou membro de texto, use a interface Buffer em vez de construir offsets e descritores. Aloque capacidade para o ZIP e chame `zip_create_single` com bytes ou `zip_create_text` com uma string. Confira o retorno antes de truncar o ZIP para o tamanho real; todas as operações seguintes usam Buffer.length().

```mika
import { Buffer } from @buffer
import { zip_create_text, zip_count_buffer, zip_verify_buffer, zip_entry_size, zip_extract_into } from @zip

func main() {
    archive = Buffer::alloc(1024)
    n = zip_create_text("hello.txt","Hello from Mikasa!",archive,12)
    if n > 0 {
        archive.truncate(n)
        println(zip_count_buffer(archive))
        println(zip_verify_buffer(archive))
        size = zip_entry_size(archive,0)
        if size >= 0 {
            contents = Buffer::alloc(size)
            written = zip_extract_into(archive,0,contents)
            if written >= 0 {
                contents.truncate(written)
                println(contents.toString())
            }
            contents.free()
        }
    }
    archive.free()
}
```

Saída esperada: 1, 1, Hello from Mikasa! Para membros binários, use Buffer.get ou Buffer.toBytes. Os wrappers liberam descritores temporários internamente, mas buffers de entrada e saída são do chamador; libere cada um uma vez. Um Buffer de saída mantém a capacidade até o chamador truncá-lo, e truncate não pode aumentá-la. Handles inválidos/liberados ou esgotamento do pool são diagnósticos de execução; status ZIP negativos são retornados normalmente.

| Função | Significado / sucesso |
| --- | --- |
| `zip_create_single(name: &str, input: Buffer, output: Buffer, level: int) -> int` | cria um membro a partir de Buffer binário; retorna tamanho do ZIP |
| `zip_create_text(name: &str, text: &str, output: Buffer, level: int) -> int` | cria um membro de texto UTF-8; retorna tamanho do ZIP |
| `zip_count_buffer(archive: Buffer) -> int` | quantidade de membros com estrutura validada |
| `zip_verify_buffer(archive: Buffer) -> int` | quantidade de membros integralmente verificados por CRC |
| `zip_entry_info_into(archive: Buffer, index: int, output: Buffer) -> int` | grava seis palavras i64 de metadados, exige capacidade ≥48; retorna 48 |
| `zip_entry_name_length(archive: Buffer, index: int) -> int` | comprimento do nome, adequado para alocar um Buffer |
| `zip_entry_size(archive: Buffer, index: int) -> int` | tamanho descompactado do membro, adequado para alocar saída |
| `zip_entry_name_into(archive: Buffer, index: int, output: Buffer) -> int` | grava bytes do nome sem terminador |
| `zip_extract_into(archive: Buffer, index: int, output: Buffer) -> int` | extrai e valida CRC; retorna os bytes reais |

Use os auxiliares de tamanho/comprimento do nome para evitar decodificar palavras de metadados manualmente. As seis palavras de `zip_entry_info_into` seguem o formato de informações do membro abaixo, acessível via Buffer.readInt64LE. Todos os limites do ZIP, validação de caminhos e status negativos são idênticos à API de baixo nível. Para vários membros, use a tabela de criação de baixo nível descrita abaixo. Veja o [exemplo integrado de compressão e ZIP gerenciados](../../examples/native/easy_compression_zip.mika).

## Tutorial: criar e extrair ZIP em memória

O programa a seguir cria um membro comprimido, valida o arquivo e extrai o original em região separada. O formato é interoperável com leitores ZIP convencionais.

```mika
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { zip_create, zip_count, zip_verify, zip_extract } from @zip

func main() {
    name_len = buffer_write_text(0,"hello.txt")
    data_len = buffer_write_text(64,"Hello from Mikasa! Hello from Mikasa!")
    buffer_write_i64(128,0)
    buffer_write_i64(136,name_len)
    buffer_write_i64(144,64)
    buffer_write_i64(152,data_len)
    buffer_write_i64(160,128)
    buffer_write_i64(168,1)
    buffer_write_i64(176,12)
    size = zip_create(160,256,1024)
    println(size > 0)
    if size > 0 {
        println(zip_count(256,size) == 1)
        println(zip_verify(256,size) == 1)
        buffer_write_i64(1400,1500)
        buffer_write_i64(1408,128)
        println(zip_extract(256,size,0,1400) == data_len)
        println(buffer_get(1500) == 72)
    }
}
```

Saída esperada: cinco linhas true. O [exemplo binário completo](../../examples/native/compression_zip.mika) também lista nomes e metadados, manipula dois arquivos e verifica um destino pequeno demais. A saída ZIP é binária; use o tamanho exato retornado. Para salvá-la, primeiro grave um nome de arquivo seguro com `buffer_write_text`, abra um arquivo novo exclusivo com `file_open(path_offset,path_length,50)` de `@io` (escrita + criação + exclusivo), grave somente os bytes do ZIP via `file_write_all(handle,archive_offset,archive_length)` e feche com `io_close(handle)`. Confira cada retorno. Para ler um arquivo local existente, use a API de I/O nativo para colocar seus bytes no banco e passe ao ZIP o offset e o comprimento real.

## Formato dos descritores

Todas as palavras são inteiros i64 com sinal, little-endian, escritos por `buffer_write_i64`. Todos os offsets são do banco verificado de 1 MiB; comprimentos são contagens de bytes.

### Descritor de criação (24 bytes)

| Offset relativo em bytes | Valor |
| ---: | --- |
| 0 | offset da tabela de membros |
| 8 | quantidade de membros, 0–256 |
| 16 | nível de compressão, 0–12 |

Cada membro da tabela tem **32 bytes**:

| Offset relativo em bytes | Valor |
| ---: | --- |
| 0 | offset do nome UTF-8 do membro |
| 8 | comprimento do nome |
| 16 | offset dos dados originais do membro |
| 24 | comprimento dos dados originais |

Use passo de 32 bytes na tabela. O nível 0 armazena sem compressão; níveis 1–12 usam DEFLATE e recorrem a armazenamento quando a compressão expandiria os dados. Níveis 9–12 buscam compactação mais forte, não necessariamente menor latência ou menor resultado em todo caso. Diretórios vazios são nomes terminando em / com comprimento de dados zero. Um ZIP sem membros é válido (22 bytes). A criação é independente do relógio atual: os timestamps usam a época DOS de forma determinística.

### Saída das informações do membro (48 bytes)

`zip_entry_info` escreve seis palavras i64 no offset de saída fornecido. Reserve 48 bytes.

| Offset relativo em bytes | Valor |
| ---: | --- |
| 0 | comprimento do nome em bytes |
| 8 | tamanho descompactado |
| 16 | tamanho compactado |
| 24 | CRC-32 (valor sem sinal representado em int) |
| 32 | método (0 armazenado ou 8 DEFLATE) |
| 40 | indicador de diretório (0 arquivo, 1 diretório) |

### Descritor de saída para nome/extração (16 bytes)

Passe `[offset de destino, capacidade de destino]` como duas palavras i64 para `zip_entry_name` ou `zip_extract`. O retorno indica os bytes exatos escritos. Nomes não têm NUL final. A extração de diretório retorna zero bytes, não um objeto do sistema de arquivos.

## Referência completa da API

Todas as funções recebem/retornam int. Op identifica o opcode subjacente, não um argumento do wrapper. Índices começam em zero na ordem do diretório central.

| Op | Função | Retorno em caso de sucesso |
| ---: | --- | --- |
| 800 | `zip_create(descriptor,output,capacity)` | quantidade de bytes do ZIP |
| 801 | `zip_count(archive,length)` | quantidade de entradas com estrutura validada |
| 802 | `zip_entry_info(archive,length,index,output)` | 48 bytes escritos |
| 803 | `zip_entry_name(archive,length,index,descriptor)` | quantidade de bytes do nome |
| 804 | `zip_extract(archive,length,index,descriptor)` | quantidade de bytes descompactados, CRC verificado |
| 805 | `zip_verify(archive,length)` | quantidade de membros verificados, incluindo CRC |

Contagem e listagem validam estrutura, nomes, limites e tamanhos; **não** descompactam todos os membros. Use `zip_verify` para verificar toda a integridade dos dados e `zip_extract` para verificar o membro selecionado antes de retornar bytes. Regiões de entrada e saída podem se sobrepor porque os resultados são construídos separadamente antes do sucesso; em caso de erro, nenhum byte de saída muda. CRC-32 detecta corrupção, não garante autenticidade criptográfica.

| Status negativo | Significado |
| ---: | --- |
| -3 | ZIP inválido/truncado/não suportado, nome inseguro/duplicado ou tamanho divergente |
| -4 | argumento de chamada, índice, nível ou região de banco inválidos |
| -6 | capacidade de saída insuficiente |
| -7 | limite de recursos excedido |
| -8 | CRC do membro divergente |

Um ZIP/lista sem membros ou um membro vazio pode retornar zero. Sempre verifique resultados negativos antes de usá-los como tamanho ou índice.

## Segurança e interoperabilidade

- Até 256 membros; até 1 MiB descompactado por membro; total expandido declarado de até 8 MiB. Um ZIP deve caber no banco de 1 MiB. A extração é limitada pelo tamanho declarado do membro e pela capacidade do chamador, verificando o tamanho descompactado e CRC antes de gravar os dados. Um tamanho falso não pode causar expansão ilimitada. A verificação descompacta um membro por vez.
- Caminhos dos membros precisam ser UTF-8 (ASCII é aceito sem a flag UTF-8), relativos e ter até 1024 bytes. Caminhos absolutos, componentes de pai/ponto, barras invertidas, dois-pontos para drives/streams, caracteres de controle, caracteres inseguros do Windows, nomes reservados de dispositivos, pontos/espaços finais, duplicatas (sem diferenciar maiúsculas) e conflitos arquivo/diretório são rejeitados. Links simbólicos e arquivos especiais também são rejeitados. O ZIP nunca abre esses nomes em disco, evitando Zip Slip no serviço. Se desenvolver um extrator para o sistema de arquivos, adicionalmente escolha e imponha um diretório de destino confiável e proteja contra corridas com symlinks.
- Registros central/local precisam concordar; regiões de membros devem estar dentro dos limites e não se sobrepor. Descritores de dados precisam corresponder ao CRC e tamanhos declarados. Membros armazenados exigem tamanhos compactado/descompactado iguais. DEFLATE estrito rejeita fluxos incompletos ou bytes extras.
- Suportados: ZIP32 convencional de disco único, dados armazenados/DEFLATE, nomes UTF-8 ou ASCII, comentários e descritores de dados validados de 32 bits. Não suportados: ZIP64, arquivos multidisco, ZIP criptografado/AES, métodos além de 0/8, extras Unicode de caminho ambíguos, nomes legados não UTF-8 e atributos arbitrários de sistema de arquivos.

Os testes leem arquivos ZIP produzidos de forma independente por Python, inclusive descritores de streaming, e Python também lê/verifica os arquivos gerados. Fixtures rejeitam travessia de diretórios, symlinks, nomes duplicados, CRC corrompido, sobreposição de registros e membros com tamanho declarado excessivo. Nenhuma rede é necessária.

## Força da compressão e velocidade

Use o nível máximo apenas quando a redução de tamanho justificar o custo de CPU. Em benchmark release local de 373.846 bytes de JSON Lines, libdeflate reutilizado nível 12 produziu 42.301 bytes zlib contra 54.568 no miniz nível 9 (22,5% menor), mas a ~3,15 MiB/s contra ~16,07 MiB/s. Libdeflate nível 9 produziu 44.920 bytes. Em dados mistos, nível 9 atingiu ~106,9 MiB/s contra miniz ~12,45 MiB/s com tamanho comprimido quase idêntico. Os valores medem a saída do codec (incluindo invólucro zlib), não o ZIP completo, e não representam desempenho universal. Veja o [benchmark e tutorial zlib rápido](native_services_zlib_fast.md) para metodologia e comparações com zlib do sistema.
