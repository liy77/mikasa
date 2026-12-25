# Base64 nativo freestanding

[English](../en/mikasa-native-base64.md)

A biblioteca Mikasa em `std/native/base64.mika` codifica e decodifica bytes
sem interpretar UTF-8. Em Linux x86-64, o Astra emite diretamente um ELF
que não requer VM, Rust, Cargo, linker do sistema ou outro `base64` em
tempo de execução. O próprio comando de compilação também não chama
rustc ou Cargo:

```sh
astra build --native --target linux-x86_64 examples/native/base64.mika -o mika-base64
./mika-base64 arquivo.bin > arquivo.b64
./mika-base64 --decode arquivo.b64 > restaurado.bin
cmp arquivo.bin restaurado.bin
```

Sem arquivo, ou com `-`, lê stdin. Aceita `-d`/`--decode`,
`-e`/`--encode` e `--` para encerrar a leitura de opções. A saída
codificada é Base64 canônico RFC 4648, com alfabeto padrão, padding
quando exigido e sem quebra de linha. A decodificação rejeita espaços,
quebras de linha, caracteres URL-safe, padding incorreto, bits finais
diferentes de zero e bytes após padding. Status: 0 sucesso, 1 Base64
inválido, 2 erro de uso ou I/O. Em um fluxo inválido, blocos válidos
anteriores podem já ter chegado a stdout: descarte a saída se o status
não for zero. Base64 não é criptografia.

O módulo é incluído no Astra. Importe as funções de um programa nativo:

```mika
import { base64_encode_stream, base64_decode_stream } from @base64
```

As funções `base64_encode_stream()` e `base64_decode_stream()` leem a
entrada nativa atual e escrevem em stdout; só a segunda retorna
`bool` (validade). O chamador escolhe stdin ou abre o arquivo antes.
Durante a chamada, o módulo reserva os bytes `0..152920`, `160000..160320`,
`180000..188192` e `200000..331072` do banco nativo. Processa blocos de até 64 KiB e
preserva a parte incompleta de um grupo entre leituras curtas. Não
carrega o arquivo inteiro na memória.

## Verificação e tempo

```sh
cargo test --locked -p astra-vm --test native_base64
taskset -c 8 bash examples/native/bench-base64.sh ./mika-base64
```

O teste usa o Astra real para gerar o ELF e roda o resultado sem `PATH`,
incluindo vetores RFC 4648, entradas binárias, fronteiras de bloco,
pipes com leituras curtas e rejeição de padding não canônico. O script
de benchmark verifica a igualdade byte a byte com o `base64` instalado e
mede os executáveis já compilados, incluindo I/O e inicialização do
processo. Confira a versão impressa: o executável instalado não é
necessariamente o GNU coreutils.

Linux x86-64, AMD EPYC 9V74, CPU lógica 8, GNU coreutils 9.7. Mediana
(intervalo), sete amostras após aquecimento, entrada binária de 16 MiB:

| Operação | Mikasa nativo | GNU coreutils |
| --- | ---: | ---: |
| Codificar | 50,24 ms (49,78–68,68) | 11,40 ms (11,33–12,52) |
| Decodificar | 64,29 ms (62,09–75,56) | 25,91 ms (23,48–26,38) |

Neste teste o GNU foi mais rápido nas duas operações. O ganho entregue
aqui é independência de runtime, processamento em fluxo e validação
canônica, não liderança de desempenho.

### Caminho rápido do decodificador

A checagem combinada de quatro sextetos aceita o grupo comum de uma vez;
grupos com padding ou bytes inválidos seguem a validação estrita. Em uma
rodada pareada com 32 MiB binários e 11 amostras alternadas após três
aquecimentos no mesmo host, a mediana da decodificação caiu de
**115,89 ms para 105,05 ms** (−9,4%). Intervalos: 113,86–162,27 ms antes,
103,21–115,96 ms depois. A codificação não foi alterada. A saída das duas
versões foi conferida contra o GNU coreutils antes da medição.

## Atualização pareada (2026-12-25)

Mantém-se a comparação GNU anterior como histórico. O novo decodificador processa dois quartetos comuns em conjunto e mantém validação canônica para os casos restantes. WSL2 x86-64, Ryzen 7 5700G, CPU 2, arquivo determinístico de 16 MiB, 11 amostras e três aquecimentos, incluindo E/S e inicialização. A referência é **uutils coreutils 0.8.0**, não GNU. Mediana / p95 em ms.

| Operation | Baseline | Current | uutils coreutils |
|---|---:|---:|---:|
| encode | 47.635 / 67.041 | 45.626 / 60.696 | 13.841 / 16.345 |
| decode | 75.803 / 87.554 | 54.981 / 70.124 | 82.576 / 105.888 |

A mediana da decodificação caiu 27,5% frente à versão anterior. A codificação continua atrás da referência; não há comparação GNU nova nesta rodada. Saídas binárias e rejeições inválidas verificadas. [base64-native-ab-2026-12-25.json](../benchmarks/base64-native-ab-2026-12-25.json).

### Reteste GNU após inlining das escritas

Na mesma CPU WSL2, outra rodada pareada usou GNU coreutils 9.7, todos os
executáveis no armazenamento Linux, três aquecimentos e 30 amostras. Medianas em ms:

| Operação | Mikasa anterior | Mikasa atual | GNU |
|---|---:|---:|---:|
| codificação | 46,122 | 38,503 | 13,195 |
| decodificação | 55,076 | 52,469 | 29,069 |

O compilador agora emite diretamente as escritas de bytes verificadas em laços.
O GNU continua mais rápido nas duas operações. Os [dados da medição](../benchmarks/base64-gnu-inline-2026-12-25.json)
contêm amostras, hashes e detalhes de validação.

### Tabelas de pares verificadas (2026-12-25)

O codificador e o decodificador nativos agora usam tabelas de pares verificadas para blocos grandes; padding e entradas inválidas continuam com validação estrita. No mesmo WSL2 Ryzen 7 5700G, CPU 2, com entrada de 16 MiB e executáveis no armazenamento Linux, a medição pareada teve três aquecimentos e 30 amostras. Mediana / p95 em milissegundos, incluindo inicialização e E/S:

| Operação | Mikasa anterior | Mikasa com pares | GNU coreutils 9.7 |
|---|---:|---:|---:|
| codificar | 38.8857 / 45.6016 | 8.7000 / 9.4154 | 13.3775 / 14.3506 |
| decodificar | 51.9577 / 57.2551 | 15.3121 / 17.8670 | 28.6330 / 37.2683 |

Uma repetição independente com 40 amostras manteve a ordem. As saídas foram verificadas byte a byte e entradas inválidas foram comparadas com o executável anterior. Essas medições não garantem vitória em todos os tamanhos ou máquinas: o teste exploratório de arquivos pequenos mostra alguma regressão frente ao Mikasa anterior em certos tamanhos. [Dados completos](../benchmarks/base64-pairs-2026-12-25.json), [repetição](../benchmarks/base64-pairs-confirmation-2026-12-25.json), [arquivos pequenos](../benchmarks/base64-pairs-small-2026-12-25.json). Reproduza com `scripts/benchmarks/base64_ab.py`.

### Comparação com a biblioteca do Blood (2026-12-25)

No WSL2 x86-64 (Ryzen 7 5700G, CPU 2), a mesma entrada determinística de 16 MiB foi processada pelo ELF de pares verificados do Mikasa e pelos programas Blood 0.0.22 compilados em release com sua biblioteca padrão. Cada operação usou 20 amostras após três aquecimentos, em ordem aleatória; a saída foi conferida byte a byte antes e depois de cada rodada. Medianas em ms, incluindo inicialização e E/S, com descarte da saída durante a medição.

| Operação | Mikasa (rodadas 1 / 2) | Blood (rodadas 1 / 2) |
| --- | ---: | ---: |
| Codificar | 9,5656 / 8,4860 | 30,6784 / 28,3972 |
| Decodificar | 15,9888 / 15,4197 | 32,1107 / 27,8226 |

O ELF Mikasa implementa as duas operações em **11.279 bytes**; os ELF Blood compilados separadamente têm **228.744 bytes** cada (cerca de 20,3 vezes o tamanho do Mikasa). São tamanhos dos executáveis, não das dependências instaladas nem da memória de pico. O Mikasa processa blocos em fluxo; os programas Blood leem o arquivo inteiro e usam as APIs que alocam a saída, `base64_str` e `base64_decode_vec`. A comparação cobre o processamento completo de arquivos válidos, não algoritmos internos ou políticas de entradas inválidas idênticos, e não garante vitória universal.

Reproduza com [o script](../../scripts/benchmarks/base64_blood.py), as fontes de [codificação](../../scripts/benchmarks/base64_encode.blood) e [decodificação](../../scripts/benchmarks/base64_decode.blood) e a receita de compilação no [primeiro resultado](../benchmarks/base64-blood-first-2026-12-25.json). A [repetição](../benchmarks/base64-blood-repeat-2026-12-25.json) preserva todas as amostras. Os dois executáveis Blood foram recompilados dessas fontes e seus hashes SHA-256 coincidiram.
