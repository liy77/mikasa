# Cobertura da biblioteca padrão no Native AOT

[English](../en/aot-stdlib-coverage.md) · [Biblioteca padrão Rust no Rust gerado](precise-stdlib.md)

O Native AOT do Mikasa é o caminho principal de execução do Mikasa. Sua biblioteca
padrão própria e verificada permite operações de sistemas, dados e aplicações sem
gerar Rust. A tabela indica o perfil AOT de cada módulo; não garante suporte a
traits, genéricos, ponteiros ou ABI arbitrários do Rust. O Rust gerado oferece
módulos reais do Rust via Cargo como integração opcional.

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
| @any, @marker, @pin | Módulos reais no Rust gerado; apagamento arbitrário de tipos, marker traits, pinning e módulo de nomes primitivos não estão implementados como módulos nativos. |
| @backtrace, @hint | Backtraces nativos completos e intrínsecos de dica ao compilador permanecem trabalho separado; sem dicas falsas. |

Use os exemplos AOT indicados acima e escolha explicitamente o alvo e perfil.
Não substitua um build com Cargo por um teste AOT independente ou hospedado.
Para mais capacidades Rust no Rust gerado, também é possível usar um caminho Rust
normal de importação.
