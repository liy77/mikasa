# @path: caminhos de arquivos

[English](../en/native-path.md) · [Referência](../native-path.md).

A biblioteca `@path` manipula caminhos UTF-8 de forma lexical, sem abrir
arquivos, resolver links simbólicos, consultar o diretório atual ou conceder
acesso ao sistema de arquivos.

```mika
import { Path } from @path
func main() {
    file = Path::join("assets", "café.png")
    println(Path::fileName(&file)) // café.png
    println(Path::extension(&file)) // png
}
```

O serviço Astra usa a sintaxe de caminhos do sistema hospedeiro: Windows
(unidades, UNC e separadores) ou Linux/macOS (POSIX). Usa o gateway de
serviços nativos, não AOT independente nem fallback à VM.

| Método estático | Operação |
| --- | --- |
| `join(base, child)` | Junta caminhos; filho absoluto substitui a base |
| `normalize(path)` | Remove separadores redundantes e pontos internos; **preserva `..`** |
| `parent(path)` | Diretório pai, vazio se inexistente |
| `basename(path)` / `fileName(path)` | Nome final do arquivo |
| `stem(path)` | Nome sem a última extensão |
| `extension(path)` | Última extensão sem ponto |
| `isAbsolute(path)` / `isRelative(path)` | Classificação lexical do host |
| `separator()` | Separador do host |

`joinInto(base,child,output)`, `normalizeInto(path,output)`,
`parentInto`, `basenameInto`, `stemInto`, `extensionInto` escrevem
em um `Buffer` do chamador e retornam número de bytes ou erro.
Entradas e saídas limitadas a 32.768 bytes UTF-8. Erros: -1 argumento
inválido ou NUL; -6 capacidade insuficiente; -9 limite; -10 UTF-8 inválido.
O buffer permanece inalterado em erro. Métodos de texto retornam vazio em
erro ou componente inexistente; predicados retornam falso para entrada
inválida. Importações nomeadas `path_join`, `path_normalize`,
`path_parent`, `path_basename`, `path_stem`, `path_extension`,
`path_is_absolute`, `path_is_relative`, `path_separator` são equivalentes.

**Não é uma verificação de segurança de diretório.** Considere caminhos
absolutos, unidades relativas, UNC/dispositivos e links simbólicos antes
de qualquer operação real. Use `@fs` para E/S; normalizar não cria sandbox.

[Exemplo executável](../../examples/native/path_example.mika).
`astra run`, `astra run --owned`, `astra jit` (opcional) e
`astra native-services` usam o mesmo gateway.

## Perfis com Rust

O backend Rust gerado, via `mikasa run --backend rust`, compartilha a mesma implementação
lexical para métodos de texto e predicados. Os métodos Into com Buffer/banco
existem apenas no Astra. O [exemplo sem Buffer](../../examples/native/path_text_example.mika)
serve para ambos. O [Precise](precise-stdlib.md), ao mapear `@path` para a biblioteca padrão Rust,
usa a API Rust: `std::path::Path` emprestado e `PathBuf` proprietário;
não é esta classe estática.
