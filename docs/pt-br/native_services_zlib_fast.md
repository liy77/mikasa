# Zlib e DEFLATE rápidos (@zlib_fast)

[English](../en/native_services_zlib_fast.md)

Use `@zlib_fast` para compressão real de buffers na Astra VM, VM com ownership, JIT e AOT nativo com runtime intermediário. Usa libdeflate 1.27.1 para compressão, reutilizando um compressor por thread do host e nível, e zlib-rs 0.6.10 para descompressão estrita com verificação do consumo exato da entrada. São engines nativas compiladas, não subprocessos ou simuladores. O módulo independente `@zlib` continua disponível para AOT direto, e `@zlib_bytes` mantém a API de vetores e os limites existentes (compressor miniz nível 1 e descompressor estrito zlib-rs). `@data` usa o mesmo codec zlib portátil.

## Tutorial: compactar, descompactar, validar

Importe os auxiliares do banco e o módulo zlib rápido. Mantenha as regiões de origem, destino e descritor separadas. O retorno indica o tamanho real e deve ser passado ao descompressor; nunca passe todo o buffer comprimido.

```mika
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { zlib_compress_level, zlib_decompress } from @zlib_fast

func main() {
    size = buffer_write_text(0,"Mikasa Mikasa Mikasa Mikasa")
    buffer_write_i64(64,0)
    buffer_write_i64(72,size)
    written = zlib_compress_level(64,128,128,9)
    println(written > 0)
    if written > 0 {
        decoded = zlib_decompress(128,written,256,size)
        println(decoded == size)
        println(buffer_get(256) == 77)
    }
}
```

Saída esperada: três linhas true. O descritor contém duas palavras i64 com sinal, little-endian: offset da origem no byte relativo 0 e comprimento da origem no byte relativo 8. Comprimentos são **bytes**, não caracteres Unicode. Use nível **1** para um perfil rápido, **6–9** para compressão mais forte e **10–12** para buscas de compressão mais caras. O nível 0 armazena sem compressão. Níveis maiores podem ser muito mais lentos e não garantem saída menor em todos os casos.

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
