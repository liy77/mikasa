# Bounded files and portable paths

These opt-in functions are available from **fs** in the Mikasa Rust transpiler and Astra VM. Existing fs APIs keep their behavior. Astra's direct native AOT, JIT and checked owned mode do not provide these host filesystem functions.

| Function | Result |
| --- | --- |
| join_path(base, relative, style) | Result<String,String> |
| read_text_bounded(path, max_bytes) | Result<String,String> |
| list_sorted(path, max_entries) | Result<Vec<String>,String> |
| write_text_atomic(path, text) | Result<(),String> |

- **join_path** uses the explicit posix, windows, or host separator rules and accepts only a relative child (no parent component or Windows drive/prefix in the child). It is a lexical helper, not canonicalization or a containment check. The base is kept as supplied except for Windows slash spelling. Windows alternate syntax and permissions remain the OS's concern.
- **read_text_bounded** reads a regular, non-redirected final path with a bound from 0 to 16 MiB inclusive. Empty text is a successful value; invalid UTF-8 and cap violations are distinct errors. It rejects a file already larger than the cap and reads at most cap + 1 bytes if it grows during the read. It does not claim a coherent snapshot under concurrent writes.
- **list_sorted** returns immediate UTF-8 names (not paths), sorted by ordinary string order. It either returns a complete list or an error; the caller cap is at most 4096 entries and the total name size is capped at 1 MiB. This is not a snapshot of a directory undergoing changes.
- **write_text_atomic** writes up to 16 MiB UTF-8 in a newly created scratch directory beside the target, fsyncs the staged file, then commits by one same-filesystem rename. If staging or rename fails, it never truncates the previous file or publishes a partial replacement. Scratch cleanup is best effort. It does not promise durability across power loss, serialize writers, or preserve target metadata such as mode/ACL or inode identity. Filesystems/OS sharing rules can refuse replacement.

Common stable errors include invalid_path, invalid_byte_limit, byte_limit_exceeded, invalid_entry_limit, entry_limit_exceeded, invalid_utf8, invalid_utf8_name, not_found, not_regular_file, not_directory, permission_denied and io_error. Error values avoid printing the input path or contents. Check the Result; do not rely on a successful write without examining it.

For host files, relative paths use the running process's working directory.
The Rust runner launches from its generated Cargo directory (normally
`dist/rust`), whereas an ordinary Astra invocation inherits its launch
directory. Supply explicit absolute paths when comparing host behavior across
backends. Astra's virtual test paths are separate from host paths.

The last three operations require the fs effect in code annotated with needs; join_path is pure. The effect annotation is not an operating system grant. OS calls run with the process's ordinary authority. Checks on the final entry are not a defense against races in attacker-controlled ancestry or a replacement for OS isolation.

## Try a virtual filesystem example

From the repository root, run:

    astra test examples/mikasa/portable-fs.mika --file fixture/a.txt=examples/mikasa/portable-fs-a.txt --file fixture/z.txt=examples/mikasa/portable-fs-z.txt

The sample lists a.txt before z.txt, reports both bounds, and replaces the virtual z.txt with replacement. The fixture files on disk are unchanged. Do not run the mutation in a real directory unless you intend to replace the file. The companion integration test exercises both real backends in disposable directories:

    python tests/portable_files_cli.py --mikasa path-to-mikasa --astra path-to-astra

## Explicitly granted read-only JIT profile

The ordinary JIT still does not dispatch the `fs` functions above. With an
Astra binary built with the optional `jit` feature on Windows or Linux x86-64,
the separate closed `hosted_file` profile accepts exactly one host-selected
regular UTF-8 file:

```sh
astra jit-hosted-file tests/fixtures/hosted_file_main.mika --allow-read examples/mikasa/portable-fs-a.txt --trace
```

The launcher checks the source and compiles it to native Cranelift machine
code before reading the granted file. The source supplies a literal cap
from 0 to 65,536 bytes, never a path. The guest receives one invocation-local
snapshot and can count bytes/scalars, inspect indexed bytes or compare a
literal. It cannot open another file, list directories, write, or run other
programs. The UTF-8, size, and regular-file checks and numeric errors match the
native hosted file profile. Output is capped at 64 KiB and released only
after successful execution. No interpreter fallback or file contents in the
trace; this is not a general OS sandbox.
