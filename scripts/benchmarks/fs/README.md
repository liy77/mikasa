# Bounded filesystem read benchmark

On Linux x86-64, provide Astra, the official Blood compiler, rustc and a C
compiler. Pin to an available CPU for a quieter comparison:

```sh
taskset -c 2 python3 scripts/benchmarks/fs/runner.py \
  --astra /path/to/astra --blood /path/to/blood --out fs-read.json
```

The runner builds four executables, then checks that every run prints the
expected total and the entire input byte for byte. Each performs 101 opens,
bounded reads and closes of the same warm-cache 4 KiB regular ASCII file.
The wall-clock measurement includes process startup and output capture but
excludes compilation. Runs are shuffled sequentially, with three warmups and
20 samples by default; the receipt records the tool and executable hashes,
commands, sizes, fixture hash, samples, median and p95. There is no claim about
cold disks, concurrent access or other FS operations.

Mikasa uses the freestanding AOT `@fs` `read_text_bounded` API. Blood uses
`Fs.read_regular_bounded` followed by UTF-8 validation, and Rust uses
`read_to_string` followed by a size check. The C fixture checks ASCII only;
therefore these programs are equivalent for the specified ASCII input, not
for arbitrary malformed or non-ASCII text. The APIs differ on errors and the
runner verifies successful work only. The broker-backed `Fs` class is a
different execution profile and is not represented by this benchmark.

## Atomic replacement with file sync

On an existing Linux filesystem directory (preferably ext4), run:

```sh
taskset -c 2 python3 scripts/benchmarks/fs/write_runner.py \
  --astra /path/to/astra --blood /path/to/blood \
  --work-dir /path/to/existing/linux/directory --out fs-write.json
```

Each process performs ten replacements of a 54-byte file: create an exclusive
sibling, write, sync the file, close and rename. No parent-directory sync is
performed. The runner checks the final bytes and stdout on every execution,
excludes compilation and verification from timing, interleaves the programs,
and records the filesystem type, raw samples, hashes and binary sizes. If
`--work-dir` is omitted the system temporary directory is used; it may be
tmpfs, where `fsync` does not measure persistent storage.

Mikasa uses `write_text_atomic`; the other fixtures explicitly perform the
matching successful operations with a fixed temporary filename. File modes,
collision handling, retries, cleanup on failure and durability guarantees
are not identical. This is not a general comparison of their filesystem APIs
or a test of crash consistency; directory syncing is excluded.

### Timing correction and SSE2 repeat (2026-12-25)

The read runner now uses a blocking process wait with a 120-second SIGALRM
deadline rather than Python's timed polling loop. The former wait sometimes
added about 1 ms at child exit, materially changing sub-millisecond results.
The same process startup, fixture, output validation, warmups and sampling
rules apply equally to every compiler, and no timing samples are discarded.

The native candidate scans 64 ASCII bytes at a time with SSE2, with the
existing bounded scalar validator for mixed and malformed UTF-8. It keeps
each open, size limit, read and close. Use the original baseline executable
for a matched comparison and run two independent rounds:

```sh
taskset -c 2 python3 scripts/benchmarks/fs/runner.py \
  --astra /path/to/current/astra --blood /path/to/blood \
  --baseline /path/to/previous/read-executable --samples 60 --out fs-read.json
# Verify the wait and deadline mechanism independently:
python3 -B scripts/benchmarks/fs/test_runner.py
```

[First run](../../../docs/benchmarks/fs-read-blocking-first-2026-12-25.json),
[repeat](../../../docs/benchmarks/fs-read-blocking-repeat-2026-12-25.json),
[all four older polling controls](../../../docs/benchmarks/fs-read-polling-controls-2026-12-25.json).
Do not mix the historical WSL2 numbers with the newer Linux cloud host or
combine polling and blocking-wait results. Executable sizes in the raw
reports are exact bytes; the site formats them as KiB/MiB when appropriate.

### Linux small synchronized write (2026-12-25)

For direct native Linux x86-64, nonempty payloads of 1–4096 bytes now use
`O_SYNC` (full file integrity, including associated metadata); empty and
larger payloads still call `fsync` explicitly. This eliminates a separate
syscall on the small successful path, not synchronization. The temporary
file is exclusive, close errors prevent rename, and failed creations cannot
unlink a temp file owned by another writer. The parent directory is not
synced, as before. See [Linux open(2)](https://man7.org/linux/man-pages/man2/open.2.html).

The write runner uses the same blocking child wait and timeout guard as the
read runner. Use a real filesystem directory with sufficient space, not a
tmpfs if making a persistent filesystem comparison:

```sh
taskset -c 2 python3 scripts/benchmarks/fs/write_runner.py \
  --astra /path/to/current/astra --blood /path/to/blood \
  --baseline /path/to/previous/write-executable --samples 60 \
  --work-dir /path/to/existing/linux/directory --out fs-write.json
```

[First overlay run](../../../docs/benchmarks/fs-write-osync-first-2026-12-25.json)
and [repeat](../../../docs/benchmarks/fs-write-osync-repeat-2026-12-25.json)
record exact executable sizes, hashes and every sample. The older WSL2 ext4
receipts remain separate; results on an overlay filesystem are not a claim
about physical-storage latency, crash consistency or WSL2 performance.
