# `db`: SQLite e Postgres

[English](../en/mikasa-db.md)

A classe nativa hospedada `Db` abre arquivos SQLite e URLs Postgres, executa um comando com parâmetros de cada vez e devolve as linhas da consulta em JSON. Ela vale para o Native AOT com serviços (`mikasa run --services`). O programa Mikasa não recebe a conexão crua; o host fica com o `rusqlite` e o cliente `postgres`.

```mika
import { Buffer } from @buffer
import { Db } from @db

func void main() {
    handle = Db::open_sqlite("app.sqlite")
    if handle < 1 { return }
    _c = Db::exec(handle, "CREATE TABLE records (k TEXT PRIMARY KEY, v TEXT NOT NULL)", "[]")
    _i = Db::exec(handle, "INSERT INTO records(k, v) VALUES ($1, $2)", "[\"city\",\"Lisbon\"]")
    out = Buffer::alloc(4096)
    n = Db::query_into(handle, "SELECT v FROM records WHERE k = $1", "[\"city\"]", out)
    if n > 0 { println(out.text_range(0, n)) }
    out.free()
    _x = Db::close(handle)
}
```

| API | Valor de retorno |
| --- | --- |
| `Db::open_sqlite(path)` | Handle positivo, ou um erro negativo |
| `Db::open_postgres(url)` | Handle positivo, ou um erro negativo |
| `Db::open(url)` | Encaminha `postgres://`, `postgresql://`, `sqlite:caminho` ou um arquivo SQLite |
| `Db::close(handle)` | `0` em caso de sucesso |
| `Db::exec(handle, sql, params)` | Quantidade de linhas alteradas, ou um erro negativo |
| `Db::query_into(handle, sql, params, output)` | Bytes gravados em `output`, ou `-6` se o buffer for pequeno |
| `Db::error_into(handle, output)` | Texto do último erro; o handle `0` é a última falha de abertura |

`params` é um array JSON. Escreva os parâmetros posicionais como `$1`, `$2`, … no SQLite e no Postgres, no mesmo estilo do sqlx. O host troca `$1` por `?1` no SQLite, confere se os índices são contínuos e batem com o tamanho do array, e ignora `$1` dentro de aspas e comentários. `?1` ainda é aceito e vira `$1` no Postgres. Vincule cada valor. Não concatene texto não confiável no SQL.

## Limites

- No máximo 8 conexões vivas.
- SQL e parâmetros: 64 KiB cada.
- Resultado da consulta: 4 MiB.
- Um comando por chamada. Um segundo comando depois de `;` é recusado.
- Caminhos e URLs: 4 KiB, sem bytes NUL.

O Postgres usa hoje um cliente sem TLS (`NoTls`). Use-o em rede privada ou atrás de um proxy local que termine o TLS.

O editor destaca SQL dentro de literais de texto e completa palavras-chave, além de tabelas e colunas declaradas por `CREATE TABLE` no mesmo arquivo.
