# Native executable size and the bootstrap compiler

[Português (Brasil)](../pt-br/native-size.md)

An Astra AOT program is not a copy of the Astra SDK executable. The supported
subset produces a Linux ELF or Windows PE without embedding the compiler, a VM,
or a Rust runtime. Local x86-64 jumps use the shorter encoding when the assembler
can prove the displacement fits. This does not change the program's checks.

To enforce **less than 1,000,000 bytes** for a particular build, set a ceiling
of 999,999 bytes:

```sh
astra build --native main.mika --target linux-x86_64 --max-bytes 999999 -o main.elf
astra native main.mika --target windows-x86_64 --max-bytes 999999 -o main.exe
mikasa vm build --native main.mika --target linux-x86_64 --max-bytes 999999 -o main-vm.elf
```

The flag is an inclusive byte limit. It checks the **final** image and fails
before creating or changing the output if the image is too large. It is not
compression and does not promise that an arbitrary program fits. Code,
literals, runtime features and container alignment affect the result. It
measures the file, not mapped memory. Independently compile and validate each
target you intend to ship.

Run the script from a checkout with a current Astra binary to reproduce the
size ceiling on three representative programs in both formats:

```sh
scripts/benchmarks/native/check-size.sh "$(command -v astra)"
```

[The first Mikasa-written stage](../../bootstrap/README.md) creates tiny
Linux executables for a limited arithmetic subset. The existing Astra builds
this stage; the stage cannot compile itself or replace the current toolchain.
The shipped SDK is still built from Rust by Cargo.
