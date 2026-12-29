# CSV nativo em Mikasa

[English](../en/astra-csv.md)

O Mikasa compila o módulo `csv` e a CLI de exemplo para um ELF independente
em Linux x86-64. Tanto a leitura quanto a escrita são implementadas em
[Mikasa](../../std/native/csv.mika). O executável gerado não usa a VM, Cargo,
rustc, shell, bibliotecas dinâmicas ou um comando CSV externo.

```sh
astra native examples/native/csv_filter.mika --target linux-x86_64 -o ./mika-csv
./mika-csv dados.csv > normalizado.csv
printf 'nome,"cidade, uf"\n' | ./mika-csv
```

O separador de campos é vírgula; são aceitos finais de registro LF e CRLF,
campos vazios ou entre aspas, aspas duplicadas, quebras de linha em campos
entre aspas e um registro final sem terminador. A saída põe **todos os
campos entre aspas**, duplica aspas literais e encerra registros com CRLF.
Preserva os bytes contidos nos campos, inclusive espaços, Unicode, NUL
e CRLF internos. Não decodifica o conjunto de caracteres, não infere cabeçalho,
não altera tipos de dados e não exige o mesmo número de campos por linha.
Aspas inválidas e CR isolado fora de aspas são erros.

A CLI lê um arquivo, ou stdin quando não há caminho ou se ele for `-`.
Use `--` antes de um nome de arquivo que pareça uma opção, e `--help` para
ver o uso. Os códigos de saída são 0 (sucesso), 2 (CSV inválido, erro de
uso ou E/S) e 3 (registro grande demais). Em erro de sintaxe ou de
tamanho, a saída pode conter os registros válidos anteriores, nunca
parte do registro inválido. O diagnóstico informa o deslocamento em
bytes, contado a partir de zero.

## Reutilizar o módulo

```mika
import { csv_rewrite } from @csv

func IO<void> main() {
    status = csv_rewrite(131072, true)
    if status == 1 { native_exit(2) }
    if status == 2 { native_exit(3) }
}
```

A assinatura de `csv_rewrite` é
`func IO<IntRange<0,2>> csv_rewrite(maximum: IntRange<4,786432>, report: bool)`.
Ele transforma a entrada nativa ativa em stdout e retorna 0, 1 ou 2 (sucesso,
sintaxe e tamanho, nessa ordem). `report` controla o diagnóstico em stderr.
O compilador confere o limite refinado e impede a chamada a partir de uma
função `Pure<T>`. O limite inclui toda a linha **já normalizada**, com aspas
e CRLF. A CLI usa o máximo de 768 KiB; o número de registros não é limitado
por esse valor. A leitura é em blocos de 64 KiB e a área nativa total é 1 MiB.
Não compartilhe essa área de bytes com uma operação concorrente. O módulo
não é carregado pela VM nem pelo transpiler Rust.

## Validar e medir

```sh
cargo test --locked --release -p astra-vm --test native_csv
taskset -c 2 node scripts/bench_astra_csv.mjs target/release/astra
```

O benchmark gera 400.000 registros com aspas, vírgulas, Unicode e
campos multilinha e confere cada byte gravado contra uma saída esperada
gerada diretamente dos campos. A medição usa cache aquecido e direciona
stdout para `/dev/null`; inclui iniciar o ELF, ler o CSV, analisá-lo e
reescrever a saída, sem incluir a compilação. Três aquecimentos e doze
amostras dão mediana, p90 e os tempos individuais.
