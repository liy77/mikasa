# Biblioteca padrão: dados, arquivos e HTTP

[English](../en/stdlib-data-io.md)

## Execute com Mikasa Native

O Mikasa compila para código de máquina por padrão. Comece com `mikasa run main.mika`. Use `mikasa build main.mika` para gerar o executável.

| Execução | Comando | Uso |
| --- | --- | --- |
| Mikasa Native (AOT) | `mikasa run main.mika` | Compilação nativa por padrão |
| Astra VM | `astra run main.mika` | Interpretação e artefatos .ast |
| JIT | `mikasa jit main.mika` | Também disponível com `astra jit main.mika` |
| Mikasa · Rust gerado | `mikasa run --backend rust main.mika` | Projeto configurado com Cargo |

Use o mesmo import nas quatro rotas. Em `@asm`, por exemplo, uma única implementação monta o WAT e valida o binário. Salve este exemplo em `main.mika`. O resultado é 8, o tamanho de um componente vazio.

```mikasa
import { assemble_component } from @asm

func main() {
    match assemble_component("(component)") {
        Ok(bytes) => { println(bytes.len()) }
        Err(code) => { println(0-code) }
    }
}
```

O Native carrega automaticamente o suporte local para montagem, operações matemáticas, buffers, compressão, formatos e efeitos. Para um programa confiável que precise de acesso externo, use `mikasa run --services main.mika`. Use `--no-services` para exigir execução independente.

## Como usar os mesmos serviços nos quatro backends

Para trocar de backend, mantenha os imports e o código do programa. O gerador Rust compila as mesmas interfaces Mikasa e reutiliza o código dos serviços nativos. Os módulos compartilham `@buffer`, inclusive quando um cria os bytes e outro os consome. Nenhum desses imports precisa de `@js`.

- Sistema e estado · `@cpu`, `@gpu`, `@io`, `@cell`
- Rede e transporte · `@net`, `@quic`, `@tls`, `@http`, `@ws`, `@mqtt`
- Dados e compressão · `@data`, `@formats`, `@zip`, `@zlib_fast`

Copie o [exemplo de serviços](https://github.com/liy77/mikasa/blob/main/examples/native/services_parity.mika) para `main.mika` em um projeto Mikasa. Ele imprime 23 vezes `true`. O exemplo abre sockets locais em portas atribuídas pelo sistema e fecha os recursos. Consulta os adaptadores de GPU, testa um índice inválido e parâmetros incorretos de MQTT e cria uma requisição HTTP sem enviá-la. Use `--services` apenas com código confiável.

```sh
mikasa run --services main.mika
astra run main.mika
mikasa jit main.mika
astra jit main.mika
mikasa run --backend rust main.mika
```

Com `@json`, use `object_keys` para obter as chaves em ordem e consulte `len()` antes de acessar um índice. A lista é somente leitura. `as_float` lê números com fração ou expoente e retorna `json_type` para inteiros. O Native converte os decimais em Mikasa, com arredondamento para o valor de 64 bits mais próximo. Os dois leitores funcionam também no executável independente, sem serviços.

```mika
import { decode, as_float, object_keys } from @json

func main() {
    doc = decode("{\"z\":1,\"a\":2}").unwrap()
    keys = object_keys(&doc).unwrap()
    println(keys.len() == 2)
    println(keys[0] == "a")
    println(keys[1] == "z")
    value = decode("-1.25").unwrap()
    println(as_float(&value).unwrap() == -1.25)
}
```

## 1. Leia dados tipados e caracteres UTF-8 completos

Prefira as APIs de JSON e CSV que retornam Result quando uma entrada inválida precisa ser relatada, e não confundida com um valor vazio válido. Elas não leem arquivos nem fazem requisições: passe o texto já disponível.

**JSON:** `json.decode` rejeita entrada malformada. `json.lookup` usa JSON Pointer: `""` seleciona a raiz, `/items/0` seleciona um item, `~1` representa uma barra e `~0` um til. `Ok(None)` quer dizer que o item não existe; `Ok(Some(node))` pode conter o valor JSON `null`. Confira com `kind` ou um leitor tipado como `as_int`. Erro de tipo não vira zero, falso nem texto vazio. Use os atalhos antigos que convertem tipos só quando quiser esse comportamento.

```mika
import { decode, lookup, kind, as_int } from @json

func main() {
    match decode("{\"a/b\":null,\"items\":[7]}") {
        Ok(doc) => {
            match lookup(&doc, "/a~1b") {
                Ok(Some(node)) => { println("present: {}", kind(&node)) },
                Ok(None) => { println("unexpected missing key") },
                Err(code) => { println("lookup error: {}", code) },
            }
            match lookup(&doc, "/absent") {
                Ok(Some(_)) => { println("unexpected key") },
                Ok(None) => { println("absent: missing") },
                Err(code) => { println("lookup error: {}", code) },
            }
            match lookup(&doc, "/items/0") {
                Ok(Some(node)) => {
                    match as_int(&node) {
                        Ok(value) => { println("first item: {}", value) },
                        Err(code) => { println("type error: {}", code) },
                    }
                },
                Ok(None) => { println("unexpected missing index") },
                Err(code) => { println("lookup error: {}", code) },
            }
        },
        Err(code) => { println("parse error: {}", code) },
    }
}
```

[Exemplo completo: stdlib-typed-json.mika](../../examples/mikasa/stdlib-typed-json.mika)

O documento JSON tem limite de 256 KiB e cada ponteiro aceita até 4.096 bytes e 128 segmentos. `object_keys` devolve as chaves ordenadas; `array_len` informa o tamanho de um array. `as_float` não converte inteiros. Para tratar erros, use o código retornado: `json_invalid` é sintaxe, `json_pointer` é ponteiro malformado, `json_index` é índice textual inválido, `json_type` é tipo incompatível, `json_integer_range` é inteiro fora da faixa suportada e `json_limit` é limite excedido.

**CSV:** `csv_text.parse` lê registros separados por vírgula, vírgulas e quebras de linha entre aspas e aspas duplicadas. `csv_text.stringify` coloca todos os campos entre aspas, duplica as aspas literais e termina registros com CRLF. Não tenta inferir cabeçalhos nem converter campos. Em entrada inválida ou acima do limite, retorna `Err`, sem devolver registros parciais.

```mika
import { parse, stringify } from @csv_text

func main() {
    match parse("name,\"city,state\"\r\nAda,\"North, NE\"\r\n") {
        Ok(rows) => {
            match stringify(&rows) {
                Ok(encoded) => {
                    match parse(&encoded) {
                        Ok(reparsed) => { println("records after round trip: {}", reparsed.len()) },
                        Err(code) => { println("parse error: {}", code) },
                    }
                },
                Err(code) => { println("encode error: {}", code) },
            }
        },
        Err(code) => { println("parse error: {}", code) },
    }
}
```

[Exemplo completo: stdlib-csv.mika](../../examples/mikasa/stdlib-csv.mika)

O módulo de texto em memória se chama `csv_text`. Entrada vazia gera zero registros; uma linha em branco contém um campo vazio. Limites: 256 KiB de texto, 4.096 registros e 16.384 campos no total. Os erros incluem `csv_syntax:<offset>` (posição em bytes começando em zero), `csv_limit` e `csv_empty_row` (tentativa de gravar um registro sem campos). O [CSV nativo de fluxo](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-csv.md) tem outra API.

**UTF-8:** Deslocamento em bytes não é índice de caractere. `utf8_bytes_first_invalid` retorna o deslocamento, a partir de zero, onde começa a sequência inválida (inclusive se faltar um byte de continuação ou ele for inválido). Retorna `-1` para um vetor válido. Entrada vazia e byte NUL são válidos. A função de anexar bytes não mudou: use `utf8_can_append_bytes` se precisar de um booleano e mantenha o destino válido e separado. Valores escalares não são caracteres visíveis.

**Texto em memória:** `text_data` oferece contagem e fatia por escalares Unicode (início inclusivo, fim exclusivo), conversão entre texto e bytes UTF-8 e remoção de inteiros duplicados em ordem da primeira ocorrência. Limite de 65.536 bytes ou itens conforme o argumento. A conversão recusa bytes fora de 0–255 e relata UTF-8 malformado pelo deslocamento em bytes. Para exemplos, veja a [referência de texto e vetores](https://github.com/liy77/mikasa/blob/main/docs/pt-br/text-data.md).

```sh
astra run examples/mikasa/stdlib-typed-json.mika
mikasa run --backend rust examples/mikasa/stdlib-typed-json.mika
astra run examples/mikasa/stdlib-csv.mika
mikasa run --backend rust examples/mikasa/stdlib-csv.mika
```

### Texto no AOT independente

Com `astra native`, use os imports nomeados de `text_data` para as cinco operações da tabela. O executável não requer um processo Astra acompanhante. Consuma os resultados no `match` exaustivo ou com `.unwrap()` imediato. `scalar_slice` mede posições por escalares Unicode; o armazenamento nativo de novas strings tem limite agregado de 1 MiB por processo. `utf8_from_bytes` cria uma string independente do vetor consumido. Recusa vetores acima de 65.536 itens e inteiros fora de 0–255 antes de verificar a codificação. Se o UTF-8 for inválido, retorna o deslocamento em bytes do começo da sequência incorreta, sem substituir caracteres.

### CSV em memória no subconjunto JIT

O JIT habilitado aceita as chamadas nomeadas `csv_text.parse` e `csv_text.stringify` com `.unwrap()` imediato ou um `match` sem guardas de `Ok` e `Err`. As tabelas analisadas são somente leitura: consulte `.len()` da tabela e de cada registro, leia uma célula com `rows[i][j]` e serialize uma tabela já analisada. Esse subconjunto não cria nem altera vetores aninhados arbitrários. Cada execução aceita até 16 tabelas e 1 MiB de peso acumulado dos bytes de entrada, além dos limites do parser e das instruções disponíveis ao JIT. [Caso de teste executado](https://github.com/liy77/mikasa/blob/main/tests/fixtures/jit_csv_text.mika).

```sh
cargo test --locked -p astra-vm --features jit --test jit_csv_cli
```

### Normalização de CSV no AOT independente

`import { normalize } from @csv_text` recebe texto UTF-8 e devolve `Result<String, String>` no Rust gerado, na VM e em `astra native` sem lock (Windows/Linux x86-64). Valida toda a entrada e gera CSV canônico: campos entre aspas, aspas internas duplicadas e fim de registro CRLF. Entrada e saída mantêm o limite próprio de 256 KiB do CSV, independente de `text_data`. Sintaxe inválida devolve `csv_syntax:<posição em bytes>`; excesso de limite devolve `csv_limit`. O `astra native` também aceita o subconjunto de tabelas locais abaixo. Não lê arquivos nem a entrada padrão. O texto criado pelo AOT compartilha o limite acumulado de 1 MiB por processo; o JIT comum ainda não implementa `normalize`. [Exemplo executável](../../examples/mikasa/csv_normalize.mika).

A tabela lida fica na função que a consome. Guarde `parse(text).unwrap()` em uma variável local (`mut` para editar) ou use um `match` exaustivo de `Ok` e `Err`. O perfil aceita `rows.len()`, `rows[i].len()`, `rows[i][j]`, atribuição simples a uma célula de tabela mutável e `stringify(&rows)`. O AOT não expõe um `Vec<Vec<String>>` genérico: não dá para passar ou retornar tabelas, guardar uma linha separadamente, inserir linhas nem serializar vetores aninhados arbitrários nesse perfil. As edições precisam caber no armazenamento limitado da tabela nativa. [Exemplo de leitura, edição e serialização](../../examples/mikasa/csv_edit.mika).

### Tabelas CSV no AOT independente

Importe a cópia do módulo `portable_csv_table.mika` do projeto para materializar a tabela, consultar e substituir células, acrescentar ou remover linhas e produzir os bytes do CSV novamente. O executável faz tudo isso sozinho. O formato é um `Vec<int>` de bytes com separadores internos, não o `Vec<Vec<String>>` de `csv_text`. Veja [API, limites e exemplo](../design/standalone-csv-table.md).

### Tabelas CSV com host

O perfil `astra native-hosted-csv` também recebe `csv_text` para analisar tabelas, consultar células, substituir valores e adicionar ou remover linhas. `stringify` serializa em CRLF, preservando quebras dentro das células. O processo PE/ELF executa a lógica, e um processo Astra separado mantém as tabelas. Não é a API CSV genérica do AOT independente. [Exemplo e limites](../design/hosted-native-file.md#bounded-csv-tables).

### Consulta hospedada de uma célula CSV literal

O perfil separado `astra native-hosted-csv` valida um CSV literal com o parser em memória e entrega uma célula ao processo nativo x86-64. `hosted_csv.csv_cell` recebe três literais: o CSV, a linha e a coluna não negativas, com índices começando em zero. O resultado de sucesso é o tamanho em bytes: zero é uma célula vazia válida, e `null` continua sendo texto comum.

Dentro do ramo `Ok`, o programa nativo pode indexar bytes, contar escalares Unicode ou comparar a célula com texto literal. Erros distinguem CSV inválido (`-1`), célula ausente (`-2`) e limite (`-3`). Não lê arquivos nem retorna linhas aninhadas ou `String`. No Windows x86-64, o padrão é um PE nativo; `--wsl` escolhe um ELF no Ubuntu WSL. No Linux x86-64, o padrão é ELF. Nenhum deles habilita `csv_text` completo no AOT independente. [Limites e testes](https://github.com/liy77/mikasa/blob/main/docs/design/hosted-native-file.md#literal-csv-cell-profile).

```sh
astra native-hosted-csv tests/fixtures/hosted_csv_main.mika --trace
```

### JSON tipado no subconjunto JIT

Com o JIT habilitado, `json` oferece `decode`, `lookup`, `kind`, `as_int`, `as_float`, `as_bool`, `as_string`, `array_len`, `object_keys` e `encode`. O documento é opaco e pertence a uma só execução. `as_float(&doc).unwrap()` retorna um número de ponto flutuante e rejeita inteiros JSON. Use `object_keys(&doc).unwrap()` num objeto e depois `keys.len()` ou `keys[0]` para ler as chaves ordenadas. Confira o tamanho antes de indexar. A lista é somente leitura; esse perfil não expõe `Vec<String>`, `Result` ou `Option` de uso geral.

Consuma `decode` e as projeções falíveis com `.unwrap()` imediato ou `match` simples de `Ok` e `Err`. Para `lookup`, use `.unwrap().unwrap()` se souber que o valor existe, ou `match` sem guardas com `Ok(Some(x))`, `Ok(None)` e `Err(e)`. Cada execução retém até 32 documentos e 32 listas de chaves, com orçamento compartilhado de 1 MiB calculado pelo tamanho da entrada, incluindo a cobrança conservadora da raiz em subárvores. Não é uma medida de alocação. A análise e as cópias também consomem as instruções disponíveis para a execução. [Caso de teste executado](https://github.com/liy77/mikasa/blob/main/tests/fixtures/jit_json.mika). [Exemplo de floats e chaves](https://github.com/liy77/mikasa/blob/main/tests/fixtures/jit_json_projections.mika).

```sh
cargo test --locked -p astra-vm --features jit --test jit_json_cli
```

### Checagens de dados portáteis, sem APIs completas em memória

Os auxiliares de contagem e validação em `portable_data` recebem texto UTF-8 e retornam `Result<int,int>`. Não validam um buffer de bytes arbitrário nem alocam campos de CSV, arquivos ou novas strings. Use essas funções quando bastar contar ou validar; mantenha `json`, `csv_text`, `text_data` e `fs` quando precisar dos valores completos nas rotas disponíveis.

- `portable_scalar_count(text)` conta valores escalares Unicode, não bytes nem grafemas. `Err(-1)` significa que o texto passou de 65.536 bytes UTF-8.
- `portable_csv_row_count(text)` valida as regras do CSV em memória e conta os registros, sem devolver seus campos. `Err(-1)` indica um dos limites: 256 KiB, 4.096 registros ou 16.384 campos. Outros erros indicam o deslocamento em bytes UTF-8 a partir de zero, inclusive o fim da entrada quando faltam aspas de fechamento.
- `portable_relative_segments(path, windows)` conta os componentes de um caminho relativo, ignorando segmentos vazios e `.`. Seus códigos `Err` são `-1` acima de 4.096 bytes, `-2` para caminho vazio ou enraizado, sem componentes, ou com dois-pontos no estilo Windows, `-3` para `..` e `-4` para byte NUL. Com `windows: true`, aceita os dois tipos de barra. Não junta caminhos, lê arquivos, valida nomes pelo sistema nem confere se o destino está dentro de uma pasta.

O PE para Windows x86-64 e o ELF para Linux x86-64 (Ubuntu no WSL) executaram e bateram com a saída de referência.

Use `from @portable_data` com os nomes explícitos em programas comuns. Para builds AOT com lock e para gravar artefatos de ownership, copie `std/portable_data.mika` para o projeto e use `import("portable_data.mika")`; assim o arquivo entra no conjunto de fontes registradas. O JIT ativado no Windows também executou a mesma saída com o import nomeado.

### Conversão portátil para bytes UTF-8

Importe `portable_utf8_to_bytes` e `portable_scalar_slice_bytes` de `portable_data`. As duas funções retornam `Result<Vec<int>,int>`: cada inteiro de 0 a 255 representa um byte. A primeira retorna todos os bytes; a segunda recebe um intervalo de escalares Unicode `[início, fim)`, não bytes nem grafemas. Entrada acima de 65.536 bytes UTF-8 retorna `Err(-1)`; intervalo inválido retorna `Err(-2)`. Um intervalo vazio válido retorna `Ok([])`.

A alteração no nativo direto também permite a forma verificada `Result<Vec<int>, int|bool>`, mas não torna disponíveis strings próprias, linhas de CSV aninhadas nem objetos JSON. Use `match` para o resultado na VM comum. [Caso de teste executado](https://github.com/liy77/mikasa/blob/main/tests/fixtures/owned_vector_result.mika).

```sh
cargo test --locked -p astra-vm --features jit --test owned_vector_result_cli
```

### Subconjunto portátil de escalares JSON

`std/portable_json.mika` é um import explícito de fonte local. Confere uma entrada inteira que contenha só `null`, um booleano ou um inteiro de 64 bits com sinal. `portable_json_atom_kind` devolve `Ok(0)` para null, `Ok(1)` para booleano e `Ok(2)` para inteiro. `portable_json_integer` e `portable_json_bool` devolvem os valores nos tipos correspondentes.

Os códigos são `Err(-1)` para entrada inválida ou fora do subconjunto, `Err(-2)` para outro tipo suportado, `Err(-3)` para inteiro fora da faixa e `Err(-4)` para entrada com mais de 4.096 bytes UTF-8. Uma string, array, objeto, decimal ou expoente pode ser JSON válido e ainda assim ser recusado aqui. Não é um parser de documentos JSON nem substitui `json.decode` e `lookup`.

Copie `std/portable_json.mika` ao lado do programa e use `import("portable_json.mika")`. O teste comparou VM, Rust em release, PE Windows, ELF Linux em WSL e JIT ativado. O JIT repetiu os 24 resultados, inclusive 4.096/4.097 bytes e os extremos de `i64`. No Windows com Ubuntu no WSL, acrescente `--wsl` ao teste Python para executar o ELF; gerar o binário para Linux não equivale a executá-lo.

Repita as verificações dos subconjuntos portáteis

```sh
cargo test --locked -p astra-vm --features jit --test portable_data_cli
python tests/portable_json_cli.py --mikasa path-to-mikasa --astra path-to-astra --jit-astra path-to-enabled-astra
```

### Consulta JSON no AOT independente

`portable_json_locate` valida o documento inteiro e aplica um JSON Pointer RFC 6901 a objetos e arrays de até 64 KiB. O resultado identifica o tipo e o intervalo do valor nos bytes originais. O localizador distingue JSON nulo de caminho ausente e erro. Ele roda no executável sem host, mas não devolve o `JsonDocument` da API `json`. Veja [limites e exemplos](../design/standalone-json-document.md).

### Documentos JSON com host

O perfil experimental `astra native-hosted-json` executa um processo PE no Windows ou ELF no Linux x86-64, sem VM nem JIT. Use o módulo próprio `hosted_json` para analisar um documento, navegar por objetos e arrays com JSON Pointers literais, ler chaves ordenadas ou obter JSON canônico. Os `match` exaustivos distinguem caminho ausente, `null` presente e ponteiro inválido. O executável consulta textos e chaves por funções limitadas. `as_float` expõe os bits exatos do número, sem aritmética de ponto flutuante no AOT. Não é a API comum `json` nem um runtime genérico para `String` ou `Vec<String>`.

No Windows x86-64, o padrão é PE nativo e, no Linux x86-64, ELF. No Windows, acrescente `--wsl` só para executar o ELF no Ubuntu WSL. Não adiciona `json.decode` ao AOT independente, não é um programa autônomo e não é uma sandbox de código nativo. [Limites e erros do perfil](https://github.com/liy77/mikasa/blob/main/docs/design/hosted-native-json.md).

```sh
astra native-hosted-json tests/fixtures/hosted_json_objects.mika --trace
```

## 2. Limite a leitura e substitua arquivos inteiros

Importe `join_path`, `read_text_bounded`, `list_sorted` e `write_text_atomic` de `fs`. Prefira essas versões com Result quando um arquivo vazio, um diretório vazio e uma falha de leitura não devem ser confundidos. Os atalhos antigos conservam o comportamento.

`join_path(base, child, style)` combina texto nos estilos `posix`, `windows` ou `host`. Recusa um segundo caminho enraizado, com prefixo de unidade ou com `..`. É uma operação textual: não resolve links simbólicos nem assegura que o alvo esteja dentro de uma pasta. Autorize os caminhos reais separadamente.

`read_text_bounded(path, max_bytes)` recebe um limite de 0 a 16 MiB e recusa UTF-8 inválido ou conteúdo grande demais sem devolver um pedaço. `list_sorted(path, max_entries)` devolve nomes UTF-8 ordenados do diretório imediato, sem recursão e com limites de entradas e tamanho total. Uma falha ao listar não é um diretório vazio.

`write_text_atomic(path, text)` cria uma pasta temporária única ao lado do destino, grava e sincroniza o arquivo novo dentro dela e faz uma única substituição no mesmo sistema de arquivos. Uma falha antes da substituição mantém o destino anterior. Isso não é um lock entre processos, preservação de metadados, nem garantia de que a entrada no diretório sobreviva a uma queda de energia.

A listagem aceita até 4.096 entradas e 1 MiB no total dos nomes. Códigos como `not_found`, `byte_limit_exceeded`, `entry_limit_exceeded` e `invalid_utf8` permitem tratar a diferença. Veja o [exemplo de leitura, listagem e troca](https://github.com/liy77/mikasa/blob/main/docs/pt-br/portable-files.md) com arquivos virtuais.

Ao declarar efeitos, indique `#[needs(fs)]` nas operações de arquivo e acrescente `io` se imprimir. A anotação não dá permissões do sistema nem isola o acesso. Escreva em uma pasta descartável ou use `astra test` com os arquivos virtuais suportados.

```mika
import { join_path } from @fs

func main() {
    match join_path("examples/mikasa", "notes.txt", "posix") {
        Ok(path) => { println("path: {}", path) },
        Err(code) => { println("path error: {}", code) },
    }
    match join_path("examples/mikasa", "../notes.txt", "posix") {
        Ok(_) => { println("unexpected unsafe child") },
        Err(code) => { println("rejected: {}", code) },
    }
}
```

[Exemplo completo: stdlib-paths.mika](../../examples/mikasa/stdlib-paths.mika)

Caminhos relativos seguem o diretório de trabalho do processo. O Astra começa na pasta da chamada; o Rust gerado e executado pelo Mikasa normalmente começa em `dist/rust`. Para comparar os backends no sistema real, use os mesmos caminhos absolutos autorizados. Arquivos de teste do Astra mantêm caminhos virtuais próprios.

O exemplo de caminhos só combina texto. Não cria, não lê e não substitui nenhum arquivo.

```sh
astra run examples/mikasa/stdlib-paths.mika
mikasa run --backend rust examples/mikasa/stdlib-paths.mika
```

### Leitura hospedada de um arquivo UTF-8

O perfil separado `astra native-hosted-file` lê um arquivo regular escolhido pelo host com `--allow-read`. O programa não escolhe esse caminho. No Windows x86-64, executa um PE nativo por padrão ou um ELF Linux com `--wsl`; em ambos os casos, o caminho pertence ao sistema de arquivos do Windows. No Linux x86-64, executa um ELF. Esse perfil não é uma sandbox.

A chamada `hosted_file.read_text_limit` recebe um limite literal de até 65.536 bytes UTF-8 e retorna o comprimento em bytes ou um código de erro. O programa nativo pode indexar bytes, contar escalares Unicode e comparar com texto literal, sem receber uma `String` ou ler arquivos sozinho. Não lista, não escreve e não substitui o módulo `fs`. Para testar, crie `granted.txt` com até cinco bytes UTF-8. [Limites, permissões e erros](https://github.com/liy77/mikasa/blob/main/docs/design/hosted-native-file.md).

```sh
astra native-hosted-file tests/fixtures/hosted_file_main.mika --allow-read ./granted.txt --trace
```

Com o recurso `jit`, `astra jit-hosted-file` executa o mesmo subconjunto fechado em código de máquina gerado por Cranelift. O host confere e compila a fonte antes de ler o único caminho autorizado. O programa recebe um conjunto fixo de bytes UTF-8 para a execução; não pode abrir outros arquivos, listar ou escrever. A saída tem limite de 64 KiB e só é entregue após sucesso. Não usa VM ou WSL, não amplia o `fs` do JIT comum e não é uma sandbox.

```sh
astra jit-hosted-file tests/fixtures/hosted_file_main.mika --allow-read examples/mikasa/portable-fs-a.txt --trace
cargo test --locked -p astra-vm --features jit --test jit_hosted_file_cli
```

## 3. Autorize explicitamente a origem da requisição HTTP

Use `http_guarded.get_text(url, timeout_ms, max_bytes)` com `run-guarded` na VM comum do Astra. É um cliente separado do módulo legado `http`, não uma chave de permissões para todo o programa. Começa sem permissão; conceda só a origem que a requisição autorizada precisa.

Use `astra run-guarded` para a VM. A rota separada `mikasa run-guarded-rust` só compila um subconjunto fechado de uma requisição literal com limites e usa o mesmo launcher para intermediar a chamada. Não equivale a `mikasa run --backend rust` comum, transpilação Rust geral, AOT independente ou JIT comum do Astra, um executável HTTP independente ou uma sandbox do sistema. A autorização fica com o launcher; o exemplo compilado recebe apenas o resultado limitado. Use compilador e linker Rust confiáveis nessa rota.

Para a rota JIT, use `mikasa jit-guarded` com o recurso `jit` habilitado. Os perfis Rust e JIT aceitam o mesmo subconjunto fechado: uma chamada com URL e limites literais. O JIT compila para Wasm e roda código de máquina por Cranelift, com a autorização e a rede mantidas no processo host. Não usa interpretador, Cargo ou compilador Rust, e não muda `mikasa jit` comum nem o AOT independente. Omitir a autorização devolve `http_denied` sem conexão.

Para AOT, o perfil experimental `mikasa aot-guarded` compila o mesmo fonte fechado para PE Windows ou ELF Linux x86-64. O processo Mikasa que o inicia mantém a autorização, faz a requisição e entrega apenas o resultado limitado ao processo nativo. No Windows x86-64, o padrão é um PE nativo. Use `--wsl` para iniciar um ELF Linux no Ubuntu, com o servidor de teste ainda no Windows. No Linux x86-64, o padrão é ELF. Isso não dá rede ao processo nativo nem altera o AOT independente.

Use um servidor local de loopback no exemplo. Autorize a origem exata (esquema, host e porta), limite o tempo e o tamanho do corpo e trate tanto `Err(code)` quanto uma resposta HTTP concluída. Em resposta, `status` é o código HTTP, `ok` indica 2xx e `body` é texto. Um HTTP 404 não é, por si só, erro de transporte.

Só há GET: HTTP sem TLS aceita apenas um destino numérico de loopback; um hostname HTTPS exige um IP passado pelo host com `--http-connect-ip`. A validação TLS continua ativa. Por autorização, até 16 requisições iniciadas; cada chamada exige 1–30.000 ms e 1–1.048.576 bytes. O prazo cobre conexão, negociação TLS, cabeçalhos e corpo. Uma resposta 3xx é recusada como `http_redirect`; só respostas de texto UTF-8 sem compressão são aceitas.

Não há redirecionamentos, cookies, credenciais, proxies ou DNS implícitos. A CLI com autorização não é uma sandbox do processo: os filtros e limites valem para os caminhos suportados. Uma falha por prazo ou cancelamento não quer dizer que o servidor não tenha recebido a requisição.

Sem autorização válida, a chamada retorna `http_denied`. Outras falhas incluem `http_deadline`, `http_body_limit`, `http_invalid_utf8` e `http_cancelled`. Um host incorporado confiável pode sinalizar cancelamento durante a E/S; o processo verifica o sinal periodicamente. Interromper a CLI encerra o processo, não desfaz ações no servidor.

```mika
import { get_text } from @http_guarded

func main() {
    match get_text("http://127.0.0.1:8089/", 1500, 4096) {
        Ok(response) => { println("{} {}", response.status, response.body) },
        Err(code) => { println("request error: {}", code) },
    }
}
```

[Exemplo completo: stdlib-http-guarded.mika](../../examples/mikasa/stdlib-http-guarded.mika)

O exemplo deixa a função que imprime a resposta sem anotação porque o acesso a membros está fora do subconjunto estático atual de `needs`. A permissão explícita do host continua obrigatória.

O launcher com autorização lê um único arquivo de entrada com limite de tamanho. Não segue importações de arquivos locais nem carrega bridges nativas/gráficas ou artefatos da VM. Só estão disponíveis os imports nomeados permitidos e o cliente HTTP autorizado; as APIs legadas de rede e processo não servem como alternativa.

Em um terminal, inicie o servidor descartável de loopback abaixo. No outro, rode o cliente. Encerre o servidor com Ctrl+C ao terminar.

```sh
node -e "require('node:http').createServer((_req, res) => { res.setHeader('Content-Type', 'text/plain'); res.end('hello'); }).listen(8089, '127.0.0.1')"
astra run-guarded --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
mikasa run-guarded-rust --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
mikasa jit-guarded --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
mikasa aot-guarded --allow-http-origin http://127.0.0.1:8089 examples/mikasa/stdlib-http-guarded.mika
```

## ML-KEM-768 hospedado, perfil fechado

O perfil opcional `astra jit-pqc` roda um exemplo local e fechado, com autorização explícita para o provedor ML-KEM-768. As chaves privadas e os segredos ficam no processo host; o exemplo não lê nem imprime esses valores. O perfil não aceita bytes externos de chave pública ou texto cifrado, não habilita `pqc` no `astra jit` comum e não funciona no AOT independente. Para usar os bytes públicos ou o texto cifrado em outro sistema, use a API VM/Rust comum. [Restrições do perfil](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-jit-pqc.md).

```sh
astra jit-pqc --allow-ml-kem768 examples/mikasa/ml-kem-768-jit.mika
```

Há também o perfil separado `astra native-hosted-pqc`: o emissor direto do Mikasa compila um PE Windows ou ELF Linux x86-64 e o processo host mantém o provedor e todo o material de chave. No Windows, o padrão é PE nativo; no Linux, ELF. No Windows, `--wsl` escolhe explicitamente o ELF Linux no Ubuntu WSL. Não aceita bytes externos nem habilita `pqc` no AOT independente. [Perfil nativo hospedado](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-hosted-native-pqc.md).

```sh
astra native-hosted-pqc --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
```

### Listagem e gravação com autorização explícita

Os modos hospedados também aceitam as chamadas comuns `fs.read_text_bounded`, `fs.list_sorted` e `fs.write_text_atomic` em um subconjunto. O nome relativo literal do programa precisa coincidir com o último componente do caminho absoluto autorizado. O mesmo código pode rodar na VM, mas no AOT a autorização ainda passa pelo processo Astra; não há acesso implícito ao sistema de arquivos.

Use `astra native-hosted-list FILE.mika --allow-list DIRETORIO_ABSOLUTO` para listar nomes, ou `astra native-hosted-write FILE.mika --allow-write ARQUIVO_ABSOLUTO` para substituir um arquivo. A permissão fica no host e não é derivada do código-fonte. Falhas não são tratadas como lista vazia ou gravação bem-sucedida. Veja [exemplos e limites](../portable-files.md#hosted-aot-directory-listing-and-replacement).

### Codecs Unicode e formato CSV em AOT standalone

As funções nomeadas de `@portable_data` abaixo não exigem o broker host.
As conversões Unicode retornam `Result<Vec<int>,int>`: vetores de bytes UTF-8,
unidades UTF-16 (não bytes dependentes de endianness) ou escalares Unicode,
conforme indicado. Preservam NUL e escalares de planos suplementares.
Não inserem ou removem BOM. Não implementam normalização Unicode nem
segmentação de grafemas.

| Função | Resultado em caso de sucesso |
| --- | --- |
| `portable_utf8_to_scalars(text)` | Valores escalares Unicode |
| `portable_scalars_to_utf8(&scalars)` | Bytes UTF-8 |
| `portable_utf8_to_utf16(text)` | Unidades UTF-16, incluindo pares substitutos |
| `portable_utf16_to_scalars(&units)` | Valores escalares Unicode |
| `portable_utf16_to_utf8(&units)` | Bytes UTF-8 |
| `portable_csv_column_counts(text)` | Quantidade de campos de cada registro |
| `portable_csv_is_rectangular(text)` | Verdadeiro quando todos os registros têm o mesmo número de campos (inclusive entrada vazia) |

Erros Unicode: -1 para entrada/saída superior a 65.536 bytes/itens, -2
para valores escalares inválidos ou unidades UTF-16 malformadas. A entrada
UTF-8 é uma string da linguagem; para bytes desconhecidos, use a operação
estrita existente `utf8_from_bytes`. O CSV usa os mesmos limites de 256 KiB,
4.096 registros e 16.384 campos e offsets de erro de sintaxe em bytes de
`portable_csv_row_count`. A verificação de formato valida o documento
inteiro sem criar strings de registros aninhados ou aceitar aspas inválidas.

```mika
import { portable_utf8_to_scalars, portable_csv_column_counts } from @portable_data
func main() {
    match portable_utf8_to_scalars("é🦀") {
        Ok(values) => println(values[1]),
        Err(code) => println(code),
    }
    match portable_csv_column_counts("a,b\n1,2") {
        Ok(columns) => println(columns[1]),
        Err(code) => println(code),
    }
}
```

Saída: `129408`, depois `2`. Exemplo completo:
[portable_unicode_csv.mika](https://github.com/liy77/mikasa/blob/main/examples/native/portable_unicode_csv.mika).

O exemplo completo executou 22 verificações na VM comum, VM com ownership
verificado, ELF Linux standalone (PATH vazio) e Rust gerado. Os dois
artefatos x86-64 foram gerados: ELF 30.088 bytes (29,38 KiB), PE 31.232 bytes
(30,50 KiB). É o tamanho do executável, não uso de RAM nem tempo de execução;
o PE não foi executado nesta verificação em Linux.

## Referência por operação

| Família de APIs | Mikasa Native (AOT) | Astra VM | JIT | Mikasa · Rust gerado |
| --- | --- | --- | --- | --- |
| @asm · WAT, Component Model | assemble_wat | assemble_wat | assemble_wat | assemble_wat |
| I/O nativo com banco de bytes, ambiente/processos e TCP/UDP IPv4 | PE Windows x86-64 e ELF Linux; banco de bytes e sockets cliente limitados [limites](astra-native-streams.md) | Nao esta API | Nao esta API | Nao esta API |
| Tempo · `@time` | Duration, Instant, SystemTime | Duration, Instant, SystemTime | Duration, Instant, SystemTime | Duration, Instant, SystemTime |
| Colecoes genericas | HashMap/HashSet, VecDeque circular e iteradores escalares [limites](native-collections.md) | Tipos int/bool | Nao verificado nesta expansao | Modulo Rust complementar |
| Auxiliares numericos e de colecoes | PE Windows e ELF Linux executados | Modulos portateis nomeados | Nao verificado nesta expansao | Sete modulos portateis |
| Atômicos e sincronização | 21 operações atômicas, threads, canais e travas | 21 operações atômicas, threads, canais e travas | 21 operações atômicas, threads, canais e travas | 21 operações atômicas, threads, canais e travas |
| Fluxos e compressão | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress | base64_encode_stream, base64_decode_stream, csv_rewrite, zlib_compress, zlib_decompress |
| JSON tipado · `json.decode`, `lookup` | `decode`, `lookup`, `kind`, `as_int`, `as_float`, `as_bool`, `as_string`, `array_len`, `object_keys`, `encode` | VM comum com código-fonte e artefato comum | Operações de leitura nomeadas, incluindo `as_float` e `object_keys` | Disponível |
| CSV em memória · `csv_text` | `parse`, `stringify` e `normalize` | VM comum com código-fonte e artefato comum | Analisa e serializa tabelas somente leitura; não cria matrizes | Disponível |
| Consulta hospedada de uma célula CSV literal · `hosted_csv` | PE no Windows x86-64 e ELF no Linux x86-64, em perfil hospedado | Não se aplica ao perfil | Não se aplica ao perfil | Não se aplica ao perfil |
| CSV de tabelas com host · perfil de `csv_text` | PE e ELF: editar células/linhas e serializar | Não se aplica ao perfil | Não se aplica ao perfil | Não se aplica ao perfil |
| Tabela CSV portátil por bytes · `portable_csv_table.mika` | PE e ELF realmente executados, sem host | Verificado | Não verificado nesta matriz | Caso de teste verificado |
| Texto e coleções próprios · `text_data` | `scalar_count`, `scalar_slice`, `utf8_to_bytes`, `utf8_from_bytes`, `stable_unique_ints` | VM comum | Cinco funções; chamadas diretas, `.unwrap()` ou `match` restrito | Disponível |
| Checagens portáteis de texto, CSV e caminhos · `portable_data` | Windows PE e Linux ELF executados | VM comum verificada | JIT ativado no Windows executou | Verificado |
| Conversão portátil para bytes UTF-8 · `portable_data` | PE no Windows e ELF no Linux executados | VM comum, com `match` explícito | JIT ativado no Windows executou | Verificado |
| Átomos JSON limitados · arquivo `portable_json.mika` | Windows PE e Linux ELF executados | VM comum verificada | JIT ativado no Windows executou | Verificado |
| Documentos JSON com host · `hosted_json` | PE no Windows x86-64 e ELF no Linux x86-64, em perfil hospedado | Não disponível | Não disponível | Não disponível |
| Consulta JSON portátil · `portable_json_locate` | PE e ELF executados, sem host | Verificado | Caso de teste verificado | Caso de teste verificado |
| UTF-8 portátil · import de fonte `std/utf8.mika` | Veja [o subconjunto portátil e os limites do alvo](https://github.com/liy77/mikasa/blob/main/docs/pt-br/portable-utf8-map.md) | VM comum | Veja [o subconjunto JIT verificado](https://github.com/liy77/mikasa/blob/main/docs/pt-br/astra-jit.md); não presuma todos os auxiliares de buffer | Disponível |
| Arquivos com limites · `fs` | `join_path`, `read_text_bounded`, `list_sorted` e `write_text_atomic` nomeados no PE Windows e no ELF Linux | VM comum; fixtures virtuais suportadas em `astra test` | Funções com limites nomeadas no JIT com a opção ativada | Disponível com caminhos reais do host |
| Leitura hospedada de um arquivo UTF-8 · `hosted_file` | PE no Windows x86-64 e ELF no Linux x86-64, em perfil hospedado | Não disponível nesse perfil | Apenas `astra jit-hosted-file` com `jit` ativado | Não disponível nesse perfil |
| Listagem e gravação com host · `hosted_file` | PE/ELF com concessões separadas e sem fallback | Não se aplica ao perfil | Não disponível | Não se aplica ao perfil |
| HTTP com autorização · `http_guarded` | PE Windows ou ELF Linux x86-64 com host; apenas `mikasa aot-guarded` | Apenas `astra run-guarded` com a origem autorizada | Apenas `mikasa jit-guarded` com `jit` ativado | Só `mikasa run-guarded-rust`, subconjunto restrito |
| ML-KEM-768 · `pqc` | Não disponível | Apenas VM comum a partir do código-fonte | Não disponível | Disponível via provedor |
| ML-KEM-768 hospedado, perfil fechado | PE Windows ou ELF Linux x86-64; `native-hosted-pqc` com autorização | Não se aplica ao perfil | Somente `astra jit-pqc`, com autorização explícita | Não se aplica ao perfil |

## Serviços de sistema e memória

Use [@system](native_services_system.md) para consultar o ambiente ou pedir uma permissão. Use `@buffer` para compartilhar bytes entre chamadas. No Native use `mikasa run --services main.mika` para acesso ao sistema. A consulta de permissões usa a mesma implementação do host na VM, no JIT e no Rust gerado.

### Como conferir a paridade

O teste usa o mesmo arquivo Mikasa em cada comando. Compara valores esperados de `@atomic`, `@sync` e `@time`, além dos bytes de Base64, CSV e zlib. Use os binários com JIT habilitado. Os testes de threads usam funções nomeadas.

```sh
node scripts/test-system-backends.mjs target/debug/mikasa target/debug/astra
```

### Texto e bytes com @crypto

O exemplo [crypto_parity.mika](https://github.com/liy77/mikasa/blob/main/examples/native/crypto_parity.mika) usa os mesmos serviços de bytes de `@data`. Importe as funções por nome. `hex_decode` e `base64_decode` retornam texto UTF-8. A entrada inválida, um resultado que não seja UTF-8 e a entrada vazia produzem uma string vazia. Use Base64 com preenchimento. Para preservar bytes arbitrários ou distinguir erros, use `@data` com `@buffer`.

O teste aceita nomes de exemplos para executar só os casos escolhidos. Abaixo, o primeiro verifica codificação, resumos e HMAC. O segundo envia um vetor a um worker e reutiliza os recursos após o último `drop`.

```sh
node scripts/test-system-backends.mjs target/debug/mikasa target/debug/astra crypto_parity arc_vectors
```

### Extrair um campo com @awk

Use a importação nomeada de `awk_field` para ler apenas um campo. O índice começa em 1. O campo 0 devolve a linha inteira. Um espaço como separador agrupa espaços e tabulações. Qualquer outro separador é literal e pode ter vários caracteres. Um índice negativo, um separador vazio ou um campo ausente devolvem texto vazio nessa função. A função `awk` que devolve uma lista de linhas ainda depende do suporte a vetores de texto.

```mikasa
import { awk_field } from @awk

func main() {
    println(awk_field("um::dois::três", 2, "::") == "dois")
    println(awk_field("  a\t b   c", 2, " ") == "b")
    println(awk_field("um→ação", 2, "→") == "ação")
    println(awk_field("a,,b", 2, ",") == "")
    println(awk_field("x,y", 0, ",") == "x,y")
    println(awk_field("x,y", 3, ",") == "")
}
```
