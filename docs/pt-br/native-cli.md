# CLI nativa e ferramentas integradas

[English](../en/native-cli.md)

Mikasa é o comando principal para programas e ferramentas. AOT nativo é o padrão para fontes comuns no Windows/Linux x86-64. O compilador emite código de máquina real; não tenta silenciosamente outra VM ou Cargo quando a fonte não é suportada. Comandos especializados do Astra continuam como opções de compatibilidade.

## Um comando por objetivo

| Objetivo | Comando |
| --- | --- |
| Checar sintaxe e imports | `mikasa check main.mika` |
| Checar alvo nativo | `mikasa check --backend native main.mika` |
| Compilar e executar nativo | `mikasa run main.mika` |
| Executar nativo com serviços gerenciados | `mikasa run --services main.mika` |
| Gerar executável independente | `mikasa build main.mika -o app` |
| Compilar PE Windows | `mikasa build main.mika --target windows-x86_64 -o app.exe` |
| Objeto para um app de iPhone | `mikasa build main.mika --target ios-arm64 -o main.o` |
| Interpretar na VM | `mikasa run --backend vm main.mika` |
| Gerar artefato VM | `mikasa build --backend vm main.mika -o app.ast` |
| Rodar via Rust/Cargo | `mikasa run --backend rust main.mika` |
| Gerar projeto Rust | `mikasa build --backend rust main.mika` |
| Rodar JIT (feature habilitada) | `mikasa run --backend jit main.mika` |

O modo de serviços executa código de máquina PE/ELF real com um host explícito para E/S gerenciada. Não é um binário independente nem sandbox. Para outras arquiteturas de host, selecione um backend de execução suportado. Consulte `--help` e a [referência da CLI](cli-reference.md).

## Objetos arm64 para iOS, macOS e Linux

`--target ios-arm64`, `ios-simulator-arm64`, `macos-arm64` e `linux-arm64` geram um arquivo objeto em vez de um executável, em qualquer host. O linker da própria plataforma termina o trabalho; por isso um app de iPhone ainda é vinculado e assinado em um Mac.

```mika
#[link(name = "host", kind = "static")]
extern "C" {
    func i64 host_add(a: i64, b: i32);
    func str host_name(text: str);
    func void host_show(text: str);
}
func main() { host_show(host_name("Mikasa")) }
```

```sh
mikasa build main.mika --target ios-arm64 -o main.o
xcrun --sdk iphoneos clang -target arm64-apple-ios16.0 main.o mikasa_aot_rt.c host.m -framework UIKit -o App
```

- `mikasa_aot_rt.c`, gravado ao lado do objeto, tem `int mikasa_run(void)`, que executa `main`. Chame-a em uma thread com pelo menos 4 MiB de pilha ou compile o arquivo com `-DMIKASA_AOT_MAIN` para um programa de terminal.
- `kind = "static"` declara funções que o linker encontra. Elas recebem até oito valores `i32`, `i64`, `f32`, `f64`, `bool` ou `str` e devolvem um deles ou nada. O texto é UTF-8 terminado em zero: C não deve guardar o ponteiro que recebe, e Mikasa copia o que recebe.
- Contratos, limites, divisão e overflow param o programa como nos outros alvos nativos. Serviços, imports de Rust e WebAssembly, locks de fonte e documentos MocidaUI são recusados.
- `#[cfg(target_os = "ios")]` e `#[cfg(target_arch = "aarch64")]` escolhem código para eles.

## Trabalhe com dados pelo terminal

As ferramentas rodam dentro do executável Mikasa compilado, sem depender dos executáveis externos jq, awk, grep ou FD, interpretador ou Cargo. Implementam subconjuntos documentados, não são substituições completas dos utilitários GNU.

```sh
mikasa jq -r '.items[] | .name' response.json
mikasa jq -r 'select(.level == "warn") | .message' events.jsonl
mikasa grep -F 'WARN' application.log
mikasa awk -F ',' '{print $2}' users.csv
mikasa fd -i --max-depth 2 log ./data
mikasa du ./data
```

Combine etapas com pipes normais do shell.

```sh
mikasa jq -r '.message' events.jsonl | mikasa grep -F 'timeout'
```

- JSON: entrada em fluxo, identidade, campos, índices, expansão, length, filtros de igualdade/desigualdade e pipelines. `-c` compacto; `-r` strings cruas. Programas jq completos e módulos não são suportados.
- Busca: filtro de texto literal por padrão; use -E para regex. O alias `mikasa rg` executa a mesma ferramenta, não toda a sintaxe regex e travessia do ripgrep.
- AWK: projeção de colunas, não linguagem de programação AWK completa; aspas CSV não são interpretadas.
- FD: busca literal de nomes de arquivo; `-e json` (repetível) filtra por extensão; opções de tipo/profundidade/ocultos.
- DU: bytes lógicos de arquivos regulares por raiz; consulte a ajuda para blocos alocados e hard links.

Use stdin omitindo o caminho de entrada ou usando `-` onde suportado. Confira o código de saída antes de consumir resultados de uma automação.

## Desempenho

[Painel de benchmarks](https://liy77.github.io/mikasa/docs/pt-br/benchmarks/#cli-tools): medições reais do processo inteiro, com saída equivalente verificada, incluindo jq, ripgrep e ferramentas Blood quando disponíveis. Os dados valem para as entradas, revisão, configuração release e máquina utilizados; não implicam que todas as bibliotecas Mikasa sempre superam Rust ou qualquer concorrente.

## Para agentes

Prefira caminhos explícitos e `--format json` / `--format compact` em inspect e verify. Teste a saída no backend selecionado e não desative proteções ou troque o backend para esconder recursos ainda não suportados. Veja o [fluxo para agentes](agent-workflow.md).

## Edição de linhas com sed

Use `mikasa sed 's/antigo/novo/g' arquivo.txt` ou envie texto por pipe para `mikasa sed -n '/WARN/p'`. A expressão `/padrão/d` exclui as linhas correspondentes da saída. Com `-i` o resultado é gravado nos próprios arquivos, como em `mikasa sed -i 's/antigo/novo/' arquivo.txt`. A substituição aceita outro delimitador, `i` para ignorar maiúsculas, `g` para todas as ocorrências, `&` para o trecho completo e `\1` a `\9` para os grupos. Os padrões usam a sintaxe regex do Rust, então `-E` (ou `-r`) é aceito e não muda nada. Use `;` entre os comandos para aplicar vários a cada linha: `mikasa sed 's/a/b/; /c/d' arquivo.txt`. O comando preserva as terminações de linha e, sem `-i`, escreve na saída padrão. A execução de comandos externos fica fora desse subconjunto.

Para usar os comandos separadamente, baixe `mikasa-tools-<plataforma>` de uma [release](https://github.com/liy77/mikasa/releases) posterior à v0.26.12 ou compile com `cargo build --release --locked -p mikasa-tools`. Execute `mikasa-tools grep`, `mikasa-tools awk` ou `mikasa-tools sed` com os argumentos desejados. Copie o executável com o nome do comando em uma pasta do PATH, por exemplo `sed.exe` no Windows.

## Em um Mac com Apple silicon

`mikasa run`, `build` e `check` compilam para o próprio Mac: o objeto `macos-arm64` é ligado a `mikasa_aot_rt.c` pelo `cc`, então as ferramentas de linha de comando do Xcode precisam estar instaladas. Programas que exigem `--services` não são suportados.

## Executáveis compactados

`mikasa build --compress` grava um único arquivo com o programa inteiro, runtime incluído, compactado com xz atrás de um lançador pequeno. A primeira execução descompacta no cache do usuário (`%LOCALAPPDATA%\mikasa\run` no Windows, `~/.cache/mikasa/run` nos demais) e as seguintes usam essa cópia: o arquivo fica com cerca de um quarto do tamanho e só a primeira abertura é mais lenta. O programa enxerga a cópia do cache como o próprio caminho; `MIKASA_LAUNCHER` guarda o caminho do arquivo iniciado. Vale para programas com runtime embutido e precisa do `mikasa-unpack` ao lado do `mikasa`, ou de `MIKASA_UNPACK` apontando para ele. Ferramentas que alteram recursos do executável devem ser aplicadas ao lançador antes do build, não ao arquivo pronto.
