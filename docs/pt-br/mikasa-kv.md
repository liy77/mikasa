# `kv`: armazenamento local chave/valor

[English](../en/mikasa-kv.md)

O módulo `kv` é um banco embarcado persistente de chaves e valores UTF-8.
Ele usa a mesma implementação na VM Astra e no Rust gerado pelo transpilador,
sem bibliotecas externas de banco, subprocessos, shell ou código `unsafe`
próprio. Não é SQLite, não implementa SQL e não é um servidor. O backend
nativo freestanding ainda não oferece essa API de disco. A classe nativa hospedada `KvStore` é apresentada abaixo.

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
- Limites: 4 KiB por chave (não vazia). Valores e quantidade de chaves só são
  limitados pelos campos de 32 bits do formato, e o snapshot não tem teto fixo. Cada operação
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

## AOT com serviços nativos

Importe `KvStore` separadamente de `@kv` (as funções anteriores continuam
disponíveis nas rotas documentadas). A implementação usa **o mesmo** formato
em disco, validação UTF-8, bloqueio, limites e substituição atômica do módulo
KV comum. É um serviço de host confiável: acessa o caminho indicado no host
e não constitui uma sandbox de sistema de arquivos.

```mika
import { Buffer } from @buffer
import { KvStore } from @kv

func main() {
    if KvStore::put("example.kv", "city", "Lisbon") != 0 { return }
    output = Buffer::alloc(64)
    size = KvStore::get_into("example.kv", "city", output)
    if size >= 0 {
        output.truncate(size)
        println(output.to_string())
    }
    output.free()
    return
}
```

Execute em pasta descartável com `mikasa vm run main.mika` ou
`mikasa vm native-services main.mika` (Windows/Linux x86-64).
O compilador PE/ELF standalone não inclui os serviços; o backend Rust mantém
as funções originais. O arquivo persiste entre execuções; não é uma
simulação em memória.

| Método | Retorno |
| --- | --- |
| `get_into(path,key,output)` | Número de bytes escritos, inclusive zero para valor vazio; -2 ausente, -6 capacidade insuficiente. Em falha, não altera o buffer. |
| `put(path,key,value)` | 0 ao inserir/substituir com sucesso. |
| `delete(path,key)` | 1 removido; 0 ausente. |
| `compare_exchange(path,key,expected,value)` | 1 correspondeu e efetivou; 0 não correspondeu. |
| `put_if_absent(path,key,value)` | 1 inserido; 0 já presente. |
| `count_prefix(path,prefix)` | Quantidade de chaves com prefixo; vazio conta todas. |

Retornos -3 para parâmetros inválidos, -5 para falhas de armazenamento/SO e
-11 para falha de alocação do buffer. Limite de 4096 bytes UTF-8 para caminho
e chave; valores e banco não têm teto fixo.
O buffer de saída não é truncado automaticamente; use o comprimento retornado.
A classe usa códigos de status explícitos e não as assinaturas Result/Option
anteriores; inserção em lote e cursores nativos ainda não estão disponíveis.
