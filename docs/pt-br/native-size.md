# Tamanho dos executáveis nativos e compilador inicial

[English](../en/native-size.md)

Um programa AOT não carrega o binário do SDK Astra. O subconjunto aceito
gera ELF no Linux ou PE no Windows, sem embutir o compilador, uma VM ou um
runtime Rust. O montador usa a forma curta dos saltos locais x86-64 quando
prova que o deslocamento cabe. Isso não altera as checagens do programa.

Para exigir **menos de 1.000.000 de bytes** em uma compilação específica,
use um teto de 999.999 bytes:

```sh
astra build --native main.mika --target linux-x86_64 --max-bytes 999999 -o main.elf
astra native main.mika --target windows-x86_64 --max-bytes 999999 -o main.exe
mikasa vm build --native main.mika --target linux-x86_64 --max-bytes 999999 -o main-vm.elf
```

O limite é inclusivo. Ele verifica a imagem **final** e falha antes de criar
ou alterar a saída se o executável for grande demais. Não é compressão nem
promessa de que qualquer programa cabe. Código, literais, recursos do runtime e
alinhamento do formato afetam o resultado. A medida é do arquivo, não da
memória mapeada. Compile e valide separadamente cada plataforma que for lançar.

Em ELFs Linux com estado gravável, o segmento preenchido com zeros ocupa
memória virtual, mas não adiciona bytes ao arquivo. O arquivo termina após o
segmento executável, sem preenchimento até a próxima página de memória.

Em um checkout com o Astra atual, reproduza o teto de tamanho em três programas
representativos, nos dois formatos:

```sh
scripts/benchmarks/native/check-size.sh "$(command -v astra)"
```

## Comparação atual de tamanho e tempo

Em Linux x86-64 (AMD EPYC 9V74, overlayfs, afinidade na CPU 2), a revisão
`3681fc9` do Mikasa e os três concorrentes geraram e executaram as mesmas
cargas de aritmética verificada. Cada tamanho vem dos executáveis reais
usados nas 12 compilações e execuções medidas, após quatro aquecimentos.
A carga de 512 funções verifica a saída, mas mede apenas a compilação.
Os tamanhos foram constantes nas amostras medidas desta rodada.

| Programa | Mikasa | Blood 0.0.22 | C23 | Rust |
| --- | ---: | ---: | ---: | ---: |
| Recorrência | 723 B | 119,41 KiB | 15,77 KiB | 4,39 MiB |
| Adição / subtração | 695 B | 119,35 KiB | 15,76 KiB | 4,39 MiB |
| Desvios | 935 B | 119,35 KiB | 15,76 KiB | 4,39 MiB |
| Chamadas de função | 817 B | 119,41 KiB | 15,76 KiB | 4,39 MiB |
| Resto com sinal | 838 B | 119,35 KiB | 15,76 KiB | 4,39 MiB |
| Percurso de vetor | 1,78 KiB | 129,98 KiB | 15,90 KiB | 4,39 MiB |
| 512 funções (só compilação) | 27,83 KiB | 171,23 KiB | 15,58 KiB | 4,39 MiB |

O Mikasa gerou arquivos menores que Blood nas sete cargas e os menores
entre os quatro em seis; o C gerou um arquivo menor na carga de 512 funções.
Não houve etapa adicional de strip ou compressão. Os tamanhos não incluem
bibliotecas externas. Nas medições de tempo correspondentes, o Mikasa teve
a menor mediana nas sete compilações e nas seis execuções cronometradas.
Isso não garante liderança em todo programa ou em latências de cauda.

O SHA-256 de cada executável foi conferido novamente antes da execução;
a saída, o status e o stderr vazio foram verificados em todos os aquecimentos
e amostras medidas. Veja os [dados completos de tempo e tamanho](../benchmarks/native-four-sized-3681fc9-2026-12-25.json),
os [benchmarks publicados](https://liy77.github.io/mikasa/docs/pt-br/benchmarks/#checked)
e o [harness para reprodução](../../scripts/benchmarks/native/README-four.md).
O [piloto de tamanho de duas cargas](../benchmarks/native-size-pilot-2026-12-25.json)
e os [tempos históricos do WSL2](../benchmarks/native-four-2858a6b.json)
continuam disponíveis como referência separada, sem misturar os dados.

[O primeiro estágio escrito em Mikasa](../../bootstrap/README.md) cria
executáveis Linux pequenos para um subconjunto aritmético. O Astra atual
compila esse estágio; ele ainda não compila a si próprio nem substitui o SDK.
O SDK distribuído continua sendo compilado com Rust e Cargo.
