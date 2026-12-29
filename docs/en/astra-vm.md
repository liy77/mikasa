# Astra VM

Astra is the Mikasa virtual machine. Use `astra run` to try a function, check an example’s output or run a package on a machine that already has Astra installed.

## Native or VM?

| Task | Mikasa Native | Astra VM |
| --- | --- | --- |
| Run source | `mikasa run main.mika` compiles before running | `astra run main.mika` runs in the VM |
| Distribute | The executable contains instructions for the target CPU and OS | The `.ast` file needs a compatible version of Astra |
| Choose | Start with Native to ship an executable | Use the VM to test and share with other Astra users |

## One program, two commands

Save this as `main.mika`. Each command prints `42`.

```mikasa
func main() {
    println(6 * 7)
}
```

```shell
mikasa run main.mika
astra run main.mika
```

A standalone executable can start without the compiler. A program that uses host services needs that support at the destination. Both modes use the same imports. The operating system controls access to its resources.

## Share a VM package

Pick a fresh output name. The second command runs the package without the original source files.

```shell
astra build main.mika -o app.ast
astra run app.ast
```

The package does not include Astra. Files, devices and external libraries used by the program must also be available at the destination. Only run packages you trust.

## Where does JIT fit?

With JIT enabled, `mikasa jit main.mika` and `astra jit main.mika` compile in memory at run time. The standard Astra command still uses the VM. To generate Rust and use Cargo, choose `mikasa run --backend rust main.mika`.
