# Cobertura da biblioteca padrão no Native AOT

[English](../en/aot-stdlib-coverage.md)

O Native AOT do Mikasa é o caminho principal de execução do Mikasa. Sua biblioteca
padrão própria e verificada permite operações de sistemas, dados e aplicações sem
gerar Rust. A tabela indica o perfil AOT de cada módulo; não garante suporte a
traits, genéricos, ponteiros ou ABI arbitrários do Rust.

- **AOT independente:** o programa PE/ELF gerado executa sem interpretador
  Astra ou broker em funcionamento.
- **AOT hospedado:** código de máquina PE/ELF real chama serviços limitados
  do host. Pode exigir broker, renderer ou dispositivo explícito, sem fallback
  silencioso para VM.
- **Linguagem / pendente:** use as construções existentes ou o perfil vinculado;
  um import não suportado não é simulado.

| Nomes dos módulos | Disponibilidade AOT e escopo real |
| --- | --- |
| @path | [Caminhos lexicais e PathBuf](native-path.md) hospedados: handles possuídos independentes, mutação, cópia e componentes. Não equivale a OsStr ou Path emprestado do Rust. |
| @time | [Relógios, Duration, Instant e SystemTime](native-time.md) nativos diretos. |
| @collections, @iter, @slice | [Coleções e iteradores escalares nativos](native-collections.md); tipos limitados e funções portáteis, não iteradores arbitrários com closures. |
| @fs, @io, @env | [Filesystem](native-fs-classes.md) e [I/O nativo](native_services_io.md); @env é alias do ambiente seguro do host. I/O independente com banco de bytes usa sua [API específica](astra-native-streams.md). |
| @thread, @mpsc, @sync, @atomic | [Threads, canais, sincronização e atômicos nomeados x64](concurrency.md) nativos diretos; tipos Rust arbitrários e enum Ordering permanecem no perfil Rust. |
| @process | [Comandos e processos hospedados](native-process.md) com operações explícitas. |
| @net | [Rede nativa](native_services_net.md); serviços do host e outro subconjunto de sockets independentes. |
| @system, @os, @arch | [System](native_services_system.md), [classes por plataforma](system-platform-classes.md) e [CPU](native-cpu.md) hospedados. Trinta consultas ABI específicas de alvo executam chamadas reais do host, não syscalls arbitrárias. |
| @mem, @ptr, @alloc | [Layout e vetores lógicos de bytes verificados](native-memory.md) independentes; não expõem endereços de máquina nem alocadores globais. |
| @rc, @cell, @borrow | [Ownership i64 gerenciado e empréstimos verificados](native-shared-int.md) hospedados; não equivalem a Rc genérico e lifetimes arbitrários do Rust. |
| @cmp, @num, @convert | [Operações escalares portáteis verificadas](stdlib-numeric.md). |
| @hash, @str, @string, @char, @ascii | [Texto portátil e checksums](portable-text.md): validação de bytes e escalares Unicode, parsing e checksums não criptográficos. |
| @array, @vec, @option, @result, @default, @ops | [Auxiliares de valores e contêineres portáteis](portable-std.md); tipos escalares e vetores suportados, sem genéricos Rust irrestritos. |
| @task, @future | [Operações Task/Promise hospedadas](native_services_tasks.md); sem Future, executores ou Pin arbitrários do Rust. |
| @fmt, @primitive, @error, @panic | [Formatação escalar portátil para bytes UTF-8, limites/classificação, códigos de erro e término fatal verificado](portable-std.md). Sem traits genéricos de formatação/erro nem unwind do Rust. |

Use os exemplos AOT indicados acima e escolha explicitamente o alvo e perfil.
Não substitua um build com Cargo por um teste AOT independente ou hospedado.

## Bibliotecas clássicas de texto, arquivos e utilitários

Estes imports nomeados são compilados no executável independente em Linux e Windows x86-64. O compilador inclui só as funções usadas. As checagens de efeito de `#[needs(...)]` e `Pure` continuam valendo, e um lock de fontes nativas recusa essas bibliotecas.

| Módulo | Funções independentes e limites |
| --- | --- |
| @std | `trim`, `split`, `split_words`, `join`, `to_int`. |
| @url | `encode`, `encode_component`, `decode`, `query2`, `join`, conforme `std/url.mika`. A VM segue as mesmas regras. |
| @crypto | `base64_encode`, `base64_decode`, `hex_encode`, `hex_decode` quando o import cita só essas funções. Entrada inválida devolve texto vazio. Hashes e HMAC continuam exigindo os serviços do host. |
| @fs | `read`, `read_lines`, `write`, `append`, `exists`, `is_file`, `is_dir`, `mkdir`, `remove_file`, `remove_dir`, `copy`, `rename`, `size`, `list`. `read` aceita arquivos UTF-8 de até 16 MiB e encerra o programa com arquivos maiores ou links. Uma listagem comporta até 4.096 entradas. |
| @json | `get`, `get_int`, `get_bool`, `has`, `len`, `minify`, `json_compact`, `json_raw` para documentos de até 256 KiB. A saída compacta ordena as chaves e mantém a grafia dos números. |
| @grep, @awk, @jq, @fd, @du | As funções dos [módulos utilitários](astra-utilities.md), com os limites de JSON e de listagem acima. |

`Vec<str>` aceita literais, índice, `for`, `push`, `pop().unwrap()`, `clear`, `truncate`, `len`, `is_empty`, `join`, `sorted`, `reversed`, `take`, `skip`, igualdade e impressão. Texto aceita `trim`, `trim_start`, `trim_end`, `to_lowercase`, `to_uppercase`, `contains`, `starts_with`, `ends_with`, `find`, `replace`, `slice`, `char_at`, `split`, `lines` e `chars`; `int` e `bool` aceitam `to_string()`. O `for` percorre os elementos presentes no início do laço. Métodos não recebem nem devolvem `Vec<str>`; use uma função. Outros usos de `Vec<str>` são recusados na compilação. Um caminho com byte NUL é tratado como inválido. O texto criado em execução divide um orçamento de 16 MiB por processo. JSON inválido, seletores inválidos e entradas ilegíveis em `@fd` ou `@du` imprimem o motivo e encerram o programa.

Veja também [classes genéricas](mikasa-generics.md), [parâmetros Result](astra-result.md) e [argumentos de linha de comando no Windows](astra-native-streams.md).

## Cobertura dos exemplos

[aot_coverage.py](../../scripts/benchmarks/aot_coverage.py) roda `mikasa build` em cada `examples/**/*.mika` que declara `func main`, sem executá-lo, e agrupa as recusas.

```sh
python3 scripts/benchmarks/aot_coverage.py --mikasa target/release/mikasa --output coverage.json
```

No Windows x86-64, a revisão `4fad3236` compilava 238 de 269 exemplos e recusava 31. Com o suporte descrito acima, 252 compilam e 17 são recusados ([antes](../benchmarks/native-aot-coverage-before-2026-12-30.json), [depois](../benchmarks/native-aot-coverage-2026-12-30.json)). Essa contagem deixou de fora seis exemplos cujo `main` declara tipo de retorno. Com eles, 256 de 275 compilam e 19 são recusados ([recibo](../benchmarks/native-aot-coverage-typed-main-2026-12-30.json)). Um build bem-sucedido inclui programas que precisam de serviços do host na execução. Os [testes](../../crates/astra-vm/tests/native_aot_coverage.rs) executam os exemplos recém-suportados.

## Recusas intencionais

Estes exemplos continuam recusados pelo `mikasa build` comum. Use o caminho indicado para cada um.

| Exemplos | Motivo | Caminho |
| --- | --- | --- |
| `cli-reference/guarded.mika`, `mikasa/guarded-http.mika`, `mikasa/stdlib-http-guarded.mika` | `@http_guarded` exige uma origem autorizada na execução. | `mikasa aot-guarded --allow-http-origin ORIGEM ARQUIVO` ou [outro lançador protegido](astra-guarded-http.md). |
| `mikasa/ml-kem-768.mika`, `ml-kem-768-jit.mika`, `ml-kem-768-hosted-aot.mika` | As chaves de `@pqc` ficam em um host. | `--backend vm` ou `--backend rust`; `astra jit-pqc` e `astra native-hosted-pqc` com `--allow-ml-kem768` para os exemplos fechados. |
| `native/rust-imports/*.mika`, `cli-reference/rust-main.mika`, `mikasa/rust-interop*/` | O build nunca compila Rust sem consentimento. | `mikasa rust bind CAMINHO --trust`, conforme [pacotes nativos](native-packages.md). |
| `native/cargo-libm/main.mika` | O adaptador `@cargo` precisa ser instalado antes. | `mikasa cargo bind @cargo/libm ... --trust`. |
| `mikasa/atomic-sync.mika` | Tipos de concorrência do Rust, como `AtomicInt` e `Ordering`. | `--backend rust` ou as [funções nativas nomeadas](concurrency.md). |
| `mikasa/async.mika`, `mikasa/async_tokio_concurrent.mika`, `mikasa/async_tokio_tasks.mika` | `async`, blocos `spawn` e `join!` no estilo Tokio, fora do subconjunto portátil. | `--backend rust` ou o [subconjunto portátil de `@async`](native_services_tasks.md), como em `native/task_await_syntax.mika`. |
| `native/managed.mika` | Demonstra referências compartilhadas e valores dinâmicos do backend gerenciado. | `mikasa run --backend managed ARQUIVO`. |
