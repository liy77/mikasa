# Arquitetura do repositório

[English](../en/architecture.md)

Mikasa é a linguagem. Os comandos `mikasa` e `astra` usam backends diferentes. Alterar um deles não muda automaticamente o suporte do outro.

| Área | Diretório | Responsabilidade |
| --- | --- | --- |
| CLI Mikasa | `src/main.rs` | Interpretar argumentos e encaminhar comandos. |
| Backend Rust | `src/transpiler/` | Orquestrar projetos, emitir Rust, integrar Cargo, empacotar e diagnosticar erros. |
| Front-end compartilhado | `crates/mikasa-syntax/` | Tokenização, AST, configuração do fonte, expressões em tempo de compilação e declarações de efeitos. |
| Geração de Rust | `crates/mikasa-parser/` | Converter sintaxe Mikasa em Rust para o transpilador. |
| Astra | `crates/astra-vm/` | Executar AST e bytecode, integrar Wasm e emitir código nativo. |
| Servidores de linguagem | `crates/mikasa-lsp/`, `crates/mui-lsp/` | Oferecer recursos ao editor por LSP. |
| MocidaUI | `crates/mui-syntax/`, `crates/mui-codegen/` | Analisar e converter marcação .mui. |
| Bibliotecas e exemplos | `std/`, `examples/` | Módulos Mikasa e programas executáveis. |
| Aplicativos e ferramentas | `astra-gui/`, `installer-gui/`, `editors/`, `site/` | GUI, instalador, extensões e site. |

## Organização do transpilador

- `source/`: descoberta de entradas e projetos, emissão de módulos e interoperabilidade Rust.
- `build/`: manifestos gerados, seleção de alvo e execução do Cargo.
- `packages/`: dependências, acesso ao registro e propriedades do projeto.
- `diagnostics/`: verificações, formatação, saída no terminal e progresso.
- `ui/`: adaptadores de compilação e prévia do MocidaUI, incluindo recursos web.

Os front-ends compartilham a descoberta de projetos e os padrões opcionais da CLI. Consulte a [configuração do projeto](project-cli.md).

## Onde fazer alterações

Faça mudanças de semântica comum no front-end. Teste separadamente a geração Rust e o Astra: o gerador nativo aceita um subconjunto menor. Mantenha a execução do Cargo e o tratamento dos artefatos no backend Rust; o emissor nativo do Astra não chama Cargo. A integração Rust opcional é outra via.

Coloque casos da linguagem independentes do alvo em `tests/mikasa/`, testes da CLI Rust em `tests/` na raiz, e testes de integração VM/nativo em `crates/astra-vm/tests/`. Não versione saídas de `dist/` e `target/`: projetos e binários gerados podem conter caminhos locais.

`src/transpiler/` substitui `src/cforge/`. O comando público é `mikasa`; aliases históricos e configurações de compatibilidade não representam outros compiladores. Veja [instalação](INSTALL.md) e o [guia de testes](../../tests/README.md).
