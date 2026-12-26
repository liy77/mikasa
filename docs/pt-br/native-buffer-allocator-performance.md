# Benchmark do alocador nativo de Buffer

[English](../en/native-buffer-allocator-performance.md)

A VM, JIT e AOT hospedado compartilham o mesmo alocador gerenciado de Buffer. Na revisão `04c7539`, cada alocação reconstruía e ordenava todas as regiões vivas não vazias. A versão atual mantém intervalos livres coalescidos e um sufixo livre contíguo, preservando o primeiro encaixe pelo endereço mais baixo, IDs monotônicos, alocações vazias, preenchimento com zeros e limites de 4.096 handles e 512 KiB nesta medição histórica. O harness mantém esses mesmos limites para comparar a estratégia do alocador, não o tamanho atual do banco.

## Medição pareada em release

Windows 11 x86-64, AMD Ryzen 7 5700G, 16 CPUs lógicas, Rust 1.95.0. O mesmo harness `rustc --edition=2021 -O` importa os módulos reais anterior e atual, verifica offsets, vida útil, tamanho, zeros e checksums iguais. Três pares de aquecimento, 16 amostras alternadas, quatro iterações por amostra. Host compartilhado, sem restrição de afinidade; p95 pelo percentil nearest-rank. Este teste mede o alocador, não a inicialização da CLI, compilação, IPC AOT ou uma implementação em outra linguagem.

| Carga | Antes mediana / p95 (ms) | Depois mediana / p95 (ms) | Aceleração mediana |
| --- | ---: | ---: | ---: |
| Densa (4.096 buffers de 64 bytes) | 58,626 / 73,429 | 2,226 / 2,437 | 26,34× |
| Fragmentada (1.024 lacunas de 16 bytes; pedidos de 32 bytes e reutilização de lacunas) | 52,802 / 64,829 | 4,901 / 5,960 | 10,77× |

Amostras, hashes e metadados: [native-buffer-allocator.json](../benchmarks/native-buffer-allocator.json).

```sh
python scripts/benchmarks/bench_native_buffer.py --samples 16 --rounds 4 --warmup 3 --output buffer-results.json
```

Não generalize as proporções a programas inteiros, tamanhos diferentes ou outros alocadores. A chamada completa ainda tem custo de transporte. O teste diferencial verifica 6.000 operações determinísticas de alocação, liberação e truncamento contra o algoritmo anterior, além de fragmentação, limites, handles inválidos e zeros. O [exemplo Mikasa](../../examples/native/buffer_allocator.mika) testa a classe em rotas suportadas.
