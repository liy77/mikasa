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

Em um checkout com o Astra atual, reproduza o teto de tamanho em três programas
representativos, nos dois formatos:

```sh
scripts/benchmarks/native/check-size.sh "$(command -v astra)"
```

[O primeiro estágio escrito em Mikasa](../../bootstrap/README.md) cria
executáveis Linux pequenos para um subconjunto aritmético. O Astra atual
compila esse estágio; ele ainda não compila a si próprio nem substitui o SDK.
O SDK distribuído continua sendo compilado com Rust e Cargo.
