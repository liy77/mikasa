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
