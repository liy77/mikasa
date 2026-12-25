# Importações da biblioteca padrão Rust no Precise Mikasa

[English](../en/precise-stdlib.md)

Um projeto com `syntax = "precise"` utiliza o compilador Rust e o Cargo.
Importações nomeadas nesse dialeto são caminhos `use` reais do Rust, não
reimplementações das bibliotecas. O compilador Rust resolve os nomes públicos,
generics, lifetimes, configuração do alvo e disponibilidade estável/instável.

```mikasa
import { File } from @fs
import { Path, PathBuf } from @path
import { HashMap } from @collections
import { Arc, Mutex } from @sync
import { AtomicU64, Ordering, fence } from @atomic
import { Duration } from @time
import { c_void, c_long as CLong } from @c
```

Importações nomeadas permitem aliases e listas com múltiplas linhas.
O compilador Rust rejeita nomes inexistentes ou privados. Para outros
caminhos, importações aninhadas ou glob, use a sintaxe `use` do Rust.

| Nomes Mikasa | Módulos Rust |
| --- | --- |
| @c, @ffi | std::ffi |
| @atomic, @mpsc, @sync | std::sync::atomic, std::sync::mpsc, std::sync |
| @path, @time, @collections, @fs, @io, @thread, @process, @env | módulos std correspondentes |
| @fmt, @mem, @ptr, @cmp, @net, @os, @rc, @cell | módulos std correspondentes |
| @hash, @iter, @str, @string, @borrow, @ops, @any, @num | módulos std correspondentes |
| @error, @char, @slice, @vec, @convert, @marker, @panic, @array | módulos std correspondentes |
| @alloc, @arch, @ascii, @backtrace, @default, @future, @hint | módulos std correspondentes |
| @option, @pin, @primitive, @result, @task | módulos std correspondentes |

`@uikit` é um mapeamento separado para o host vinculado: Precise oferece
`desktop_glass` e `SignalBridge` de `mui_runtime::native`. O Cargo precisa
de uma dependência Mocida `mui-runtime` compatível. Esses símbolos não
são simulados pelo processo de renderização do Astra.

Os perfis Mikasa comuns (VM, Native AOT independente, AOT com serviços e
Rust gerado) têm suas APIs nativas documentadas separadamente. Por exemplo,
`@path` no Astra usa operações lexicais verificadas, em vez do `Path`
emprestado do Rust, e o broker `@c` aceita apenas suas assinaturas
escalares homogêneas documentadas. Os mapeamentos Precise não adicionam
capacidades ao AOT independente nem prometem APIs idênticas entre perfis.

[Cobertura da biblioteca padrão no AOT](aot-stdlib-coverage.md).
