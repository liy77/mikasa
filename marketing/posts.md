# Textos para divulgar o Mikasa

Use junto com a imagem `mikasa-card.png`. Os números vêm de
https://liy77.github.io/mikasa/docs/pt-br/benchmarks/ (consultado em 30/12/2026).

## Discord / WhatsApp / Telegram

🕊️ **Mikasa: escreva pouco, rode no metal.**

Uma linguagem de sintaxe enxuta que compila direto para código de máquina (Linux e Windows x86-64).

⚡ Compila **13× mais rápido que Rust** (4,02 ms contra 52,85 ms)
📦 Executável de **723 bytes** (o mesmo programa em Rust: 4,39 MiB)
🔎 `mikasa jq` **14× mais rápido que o jq** num JSON de 54 MiB
🏁 Grep compacto: menor mediana que ripgrep e Blood em **13/13 testes**
🔋 HTTP/3, QUIC, WebSocket, SQLite, Postgres, PDF, interface gráfica e mais, já incluídos

Benchmarks com dados brutos e scripts, inclusive onde a gente perde. Não confia? Testa.
👉 https://liy77.github.io/mikasa/docs/pt-br/why/

_Resultados das cargas medidas, não um ranking universal._

## X / Twitter

Mikasa: sintaxe pequena, código de máquina.
⚡ compila 13× mais rápido que Rust*
📦 binário de 723 bytes*
🔎 14× mais rápido que jq*
*cargas e máquinas no link
https://liy77.github.io/mikasa/docs/pt-br/why/

## Reddit / fórum

**Título:** Mikasa, uma linguagem com compilador nativo próprio: 4 ms para compilar e 723 bytes de binário no nosso benchmark

Mikasa é uma linguagem de sintaxe enxuta com um compilador (Astra AOT) que emite ELF e PE x86-64
diretamente, sem gerar Rust e sem linker externo nos programas autônomos. Também tem VM, JIT opcional
e um backend Rust para usar crates do Cargo.

No programa de recorrência (AMD EPYC 9V74, 12 amostras, i64 verificado):

| | Compilação | Executável |
| --- | ---: | ---: |
| Mikasa | 4,02 ms | 723 bytes |
| C23 (gcc -O3) | 36,23 ms | 15,77 KiB |
| Rust (opt-level=3) | 52,85 ms | 4,39 MiB |
| Blood (--opt 3) | 179,38 ms | 119,41 KiB |

Limites, para ninguém ser pego de surpresa: o AOT cobre um subconjunto da linguagem, os alvos são
Linux e Windows x86-64, o binário do `mikasa` completo é grande (41,83 MiB) e em HTTP/2 local a
libcurl foi mais rápida. O projeto ainda está crescendo, e feedback é bem-vindo.

Tudo em uma página: https://liy77.github.io/mikasa/docs/pt-br/why/
Repositório: https://github.com/liy77/mikasa
