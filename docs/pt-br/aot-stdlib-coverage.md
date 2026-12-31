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
- **AOT dinâmico:** programas que o compilador estático não compila viram código
  x86-64 que compartilha o runtime da VM. Veja [código nativo dinâmico](#código-nativo-dinâmico).
- **Linguagem / pendente:** use as construções existentes ou o perfil vinculado;
  um import não suportado não é simulado.

| Nomes dos módulos | Disponibilidade AOT e escopo real |
| --- | --- |
| @path | [Caminhos lexicais e PathBuf](native-path.md) hospedados: handles possuídos independentes, mutação, cópia e componentes. Não equivale a OsStr ou Path emprestado do Rust. |
| @time | [Relógios, Duration, Instant e SystemTime](native-time.md) nativos diretos. |
| @collections, @iter, @slice | [Coleções e iteradores escalares nativos](native-collections.md); tipos limitados e funções portáteis, não iteradores arbitrários com closures. |
| @fs, @io, @env | [Filesystem](native-fs-classes.md) e [I/O nativo](native_services_io.md); @env é alias do ambiente seguro do host. I/O independente com banco de bytes usa sua [API específica](astra-native-streams.md). |
| @thread, @mpsc, @sync, @atomic | [Threads, canais, sincronização e atômicos nomeados x64](concurrency.md) nativos diretos, além do subconjunto tipado de `int` [abaixo](#async-sincronização-tipada-e-closures). |
| @process | [Comandos e processos hospedados](native-process.md) com operações explícitas. |
| @net | [Rede nativa](native_services_net.md); serviços do host e outro subconjunto de sockets independentes. |
| @system, @os, @arch | [System](native_services_system.md), [classes por plataforma](system-platform-classes.md) e [CPU](native-cpu.md) hospedados. Trinta consultas ABI específicas de alvo executam chamadas reais do host, não syscalls arbitrárias. |
| @mem, @ptr, @alloc | [Layout e vetores lógicos de bytes verificados](native-memory.md) independentes; não expõem endereços de máquina nem alocadores globais. |
| @rc, @cell, @borrow | [Ownership i64 gerenciado e empréstimos verificados](native-shared-int.md) hospedados; não equivalem a Rc genérico e lifetimes arbitrários do Rust. |
| @cmp, @num, @convert | [Operações escalares portáteis verificadas](stdlib-numeric.md). |
| @hash, @str, @string, @char, @ascii | [Texto portátil e checksums](portable-text.md): validação de bytes e escalares Unicode, parsing e checksums não criptográficos. |
| @array, @vec, @option, @result, @default, @ops | [Auxiliares de valores e contêineres portáteis](portable-std.md); tipos escalares e vetores suportados, sem genéricos Rust irrestritos. |
| @task, @future | [Operações Task/Promise hospedadas](native_services_tasks.md) e [async independente](#async-sincronização-tipada-e-closures); sem Future, executores ou Pin arbitrários do Rust. |
| @fmt, @primitive, @error, @panic | [Formatação escalar portátil para bytes UTF-8, limites/classificação, códigos de erro e término fatal verificado](portable-std.md). Sem traits genéricos de formatação/erro nem unwind do Rust. |

Use os exemplos AOT indicados acima e escolha explicitamente o alvo e perfil.
Não substitua um build com Cargo por um teste AOT independente ou hospedado.

## Bibliotecas clássicas de texto, arquivos e utilitários

Estes imports nomeados são compilados no executável independente em Linux e Windows x86-64. O compilador inclui só as funções usadas. As checagens de efeito de `#[needs(...)]` e `Pure` continuam valendo, e um lock de fontes nativas recusa essas bibliotecas.

| Módulo | Funções independentes e limites |
| --- | --- |
| @std | Todas as funções de `std/cstd.mika`, por imports nomeados ou `import * from @std`: `trim`, `split`, `split_words`, `split_once`, `strip_prefix`, `strip_suffix`, `join`, `to_int`, `to_float`, `exists`, `is_file`, `is_dir`, `read_file`, `write_file`, `append_file`, `list_dir`, `env`, `args`, `now_ms`, `sleep_ms`, `exit`, `die`, `panic_if`, `readln`, `input`, `read_int`, `read_float`, `rand_int`, `which`, `run`, `proc_spawn`, `proc_write_line`, `proc_try_stdout`, `proc_try_stderr`, `proc_alive`, `proc_kill`. `read_file` e `write_file` encerram o programa quando o caminho não pode ser lido ou escrito. `list_dir` devolve os caminhos completos das entradas. `which` procura em `PATH` e, no Windows, em `PATHEXT`, e devolve `""` quando não há correspondência. Até 64 processos `proc_*` ficam abertos. Junto do gateway de serviços nativo, são recusadas as funções que precisam da linha de comando, do ambiente, da entrada padrão, de aleatoriedade, de processos, de `read_file` ou de `exit`. |
| @url | `encode`, `encode_component`, `decode`, `query2`, `join`, conforme `std/url.mika`. A VM segue as mesmas regras. |
| @crypto | `base64_encode`, `base64_decode`, `hex_encode`, `hex_decode` quando o import cita só essas funções. Entrada inválida devolve texto vazio. Hashes e HMAC continuam exigindo os serviços do host. |
| @fs | `read`, `read_lines`, `write`, `append`, `exists`, `is_file`, `is_dir`, `mkdir`, `remove_file`, `remove_dir`, `copy`, `rename`, `size`, `list`. `read` aceita arquivos UTF-8 de até 16 MiB e encerra o programa com arquivos maiores ou links. Uma listagem comporta até 4.096 entradas. |
| @json | `get`, `get_int`, `get_bool`, `has`, `len`, `minify`, `json_compact`, `json_raw` para documentos de até 256 KiB. A saída compacta ordena as chaves e mantém a grafia dos números. |
| @grep, @awk, @jq, @fd, @du | As funções dos [módulos utilitários](astra-utilities.md), com os limites de JSON e de listagem acima. |

O `for` percorre os elementos presentes no início do laço. Um caminho com byte NUL é tratado como inválido. O texto criado em execução divide um orçamento de 16 MiB por processo. JSON inválido, seletores inválidos e entradas ilegíveis em `@fd` ou `@du` imprimem o motivo e encerram o programa.

Veja também [classes genéricas](mikasa-generics.md), [parâmetros Result](astra-result.md) e [argumentos de linha de comando no Windows](astra-native-streams.md).

## Valores e métodos embutidos

Quando os caminhos estabelecidos recusam um programa, o compilador tenta de novo e dá forma estática aos valores da VM. Programas aceitos antes mantêm exatamente a mesma saída. As verificações de `#[needs(...)]` continuam valendo, um programa recusado pelo verificador de posse por uso após movimentação, empréstimo conflitante ou alteração de vetor imutável continua recusado (um laço `for` não move o vetor), e o lock de fontes nativo não cobre essas formas.

| Forma | Alcance no AOT nativo |
| --- | --- |
| Vetores | Elementos `int`, `bool`, `float`, `str`, tuplas, registros, enums, `Option`, `Result` e outros vetores, com índice, fatias, `for`, igualdade e impressão. Métodos: `len`, `count`, `is_empty`, `push`, `pop`, `first`, `last`, `clear`, `truncate`, `clone`, `iter`, `into_iter`, `copied`, `cloned`, `collect`, `next`, `rev`, `reversed`, `take`, `skip`, `sorted`, `sum`, `join`, `to_string`, `map`, `filter`, `for_each`, `any`, `all`, `find`, `reduce`, `map_put`, `map_get_or`, `map_has`. `sum` aceita números, e os métodos `map_*` aceitam pares de `int` ou `bool`. |
| Texto e números | `len`, `count`, `is_empty`, `trim`, `trim_start`, `trim_end`, `to_lowercase`, `to_uppercase`, `contains`, `starts_with`, `ends_with`, `find`, `replace`, `slice`, `char_at`, `split`, `lines`, `chars`, `parse`, `clone`. `len` e `count` contam escalares Unicode. `parse` lê um `int`, ou um `float` quando o contexto ou um literal pede. `int` tem `abs` e `to_float`; todo valor tem `to_string`. |
| `Option` e `Result` | Qualquer conteúdo, inclusive vetores e texto montado em execução: `is_some`, `is_none`, `is_ok`, `is_err`, `unwrap`, `expect`, `unwrap_or`, `unwrap_or_else`, `unwrap_or_default`, `ok`, `map`, `and_then`. Também `??`, `?`, `?.`, `if let`, `while let` e `guard let`. |
| `match` | Literais, intervalos, alternativas, guardas, ligações e padrões aninhados de tuplas, enums, `Option` e `Result`. |
| Tuplas, registros, enums | Tuplas e enums como valores, vetores e `Option` como campos, desestruturação, impressão e igualdade. |
| Métodos | Implementações inerentes e de traits e classes, inclusive métodos que alteram o receptor ou recebem e devolvem vetores. |
| Closures | Expandidas onde um adaptador ou uma chamada direta as usa. Uma função nomeada pode ocupar o lugar delas. |
| Inferência | Parâmetros, resultados e vetores vazios sem tipo declarado. |
| Caminhos `std::` | `std::fs::read_to_string`, `std::fs::write`, `std::env::var`, `std::env::args`, `std::path::Path::new`, `std::time::SystemTime::now`, `std::time::UNIX_EPOCH`, `std::time::Duration::from_millis`, `std::thread::sleep`, `std::process::exit`, `std::io::stdin().read_line`, `std::io::Write::flush`. |

Estas formas continuam recusadas na compilação: parâmetros `&mut` de números, empréstimos locais, `f32`, atribuição a ligações imutáveis e combinações com contratos, invariantes, `unsafe`, tipos de efeito ou `Drop`. Um `parse` sem tipo de um texto conhecido só em execução lê um `int`; escreva `parse::<f64>()` para um `float`. Os [testes](../../crates/astra-vm/tests/native_values_cli.rs) comparam essas formas com a VM.

## Async, sincronização tipada e closures

Quando os caminhos estabelecidos recusam um programa em x86-64, o compilador tenta de novo com as formas abaixo. Programas aceitos antes mantêm exatamente a mesma saída. O lock de fontes nativo e `#[needs(...)]` não cobrem essas formas.

| Forma | Alcance no AOT nativo |
| --- | --- |
| `async func`, `await`, `.await` | Funções de topo que retornam `int`, `bool`, `str` ou nada. Esperar uma chamada a executa no mesmo lugar. |
| `spawn`, `join!`, `timeout`, `select!`, `sleep`, `yield_now`, `tokio::sync::Barrier` | Cada future concorrente roda em sua própria thread do sistema, até 64 ao mesmo tempo, com até 8 entradas `int`, `bool` ou `str`. Uma future que perde a disputa ou estoura o prazo para no próximo ponto de espera, e quem chamou aguarda essa parada. `select!` escolhe o primeiro ramo pronto na ordem do código. `timeout` informa `Err("deadline has elapsed")`. |
| `async` junto de `@async` | `Task::hash` também aceita texto, `wait_async(ms)` espera como `wait(ms)`, e um bloco em `spawn` pode dormir e depois resolver ou rejeitar uma promise. |
| `AtomicInt`, `AtomicI64`, `AtomicBool`, `Ordering` | `load`, `store`, `swap`, `fetch_add`, `fetch_sub`, `fetch_min`, `fetch_max` e `compare_exchange`. Ordenações inválidas são recusadas; toda ordenação válida roda como sequencialmente consistente. |
| `Arc`, `Mutex<int>`, `RwLock<int>`, `OnceLock<int>`, `channel()`, `spawn_with` | Guards são liberados no fim do bloco. Um canal guarda 64 mensagens e depois bloqueia quem envia. Os objetos vivem até o fim do processo, em cerca de 12.000 células compartilhadas. |
| `.map(\|x\| ...)`, `.filter(\|x\| ...)` | Vetores de `int`, `bool` ou `str` com uma closure de uma expressão. |
| `json { "key": value }` | Objeto plano e imutável de `int`, `bool` e `str`, lido com chaves literais. Em um programa com esse literal, `shared = c` compartilha a instância de classe `c`. |

Outros usos são recusados na compilação. Threads nativas não podem ser combinadas com arquivos, streams ou serviços do host no mesmo programa.

## Código nativo dinâmico

`mikasa run` e `mikasa build` tentam primeiro o compilador estático. Quando ele não consegue compilar um programa, um segundo compilador nativo traduz cada comando e expressão para código de máquina x86-64. O fluxo de controle, a aritmética inteira e as condições rodam direto nesse código. As demais operações chamam as mesmas funções de runtime que a VM usa, então resultados e erros de execução são iguais aos da VM. Contratos e invariantes continuam avaliados por esse runtime. Esse caminho funciona no Windows e no Linux x86-64, só para o sistema do computador atual.

| Comando | Comportamento |
| --- | --- |
| `mikasa run ARQUIVO`, `mikasa build ARQUIVO` | Primeiro o compilador estático, depois o dinâmico. |
| `--dynamic` | Só o compilador dinâmico. Aceita o que a VM aceita, inclusive `unsafe`, `@pqc` (só em `run`) e imports Rust compilados para WebAssembly. |
| `--strict` ou `MIKASA_STRICT=1` | Só o compilador estático. |
| `mikasa build --services ARQUIVO` | Um único executável que leva o host dos serviços. Um programa aceito pelo compilador estático mantém o código estático. |

O modo padrão continua recusando erros antes de o programa começar: nomes e funções desconhecidos, quantidade errada de argumentos, tipos escalares incompatíveis, atribuição a variáveis imutáveis, funções duplicadas, campos de registro desconhecidos ou ausentes, variantes de enum desconhecidas, erros de posse e empréstimo, `break` fora de laço e programas sem ponto de entrada. Funções `Pure` e código `unsafe` também continuam recusados nesse modo, porque só o verificador estático prova `Pure`. Imports Rust, `@pqc` e `@http_guarded` mantêm as [autorizações explícitas](#programas-que-exigem-autorização-explícita). `mikasa check`, `--locked`, `--wsl`, as opções de autorização e builds para outro sistema usam só o compilador estático. Defina `MIKASA_DEBUG_VALUES=1` para ver qual caminho foi escolhido e por quê.

Sem `--services`, o código dinâmico pode usar o que o código nativo independente faz sozinho, como as funções clássicas de `@std` e `@fs`, e chamadas de biblioteca que calculam em memória. `--no-services` desliga também essas chamadas. Acesso à rede, inclusive `@http_legacy` e `@net_legacy`, e os demais serviços do host exigem `--services`.

Um executável gerado assim contém o runtime do Mikasa, copiado de `mikasa-rt` ao lado de `mikasa` quando ele existe, e tem aproximadamente o tamanho desse runtime. No Windows, o código fica em uma seção `.mika` executável e somente leitura. Os dados do programa vêm depois da última seção, e um resumo SHA-256 detecta corrupção. Os [testes](../../tests/dynamic_native_cli.rs) cobrem os dois modos.

## Executáveis do Windows

Os executáveis do compilador estático são imagens PE32+ com o cabeçalho `MZ` e o stub do MS-DOS, uma tabela de desenrolamento de pilha para depuradores, informações de versão, um manifesto de aplicativo e uma soma de verificação válida. `mikasa build --gui` marca o executável como aplicativo do Windows que não abre console.

## Cobertura dos exemplos

[aot_coverage.py](../../scripts/benchmarks/aot_coverage.py) roda `mikasa build` em cada `examples/**/*.mika` que declara `func main`, sem executá-lo, e agrupa as recusas. Ele define `MIKASA_STRICT=1` para medir o compilador estático; `--allow-dynamic` mede o modo padrão.

```sh
python3 scripts/benchmarks/aot_coverage.py --mikasa target/release/mikasa --output coverage.json
python3 scripts/benchmarks/aot_coverage.py --mikasa target/release/mikasa --authorize --output granted.json
```

No Windows x86-64, a revisão `4fad3236` compilava 238 de 269 exemplos e recusava 31. Com o suporte descrito acima, 252 compilam e 17 são recusados ([antes](../benchmarks/native-aot-coverage-before-2026-12-30.json), [depois](../benchmarks/native-aot-coverage-2026-12-30.json)). Essa contagem deixou de fora seis exemplos cujo `main` declara tipo de retorno. Com eles, 256 de 275 compilam e 19 são recusados ([recibo](../benchmarks/native-aot-coverage-typed-main-2026-12-30.json)). Com async, sincronização tipada e closures, 261 de 275 compilam sem autorização, e todos os 275 compilam com `--authorize` ([recibo](../benchmarks/native-aot-coverage-granted-2026-12-30.json)). Um build bem-sucedido inclui programas que precisam de serviços do host na execução. Os [testes](../../crates/astra-vm/tests/native_aot_coverage.rs) executam os exemplos recém-suportados.

## Programas que exigem autorização explícita

Estes exemplos continuam recusados pelo `mikasa build` e pelo `mikasa run` comuns. Só uma opção na linha de comando concede acesso; fontes e arquivos de projeto não podem. `aot_coverage.py --authorize` tenta de novo os exemplos recusados com a opção correspondente, prepara adaptadores Rust em uma cópia temporária e registra quais exemplos precisaram de autorização.

| Exemplos | Motivo | Autorização |
| --- | --- | --- |
| `cli-reference/guarded.mika`, `mikasa/guarded-http.mika`, `mikasa/stdlib-http-guarded.mika` | `@http_guarded` exige uma origem autorizada na execução. | `mikasa run --allow-http-origin ORIGEM ARQUIVO`; `mikasa build --guarded-http ARQUIVO`. Veja [HTTP protegido](astra-guarded-http.md). |
| `mikasa/ml-kem-768.mika`, `ml-kem-768-jit.mika`, `ml-kem-768-hosted-aot.mika` | As chaves de `@pqc` ficam em um host. | `mikasa run --allow-ml-kem768 ARQUIVO` ou `mikasa build --allow-ml-kem768 ARQUIVO`. Veja [PQC hospedado](astra-hosted-native-pqc.md). |
| `native/rust-imports/*.mika`, `cli-reference/rust-main.mika`, `mikasa/rust-interop*/` | O build nunca compila Rust sem consentimento. | `mikasa run --trust ARQUIVO` ou `mikasa build --trust ARQUIVO`, conforme [pacotes nativos](native-packages.md). |
| `native/cargo-libm/main.mika` | O adaptador `@cargo` precisa ser instalado antes. | `mikasa run --trust ARQUIVO`, que instala `adapter/Cargo.toml` com `exports.json`. |

Os quatro caminhos geram AOT hospedado. A imagem gravada por `build` depende do lançador, então use `mikasa run` com a mesma opção para executá-la. Os [testes de autorização](../../tests/native_grants_cli.rs) executam esses caminhos.
