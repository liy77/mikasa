# Zlib no Astra nativo

[English](../en/astra-native-zlib.md)

A biblioteca `zlib` comprime e descomprime bytes no formato RFC 1950
(zlib com DEFLATE e Adler-32). Ela roda no executável nativo Linux
x86-64, sem Rust, Cargo, VM, processo auxiliar ou biblioteca de
compressão externa no build do programa nem na execução.

```sh
astra build --native examples/native/zlib_filter.mika -o zlib-filter
printf 'lua lua lua\n' | ./zlib-filter c > message.z
./zlib-filter d < message.z
```

O [programa de exemplo](../../examples/native/zlib_filter.mika) limita a
entrada a 400.000 bytes e a saída a 484.736 bytes. Ele não escreve
saída parcial em caso de erro.

## Use dentro de um programa Mikasa

```mika
import { zlib_compress, zlib_decompress, zlib_buffer_limit } from @zlib

#[needs(io)]
func int compress_buffer(input_size: int) {
    return zlib_compress(0, input_size, 400000, zlib_buffer_limit() - 400000)
}
```

- `zlib_compress(src, len, dst, capacity)` grava um fluxo zlib e retorna
  o tamanho desse fluxo.
- `zlib_decompress(src, len, dst, capacity)` aceita blocos armazenados,
  Huffman fixo e Huffman dinâmico. Retorna o tamanho dos bytes descomprimidos.
- `zlib_buffer_limit()` retorna 884.736, o fim exclusivo da área
  reservada ao chamador no banco nativo de bytes. O restante é scratch
  da biblioteca. As duas regiões fornecidas devem caber nessa área e
  não devem se sobrepor.

Os endereços acima são **deslocamentos no banco de bytes**, não ponteiros.
Os valores de retorno negativos são `-1` para dados inválidos, truncados
ou bytes após o fluxo; `-2` para capacidade de saída insuficiente;
`-3` para dicionário predefinido; e `-4` para regiões inválidas. A saída
pode ter sido alterada quando a função devolve um erro.

O decoder verifica o cabeçalho, as árvores canônicas, as distâncias de
retorno, a janela indicada e o checksum antes de dar sucesso. A tabela
rápida usa no máximo nove bits; códigos de dez a quinze bits usam a
árvore canônica diretamente. A capacidade do chamador é um limite
absoluto, inclusive para entradas que expandiriam muito. A biblioteca
processa somente um fluxo por chamada, sem gzip, DEFLATE cru, dicionários
predefinidos ou API incremental. A compressão usa LZ77 com Huffman fixo
e troca para blocos armazenados quando a codificação fixa não cabe ou
ficaria maior. Esta API requer o banco de bytes de **Linux x86-64
nativo**; ainda não é exportada pela VM/JIT nem pelo transpiler.

## Medição reproduzível

```sh
ASTRA=astra ./scripts/bench_zlib_native.sh 21
```

O script de medição, diferente do próprio programa, usa Node 20+ e um
compilador C ligado à zlib do sistema. Primeiro cruza a saída de cada
implementação com a outra. Também testa o decoder Mikasa com vetores
armazenados, fixos, dinâmicos e Huffman sem LZ77 gerados pela referência.
Mede 21 execuções por célula, em ordem alternada, incluindo processo,
leitura e escrita. Os dois lados descomprimem exatamente o mesmo
fluxo, emitido por zlib C em `Z_BEST_SPEED`. Valores em ms,
mediana / p95, de uma execução fixada em um núcleo x86-64:

| Dados | Bytes de entrada | Bytes comprimidos Mikasa / C | Compressão Mikasa | Compressão C | Descompressão Mikasa | Descompressão C |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Repetições | 288.000 | 3.112 / 1.603 | 1,707 / 2,267 | 1,730 / 2,285 | 1,225 / 1,687 | 1,477 / 2,088 |
| JSON Lines | 170.470 | 33.466 / 22.604 | 2,594 / 2,769 | 1,802 / 2,204 | 2,452 / 2,782 | 1,516 / 1,866 |
| Bytes pseudoaleatórios | 320.000 | 320.031 / 320.106 | 15,377 / 16,794 | 7,897 / 8,273 | 1,365 / 2,207 | 1,745 / 2,186 |

O decoder nativo teve mediana menor nas repetições e nos bytes
pseudoaleatórios. A compressão em C foi mais rápida nos casos JSON Lines
e pseudoaleatório e comprimiu melhor os dados estruturados e repetitivos.
A medição inclui custos de processo e não representa todos os formatos,
níveis de compressão ou cargas de trabalho.

O módulo independente @zlib permanece sem runtime auxiliar. Para o novo codec acelerado com níveis 0–12, ZIP e execução nos backends Astra com runtime de serviços, veja [zlib rápido e DEFLATE](native_services_zlib_fast.md).
