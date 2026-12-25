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

## Comparação inicial de tamanho

Em Linux x86-64, dois programas equivalentes da suíte de aritmética com
checagem produziram os seguintes arquivos (em bytes):

| Programa | Mikasa | Blood 0.0.22 | C | Rust |
| --- | ---: | ---: | ---: | ---: |
| branch | 935 | 204.168 | 16.128 | 4.486.784 |
| signed | 838 | 204.168 | 16.128 | 4.487.032 |

Os executáveis foram validados pela saída, sem uma etapa extra de strip ou
compressão. A medida é do arquivo e não inclui dependências externas; as
opções de compilação, hashes e amostras estão nos [dados da medição](../benchmarks/native-size-pilot-2026-12-25.json).
São apenas dois programas, não uma garantia para todos os binários. A rodada
teve duas amostras e serve para avaliar tamanho; não é confirmação de velocidade.

[O primeiro estágio escrito em Mikasa](../../bootstrap/README.md) cria
executáveis Linux pequenos para um subconjunto aritmético. O Astra atual
compila esse estágio; ele ainda não compila a si próprio nem substitui o SDK.
O SDK distribuído continua sendo compilado com Rust e Cargo.
