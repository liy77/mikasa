# `db`: SQLite and Postgres

[Português (Brasil)](../pt-br/mikasa-db.md)

The hosted native `Db` class opens SQLite files and Postgres URLs, runs one bound statement at a time and returns query rows as JSON. It is available to brokered Native AOT (`mikasa run --services`). The guest never receives a raw connection; the host owns `rusqlite` and the `postgres` client.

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

| API | Return value |
| --- | --- |
| `Db::open_sqlite(path)` | Positive handle, or a negative error |
| `Db::open_postgres(url)` | Positive handle, or a negative error |
| `Db::open(url)` | Dispatches `postgres://`, `postgresql://`, `sqlite:path` or a SQLite file path |
| `Db::close(handle)` | `0` on success |
| `Db::exec(handle, sql, params)` | Changed row count, or a negative error |
| `Db::query_into(handle, sql, params, output)` | Byte length written to `output`, or `-6` if the buffer is too small |
| `Db::error_into(handle, output)` | Last error text; handle `0` is the last open failure |

`params` is a JSON array. Write positional placeholders as `$1`, `$2`, … on both SQLite and Postgres, the same style sqlx uses. The host rewrites `$1` to `?1` for SQLite, checks that the indexes are contiguous and match the array length, and ignores `$1` inside quotes and comments. `?1` is still accepted and rewritten to `$1` on Postgres. Bind every value. Do not concatenate untrusted text into SQL.

## Limits

- At most 8 live connections.
- SQL and parameter text: 64 KiB each.
- Query result: 4 MiB.
- One statement per call. A second statement after `;` is rejected.
- Paths and URLs: 4 KiB, no NUL bytes.

Postgres currently uses a clear-text client (`NoTls`). Use it on a private network or behind a local proxy that terminates TLS.

The editor highlights SQL inside string literals and completes keywords, plus tables and columns declared by `CREATE TABLE` in the same file.
