# Instalação do Mikasa

[English](../en/INSTALL.md)

O SDK inclui o transpilador Rust e CLI de projetos (`mikasa`), a VM e o compilador nativo (`astra`) e o servidor de linguagem (`mikasa-lsp`). A extensão principal é `.mika`. Não é necessário instalar Python.

## Instalar uma versão publicada

Baixe em [GitHub Releases](https://github.com/liy77/mikasa/releases) o binário para seu sistema operacional e CPU. Renomeie, por exemplo, `mikasa-linux-x86_64` para `mikasa`, ou `mikasa-windows-x86_64.exe` para `mikasa.exe`. Faça o mesmo com Astra e o servidor de linguagem, se precisar deles.

No Linux ou macOS, coloque os binários no `PATH` e dê permissão de execução (`chmod +x mikasa astra mikasa-lsp` se baixou os três). No Windows, coloque os executáveis em uma pasta do `PATH` do usuário e abra um novo terminal.

O backend Rust e a compilação do SDK exigem Rust e Cargo. Astra executa programas Mikasa puros compatíveis e compila seu subconjunto nativo sem essas ferramentas. A interoperabilidade opcional com Rust pode exigir Cargo ou rustc.

## Compilar a partir do código-fonte

Instale Rust com [rustup](https://rustup.rs/) e use a versão da ferramenta fixada no repositório:

```sh
git clone --recurse-submodules https://github.com/liy77/mikasa.git
cd mikasa

# If you cloned earlier without --recurse-submodules:
git submodule update --init --recursive

cargo build --locked --release -p mikasa -p astra-vm -p mikasa-lsp
```

Os binários ficam em `target/release/` (com extensão `.exe` no Windows). Execute-os ali ou instale-os na pasta de binários do Cargo:

```sh
cargo install --locked --path . --bin mikasa
cargo install --locked --path crates/astra-vm --bin astra
cargo install --locked --path crates/mikasa-lsp --bin mikasa-lsp
```

## Verificar e executar

```sh
mikasa --version
mikasa --help
astra --help
mikasa run examples/mikasa/loops.mika
astra run examples/mikasa/loops.mika
```

Os backends Rust e nativo aceitam subconjuntos diferentes. Consulte [ferramentas Astra](astra-dev-tools.md) sobre watch, test e comptime, e o [guia MUI](mui.md) para dependências do MocidaUI.

## Solução de problemas

- **Comando não encontrado:** inclua a pasta do binário no PATH e abra outro terminal. No PowerShell, confira com `Get-Command mikasa -All`.
- **Falta lson-src/Cargo.toml:** na cópia local, execute `git submodule update --init --recursive`.
- **Ferramentas Rust ausentes:** verifique `rustc --version` e `cargo --version`.
- **Desinstalação:** remova os binários copiados manualmente. Para os pacotes instalados via Cargo, use `cargo uninstall mikasa astra-vm mikasa-lsp` selecionando os nomes instalados.
