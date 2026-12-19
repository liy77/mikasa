# Private Win64 hosted byte streams

The closed hosted file and CSV profiles can select the Windows x64 PE without
WSL. On Windows, omitting `--wsl` runs the PE and does not fall back if it
fails. Supplying `--wsl` opts into the existing Linux ELF through Ubuntu.
The usual `astra native` Windows route still cannot use stream intrinsics.
Linux standalone behavior is unchanged.

Only a preflighted frontend can call the crate-private
`native::compile_hosted_stream`. It cannot emit `native_argc`,
`native_arg_load` or `native_open_arg` on either target. The frontend is
responsible for closing the source and controlling the child's pipes, limits,
filesystem grants and host-side protocol. This is an internal mode, not a
new guest permission or a sandbox for arbitrary inputs.

The PE maps a zero-filled, read/write, non-executable private `.bss` byte
bank. No byte-bank contents are packaged into the executable. Read/write
ranges are checked before an address is formed. A zero-length operation at
the bank end is legal. EOF from an inherited pipe maps to zero; other
`ReadFile` failures do not become EOF. On PE, the only additional imports
needed by a stream read are `ReadFile` and `GetLastError` from KERNEL32.
There is no additional file-opening API or dynamic DLL selection. Ordinary
output and the two inherited output handles keep their existing behavior.

The Windows x64 call setup follows the
[Microsoft ABI](https://learn.microsoft.com/en-us/cpp/build/x64-calling-convention?view=msvc-170);
pipe end-of-input follows [ReadFile](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-readfile).
The bank uses [PE's uninitialized section layout](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format).

```powershell
astra native-hosted-file tests/fixtures/hosted_file_main.mika --allow-read ./granted.txt --trace
astra native-hosted-csv tests/fixtures/hosted_csv_main.mika --trace

cargo test -p astra-vm --lib native::win_stdio_tests
cargo test -p astra-vm --test hosted_native_file_cli --test hosted_native_csv_cli
$env:MIKASA_TEST_WSL_HOSTED_FILE = '1'
$env:MIKASA_TEST_WSL_HOSTED_CSV = '1'
cargo test -p astra-vm --test hosted_native_file_cli --test hosted_native_csv_cli
```
