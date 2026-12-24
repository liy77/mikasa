# `kv`: armazenamento local chave/valor

[English](../en/mikasa-kv.md)

O módulo `kv` é um banco embarcado persistente de chaves e valores UTF-8.
Ele usa a mesma implementação na VM Astra e no Rust gerado pelo transpilador,
sem bibliotecas externas de banco, subprocessos, shell ou código `unsafe`
próprio. Não é SQLite, não implementa SQL e não é um servidor. O backend
nativo freestanding e o JIT de Mikasa ainda não oferecem essa API de disco.

```mika
import { get, put, put_many, compare_exchange, delete } from @kv

func main() {
    put("app.kv", "theme", "dark").unwrap()
    println(get("app.kv", "theme").unwrap().unwrap())
    println(compare_exchange("app.kv", "theme", "dark", "light").unwrap())
    put_many("app.kv", [("lang".to_string(), "pt-BR".to_string()),
                        ("region".to_string(), "BR".to_string())]).unwrap()
    println(delete("app.kv", "region").unwrap().unwrap())
}
```

| API | Retorno |
| --- | --- |
| `get(path, key)` | `Result<Option<String>, String>`; `None` se não existe |
| `put(path, key, value)` | `Result<Option<String>, String>`; valor anterior |
| `delete(path, key)` | `Result<Option<String>, String>`; valor removido |
| `compare_exchange(path, key, expected, value)` | `Result<bool, String>`; altera atomicamente se o valor atual existe e coincide |
| `put_many(path, entries)` | `Result<(), String>`; grava todas as tuplas `(String, String)` em um único snapshot; a última tupla de uma chave vence |

A pasta pai deve existir. O arquivo do banco é criado na primeira gravação.
Uma consulta a um banco ausente retorna `None`; ela pode criar o arquivo
de lock. As operações precisam de `fs` em funções com `#[needs(...)]`.
No modo de testes com sistema de arquivos virtual, chamadas a `kv` são
rejeitadas em vez de acessarem silenciosamente o disco do host.

## Integridade, concorrência e limites

- Um lock consultivo persistente junto ao banco (`app.kv.mikasa-kv.lock`)
  coordena leitores e escritores que usam a biblioteca. O lock é liberado
  quando o processo ou o descritor fecha. Não apague nem substitua o arquivo
  de lock durante o uso. Use um único caminho por banco, sem aliases por
  hard links, em uma pasta confiável e num sistema de arquivos local que
  suporte locks e substituição atômica. Não misture com gravadores externos.
- Uma gravação escreve um snapshot em um arquivo novo na mesma pasta, faz
  `sync_all` e só depois substitui o arquivo do banco com `rename`. Em Unix,
  sincroniza também a pasta. Uma interrupção antes da troca deixa a versão
  anterior e pode deixar um temporário órfão, que nunca é lido como banco.
  Uma falha na sincronização da pasta pode ser reportada mesmo após a troca:
  nesse caso, a versão visível pode ser a nova. A durabilidade após perda de
  energia depende do sistema de arquivos e do dispositivo.
- O formato binário tem versão e checksum para erros acidentais, não para
  autenticar dados. Um arquivo malformado não é tratado como vazio nem
  sobrescrito. Sem criptografia, backup, compactação incremental ou migração
  de formato automática.
- Limites: 16 MiB de snapshot, 100 mil chaves, 4 KiB por chave (não vazia),
  1 MiB por valor, 16 MiB de dados em uma operação em lote. Cada operação
  lê o snapshot; cada alteração o regrava. Use `put_many` para cargas
  pequenas com várias chaves. O Rust gerado requer Rust 1.89 ou posterior
  para os locks de arquivos da biblioteca padrão. Validação desta entrega:
  Linux x86-64.

## Medição local

```sh
cargo run --locked --release -p astra-vm --example kv_bench
```

Em Linux com armazenamento overlay, 256 valores de 256 bytes e sete amostras
após aquecimento: **244,92 ms** de mediana com 256 `put` separados
(intervalo 229,25–323,11 ms) e **1,32 ms** com um `put_many`
(intervalo 1,05–3,02 ms). Os `put` separados fazem 256 commits; a chamada em
lote faz um. O teste mede essa diferença de semântica de commit, não
throughput geral de bancos nem desempenho de SSDs em produção.
