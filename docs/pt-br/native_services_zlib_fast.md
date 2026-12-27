# Zlib e DEFLATE rápidos (@zlib_fast)

[English](../en/native_services_zlib_fast.md)

Use `@zlib_fast` para compressão real de buffers na Astra VM, VM com ownership, JIT e AOT nativo com runtime intermediário. Usa libdeflate 1.27.1 com compressor reutilizável por thread e nível, e adapta o nível 1 para miniz em entradas altamente repetitivas, retornando ao libdeflate quando necessário para caber no destino. O inflater zlib-rs 0.6.10 e o buffer temporário são reutilizados, mantendo a validação estrita do consumo da entrada. São engines nativas compiladas, não subprocessos ou simuladores. O módulo independente `@zlib` continua disponível para AOT direto, e `@zlib_bytes` mantém a API de vetores e os limites existentes (compressor miniz nível 1 e descompressor estrito zlib-rs). `@data` usa o mesmo codec zlib portátil.

## Classes Zlib e Deflate (recomendadas)

`Zlib` configura compactação com invólucro RFC 1950; `Deflate` configura RFC 1951 bruto. Cada instância possui seu próprio nível de compressão, imutável por convenção. É um valor de configuração, não um stream nem handle de recurso nativo; não exige free. As funções rápidas gerenciadas existentes e todos os limites verificados de saída permanecem inalterados.

```mika
import { Buffer } from @buffer
import { Zlib } from @zlib_fast

func main() {
    codec = Zlib::with_level(9)
    input = Buffer::from("Mikasa Mikasa Mikasa")
    packed = Buffer::alloc(128)
    n = codec.compress_into(input,packed)
    if n > 0 {
        packed.truncate(n)
        decoded = Buffer::alloc(input.length())
        size = codec.decompress_into(packed,decoded)
        if size >= 0 {
            decoded.truncate(size)
            println(decoded.to_string())
        }
        decoded.free()
    }
    packed.free()
    input.free()
}
```

Saída esperada: a string original. Para DEFLATE bruto, importe `Deflate` e use os mesmos métodos em uma instância Deflate; sua saída não é um fluxo zlib e não tem checksum incorporado.

| Fábrica / método (ambas as classes) | Contrato |
| --- | --- |
| `new(level: int)`, `with_level(level: int)` | configuração contendo o nível solicitado |
| `fast()`, `best()` | configurações para níveis 1 e 12 respectivamente |
| `level() -> int` | nível de compressão configurado |
| `valid() -> bool` | true se o nível estiver entre 0 e 12 |
| `compress_into(input: Buffer, output: Buffer) -> int` | quantidade de bytes ou status negativo existente; usa o nível configurado |
| `decompress_into(input: Buffer, output: Buffer) -> int` | quantidade exata ou status negativo existente; valida configuração, o nível não afeta a descompressão |

Uma configuração inválida retorna -4 em qualquer transformação. Buffers pertencem ao chamador e o comprimento da saída mantém a capacidade até truncate após sucesso. Alterar configuração significa criar outro valor (não há nível global mutável). O runtime compartilhado reutiliza seu codec internamente quando possível. Veja o [exemplo integrado de classes](../../examples/native/compression_archive_classes.mika) para configurações Zlib/Deflate independentes.

## Funções Buffer gerenciadas (compatibilidade procedural)

Use o objeto Buffer de `@buffer`, sem reservar offsets manualmente nem escrever descritores. Aloque um buffer de saída com capacidade suficiente, confira o status ou quantidade retornada e trunque somente após sucesso. Origem e destino devem ser alocações diferentes quando seus intervalos não são vazios. Os wrappers preservam a mesma compressão e os mesmos códigos negativos das funções de baixo nível, aceitando regiões gerenciadas válidas em todo o pool (inclusive acima do limite legado 884736).

```mika
import { Buffer } from @buffer
import { zlib_fast_compress_level_into, zlib_fast_decompress_into } from @zlib_fast

func main() {
    input = Buffer::from("Mikasa Mikasa Mikasa")
    packed = Buffer::alloc(128)
    n = zlib_fast_compress_level_into(input,packed,9)
    if n > 0 {
        packed.truncate(n)
        decoded = Buffer::alloc(input.length())
        size = zlib_fast_decompress_into(packed,decoded)
        if size >= 0 {
            decoded.truncate(size)
            println(decoded.to_string())
        }
        decoded.free()
    }
    packed.free()
    input.free()
}
```

Saída esperada: a string original. Para dados binários arbitrários use Buffer.get / Buffer.to_bytes, não os interprete como texto. Libere cada buffer de sua responsabilidade uma vez ao terminar. Nenhum wrapper libera a entrada/saída do chamador; os descritores temporários são liberados internamente. O comprimento atual de Buffer é sua capacidade utilizável; `truncate(n)` não pode aumentá-lo, portanto aloque outro buffer se precisar de mais espaço. Erros de alocação ou handle já liberado são diagnósticos, separados dos status do codec.

| Função | Significado / sucesso |
| --- | --- |
| `zlib_fast_compress_into(input: Buffer, output: Buffer) -> int` | compressão zlib nível 1; retorna bytes escritos |
| `zlib_fast_compress_level_into(input: Buffer, output: Buffer, level: int) -> int` | compressão zlib nível 0–12 |
| `zlib_fast_decompress_into(input: Buffer, output: Buffer) -> int` | descompressão zlib estrita; retorna bytes descompactados |
| `deflate_compress_into(input: Buffer, output: Buffer) -> int` | compressão DEFLATE bruto nível 1 |
| `deflate_compress_level_into(input: Buffer, output: Buffer, level: int) -> int` | DEFLATE bruto nível 0–12 |
| `deflate_decompress_into(input: Buffer, output: Buffer) -> int` | descompressão DEFLATE bruto estrita |

Os wrappers gerenciados usam internamente os aliases de banco inteiro 816–821. Os opcodes originais de offsets brutos 810–815 e `zlib_buffer_limit()` permanecem inalterados. O prefixo `zlib_fast_` os diferencia dos wrappers zlib portáteis para Buffer de `@data`.

## Tutorial: compactar, descompactar, validar com Zlib

Aloque Buffers gerenciados de entrada e saída, configure `Zlib` com nível de compactação e corte o Buffer compactado ao tamanho retornado antes da descompactação.

```mika
import { Buffer } from @buffer
import { Zlib } from @zlib_fast

func main() {
    codec = Zlib::with_level(9)
    input = Buffer::from("Mikasa Mikasa Mikasa Mikasa")
    packed = Buffer::alloc(128)
    n = codec.compress_into(input,packed)
    println(n > 0)
    if n > 0 {
        packed.truncate(n)
        decoded = Buffer::alloc(input.length())
        size = codec.decompress_into(packed,decoded)
        println(size == input.length())
        if size >= 0 {
            decoded.truncate(size)
            println(decoded.to_string() == input.to_string())
        }
        decoded.free()
    }
    packed.free()
    input.free()
}
```

Arquivo executável: [zlib_buffer_roundtrip.mika](../../examples/native/zlib_buffer_roundtrip.mika). Três verificações imprimem `true`.

Use nível 1 para velocidade, 6–9 para compactação mais forte e 10–12 para buscas mais caras. Nível 0 armazena sem compactação. Níveis altos podem ser bem mais lentos e não garantem menor saída em toda entrada. O descritor original (dois i64 little-endian: offset e tamanho de entrada) continua na referência de baixo nível.

## API

Todos os argumentos e retornos são int. A biblioteca mantém o limite do banco e o contrato de regiões sem sobreposição do zlib independente. Só grava a saída após sucesso.

| Op | Função | Sucesso |
| ---: | --- | --- |
| — | `zlib_buffer_limit()` | 884736, limite exclusivo da região utilizável |
| 810 | `zlib_compress(src,len,dst,capacity)` | quantidade de bytes compactados (nível 1, RFC 1950) |
| 811 | `zlib_decompress(src,len,dst,capacity)` | quantidade de bytes descompactados (RFC 1950) |
| 812 | `zlib_compress_level(descriptor,dst,capacity,level)` | bytes compactados; níveis 0–12 |
| 813 | `deflate_compress(src,len,dst,capacity)` | bytes RFC 1951 bruto (nível 1) |
| 814 | `deflate_decompress(src,len,dst,capacity)` | bytes descompactados (RFC 1951 bruto) |
| 815 | `deflate_compress_level(descriptor,dst,capacity,level)` | bytes RFC 1951 bruto; níveis 0–12 |

Para escolher nível, o descritor de origem tem 16 bytes, duas palavras i64 `[src,len]`. Todas as regiões referenciadas, inclusive o descritor, precisam caber abaixo de 884736; regiões vazias podem começar no limite. Origem e destino não podem se sobrepor. A API não aceita ponteiros. A compressão usa DEFLATE real; zlib acrescenta o invólucro RFC 1950 e Adler-32. DEFLATE bruto não contém checksum; use zlib ou ZIP se precisar verificar integridade. O descompressor aceita um único frame completo, rejeita bytes extras/fluxos concatenados, verifica o checksum zlib e nunca expande além da capacidade do chamador. Dicionários predefinidos, gzip e fluxos incrementais não estão disponíveis nesses wrappers.

| Status negativo | Significado |
| ---: | --- |
| -1 | fluxo inválido/truncado/corrompido, bytes extras ou falha na compressão |
| -2 | capacidade de destino insuficiente |
| -3 | dicionário zlib predefinido exigido, não suportado |
| -4 | regiões inválidas/sobrepostas, descritor ou nível inválido |

Zero é um tamanho descompactado válido para fluxo vazio. Nenhum byte do destino é alterado em caso de erro. A compactação pode aumentar dados incompressíveis, portanto reserve espaço extra e confira o retorno.

## Benchmark reproduzível do codec

```sh
cargo build --locked --release --manifest-path scripts/bench-zlib-fast/Cargo.toml
python scripts/bench-zlib-fast/compare.py scripts/bench-zlib-fast/target/release/mikasa-zlib-benchmark --runs 31
```

No Windows acrescente .exe ao caminho do executável. O script cria corpora determinísticos de repetições, JSON Lines, bytes pseudoaleatórios e dados mistos, valida round trips byte a byte, executa três aquecimentos e 31 medições por célula. Reporta MiB/s medianos de entrada, p95 em milissegundos, tamanho de saída e proporção saída/entrada. Todos os descompressores recebem o mesmo fluxo zlib de referência. Os tempos Rust excluem a inicialização do processo; a coluna do sistema mede o zlib compilado no Python (na máquina avaliada, zlib-ng 1.3.1). As células de reutilização de libdeflate reutilizam o compressor como o runtime. Mede o codec, não o overhead do broker Astra ou da VM; carga, CPU e perfil de compilação influenciam os resultados.

Comparação release registrada, Windows x86-64, vazão mediana (MiB/s) / bytes de saída no nível 1:

| Corpus (bytes de entrada) | Miniz anterior | Novo libdeflate reutilizado | Zlib-ng do sistema |
| --- | ---: | ---: | ---: |
| Repetições (524288) | 3080,7 / 3809 | 528,2 / 1680 | 2649,7 / 6382 |
| JSON Lines (373846) | 350,1 / 59627 | 364,4 / 56005 | 403,6 / 83264 |
| Pseudoaleatório (524288) | 65,2 / 524790 | 104,9 / 524339 | 48,9 / 553026 |
| Misto (528384) | 238,9 / 104808 | 328,3 / 102893 | 313,9 / 109585 |

A descompressão estrita zlib-rs mediu ~539 MiB/s contra ~339 do miniz em JSON Lines, ~560 vs ~537 em dados mistos, ~864 vs ~811 em repetições e ~263 vs ~281 em pseudoaleatórios. O resultado depende dos dados: libdeflate nível 1 foi cerca de 1,6× mais rápido que miniz em pseudoaleatórios e 1,37× em mistos, mas bem mais lento em repetições, produzindo um fluxo menor. O zlib-ng do sistema vence em alguns casos. Não há garantia universal de velocidade; teste seu corpus real. Para dados muito repetitivos, o compressor de `@data`/vetores baseado em miniz continua disponível.

## Execução e formatos relacionados

Execute código confiável com `astra run FILE.mika`, `astra run --owned FILE.mika`, `astra jit FILE.mika` (feature jit) ou `astra native-services FILE.mika` para um processo PE/ELF real com runtime intermediário. O modo independente `astra native` mantém o [zlib independente anterior](astra-native-zlib.md); o serviço rápido exige o runtime. Veja o [exemplo completo de compressão e ZIP](../../examples/native/compression_zip.mika), [API de arquivos ZIP](native_services_zip.md) e [zlib portátil de vetores](astra-portable-zlib.md). Para salvar dados em arquivo, use [I/O nativo](native_services_io.md); o codec não acessa o sistema de arquivos.

## Benchmark pareado do codec de produção (2026-12-25)

A tabela anterior é histórica. Windows x86-64, Ryzen 7 5700G; 31 amostras pareadas e três aquecimentos. Release das fontes reais de produção comparado a e36c9e2, sem IPC/VM/inicialização de processo; todos os streams decodificados e verificados byte a byte. Mediana / p95 em ms.

| Corpus | Operation / level | Input bytes | Baseline | Current | Output bytes old / new |
|---|---|---:|---:|---:|---:|
| repetition | encode / 1 | 524288 | 0.397 / 0.626 | 0.225 / 0.318 | 1680 / 3809 |
| repetition | encode / 9 | 524288 | 1.006 / 1.139 | 0.996 / 1.093 | 1599 / 1599 |
| repetition | encode / 12 | 524288 | 9.147 / 13.904 | 8.964 / 13.835 | 1599 / 1599 |
| repetition | decode / 1 | 524288 | 0.196 / 0.380 | 0.031 / 0.054 | 524288 / 524288 |
| json-lines | encode / 1 | 373846 | 0.552 / 0.853 | 0.537 / 0.853 | 56005 / 56005 |
| json-lines | encode / 9 | 373846 | 12.799 / 19.881 | 12.695 / 15.320 | 44920 / 44920 |
| json-lines | encode / 12 | 373846 | 55.879 / 63.356 | 57.467 / 66.323 | 42301 / 42301 |
| json-lines | decode / 1 | 373846 | 0.280 / 0.328 | 0.175 / 0.223 | 373846 / 373846 |
| random | encode / 1 | 524288 | 3.530 / 4.463 | 3.466 / 4.289 | 524339 / 524339 |
| random | encode / 9 | 524288 | 4.941 / 5.613 | 5.075 / 5.766 | 524339 / 524339 |
| random | encode / 12 | 524288 | 10.659 / 13.039 | 10.414 / 15.618 | 524339 / 524339 |
| random | decode / 1 | 524288 | 0.025 / 0.028 | 0.018 / 0.021 | 524288 / 524288 |
| mixed | encode / 1 | 528384 | 0.782 / 1.263 | 0.756 / 1.240 | 102893 / 102893 |
| mixed | encode / 9 | 528384 | 2.237 / 2.618 | 2.238 / 2.626 | 101920 / 101920 |
| mixed | encode / 12 | 528384 | 19.489 / 26.042 | 19.567 / 23.393 | 101893 / 101893 |
| mixed | decode / 1 | 528384 | 0.377 / 0.488 | 0.264 / 0.287 | 528384 / 528384 |

O nível 1 repetitivo foi 1,77× mais rápido, com saída maior (1680 → 3809 bytes). Níveis 9/12 preservam o encoder e variam conforme a amostra. Descompressão repetitiva 6,33×, JSON 1,60×, aleatória 1,38× e mista 1,43× mais rápidas. Não é garantia universal; escolha nível e capacidade conforme dados reais. [zlib-fast-production-ab-2026-12-25.json](../benchmarks/zlib-fast-production-ab-2026-12-25.json).

`python scripts/bench-zlib-fast/production_ab.py --baseline e36c9e2 --workspace /path/to/scratch`
