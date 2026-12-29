# `kv`: local key/value storage

The `kv` module is a persistent embedded database for UTF-8 keys and values. It uses the same implementation in the Astra VM and transpiled Rust, without external database libraries, subprocesses, a shell, or its own `unsafe` code. It is not SQLite, does not implement SQL, and is not a server. Mikasa's freestanding native backend and JIT do not currently provide this disk API.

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

| API | Result |
| --- | --- |
| `get(path, key)` | `Result<Option<String>, String>`; `None` if the key does not exist |
| `put(path, key, value)` | `Result<Option<String>, String>`; the previous value |
| `delete(path, key)` | `Result<Option<String>, String>`; the removed value |
| `compare_exchange(path, key, expected, value)` | `Result<bool, String>`; updates atomically if the current value exists and matches |
| `put_many(path, entries)` | `Result<(), String>`; writes all `(String, String)` tuples in a single snapshot; the last tuple for a key wins |

The parent directory must exist. The database file is created on the first write. A lookup in a missing database returns `None` and may create the lock file. These operations require `fs` in functions annotated with `#[needs(...)]`. In the virtual-filesystem test mode, `kv` calls are rejected instead of silently accessing the host disk.

## Integrity, concurrency, and limits

- A persistent advisory lock beside the database (`app.kv.mikasa-kv.lock`) coordinates readers and writers using the library. The lock is released when the process or descriptor closes. Do not delete or replace the lock file while it is in use. Use one path per database, without hard-link aliases, in a trusted directory on a local filesystem supporting locks and atomic replacement. Do not mix with external writers.
- A write stores a snapshot in a new file in the same directory, calls `sync_all`, and only then replaces the database file with `rename`. On Unix it synchronizes the directory too. A disruption before replacement leaves the previous version intact and may leave an orphan temporary file, which is never read as the database. A failure to synchronize the directory may be reported after replacement, in which case the new version may already be visible. Durability after power loss depends on the filesystem and device.
- The binary format is versioned and includes a checksum for accidental errors, not data authentication. A malformed file is neither treated as empty nor overwritten. There is no encryption, backup, incremental compaction, or automatic format migration.
- Limits: 4 KiB per nonempty key. Values and key counts are bounded only by the format's 32-bit fields, and snapshots have no fixed size cap. Every operation reads the snapshot; every change rewrites it. Use `put_many` for small workloads with multiple keys. Generated Rust needs Rust 1.89 or later for the standard library's file locks. This implementation was validated on Linux x86-64.

## Local measurement

```sh
cargo run --locked --release -p astra-vm --example kv_bench
```

On Linux with overlay storage, using 256 values of 256 bytes and seven samples after warm-up, median time was **244.92 ms** for 256 separate `put` calls (229.25–323.11 ms) and **1.32 ms** for a single `put_many` (1.05–3.02 ms). Separate calls perform 256 commits; the batch performs one. This test measures that difference in commit semantics, not general database throughput or production SSD performance.

## Native service-backed AOT

Import `KvStore` by itself from `@kv` (the older function imports remain
available for their documented source routes). The hosted implementation
uses the **same** on-disk file format, UTF-8 validation, locking, snapshot
limits and atomic replacement logic as the ordinary KV module. It is a
trusted host service: the supplied path is accessed on the host, and this
does not create a filesystem sandbox.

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

Run in a disposable working directory with `mikasa vm run main.mika`
or `mikasa vm native-services main.mika` (x86-64 Windows/Linux).
The ordinary standalone PE/ELF compiler does not include host services,
and the Rust backend retains the original KV functions. The stored file
persists between executions; this is not an in-memory emulation.

| Method | Return |
| --- | --- |
| `get_into(path,key,output)` | Written byte count, including zero for an empty value; -2 missing, -6 insufficient capacity. On failure output unchanged. |
| `put(path,key,value)` | 0 on successful insertion/replacement. |
| `delete(path,key)` | 1 removed; 0 missing. |
| `compare_exchange(path,key,expected,value)` | 1 matched and committed; 0 did not match. |
| `put_if_absent(path,key,value)` | 1 inserted; 0 already present. |
| `count_prefix(path,prefix)` | Number of matching keys; empty prefix counts all. |

All methods return -3 on invalid parameters, -5 on store/OS errors and
-11 if the managed buffer cannot be allocated. The path/key cap is 4096
UTF-8 bytes; values and the store have no fixed size cap.
Output is not automatically truncated; use the returned length.
The class uses explicit status codes, not the legacy Result/Option signatures,
and does not yet implement native batch insertion or cursors.
