# @path: caminhos de arquivos

[English](../en/native-path.md) · [Referência](../native-path.md).

A biblioteca `@path` manipula caminhos UTF-8 de forma lexical, sem abrir
arquivos, resolver links simbólicos, consultar o diretório atual ou conceder
acesso ao sistema de arquivos.

```mika
import { Path } from @path
func main() {
    file = Path::join("assets", "café.png")
    println(Path::file_name(&file)) // café.png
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
| `basename(path)` / `file_name(path)` | Nome final do arquivo |
| `stem(path)` | Nome sem a última extensão |
| `extension(path)` | Última extensão sem ponto |
| `is_absolute(path)` / `is_relative(path)` | Classificação lexical do host |
| `separator()` | Separador do host |

`join_into(base,child,output)`, `normalize_into(path,output)`,
`parent_into`, `basename_into`, `stem_into`, `extension_into` escrevem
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
serve para ambos. O [Rust gerado](precise-stdlib.md), ao mapear `@path` para a biblioteca padrão Rust,
usa a API Rust: `std::path::Path` emprestado e `PathBuf` proprietário;
não é esta classe estática.

## PathBuf com valor próprio

```mika
import { PathBuf } from @path
func main() {
    p = PathBuf::from("assets")
    println(p.push("café.png") == 0)
    println(p.file_name())
    q = p.with_extension("jpg")
    println(q.file_name())
    q.close()
    p.close()
}
```

- Construtores: `new()`, `from(text)`; `valid()` indica um handle ativo;
  `status()` retorna 0 para valores ativos ou código negativo.
- Valores independentes: `clone()`, `join(child)`, `parent()`,
  `with_file_name(name)`, `with_extension(ext)`, `strip_prefix(prefix)`;
  confirme `valid()`.
- Mutação: `push(child)`, `clear()`, `set_file_name(name)`,
  `set_extension(ext)` retornam 0 ou erro negativo; `pop()` retorna
  falso sem pai ou para handle inválido. Erros não mudam o valor.
- Consultas: `to_string()`, `as_path()` (cópia de texto UTF-8, não um
  empréstimo Rust), `file_name()`, `file_stem()`, `extension()`, `normalize()`,
  `is_absolute()`, `is_relative()`, `has_root()`, `starts_with(prefix)`,
  `ends_with(suffix)`, `component_count()`, `component_at(index)`.
  Índices de componentes começam em zero. Texto vazio indica ausência/erro.
- **Recurso gerenciado:** atribuição copia o handle, criando um alias;
  use `clone()` para mutações independentes. `close()` libera e invalida
  todos os aliases. IDs não são reutilizados. Limites: 256 caminhos vivos,
  1 MiB de texto total e 32 KiB por caminho. Registro por execução no Astra,
  por processo no Rust gerado. Não representa empréstimos Rust nem
  strings de sistema arbitrárias.

As APIs ordinárias usam código lexical compartilhado no Astra e Rust gerado,
sem acesso aos arquivos. O Rust gerado usa diretamente
`std::path::{Path, PathBuf, Component, Components}` e as regras de
propriedade/empréstimo do Rust.

## Reutilização do buffer

No backend nativo, `PathBuf.write_into(output)` e `PathBuf.component_into(index, output)` escrevem no Buffer fornecido. Leia a quantidade de bytes retornada ou trate o status negativo antes de ler. Reutilize o mesmo buffer entre chamadas.
