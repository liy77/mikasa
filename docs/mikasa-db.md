# `db`: SQLite and Postgres

The hosted native `Db` class opens SQLite files and Postgres URLs, runs one bound statement at a time and returns query rows as JSON. It is available to brokered Native AOT (`mikasa run --services`). See [the English guide](en/mikasa-db.md) and [the Portuguese guide](pt-br/mikasa-db.md).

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
