# Native Command and Child (@process, @command)

[Português (Brasil)](../pt-br/native-process.md)

Use the same Rust-style builder on ordinary Mikasa, the checked VM, optional JIT, hosted native AOT and generated Rust. The host starts real OS processes with an argument vector. It does not concatenate shell commands, interpret globbing/quoting, or invoke a shell implicitly.

```mikasa
import { Command } from @process
func main() {
    cmd = Command::new("git").arg("--version")
    child = cmd.output(5000)
    if child.valid() && child.status() == 0 {
        println(child.stdout())
    }
    if child.valid() { child.close() }
    cmd.close()
    return
}
```

Run with `mikasa run --services main.mika` for hosted native AOT, `mikasa run --backend vm main.mika` for the interpreter, or `mikasa run --backend rust main.mika` for generated Rust. The optional JIT uses `--backend jit`. Astra's freestanding AOT profile is not a host-process runtime.

## Arguments, environment and stdin

```mikasa
import { Command } from @command
func main() {
    cmd = Command::new("git").arg("--version")
    cmd.env("GIT_OPTIONAL_LOCKS","0")
    cmd.current_dir(".")
    cmd.stdin("")
    result = cmd.output(5000)
    println(result.status())
    if result.valid() { result.close() }
    cmd.close()
    return
}
```

Every arg is one literal argument, even if it contains spaces or shell metacharacters. The environment is private to the child; env_clear removes inherited variables while preserving explicit builder overrides. Use a literal executable path or an executable name searched only in absolute effective PATH entries. On Windows, only real .exe/.com executables are accepted (bare names may acquire these suffixes); .bat and .cmd scripts are not run implicitly. On Unix, the file must be executable. Explicit relative paths are resolved against the caller before applying current_dir. If PATH has been removed or cleared, named commands need an explicit PATH override or explicit executable path.

## Asynchronous child lifecycle

```mikasa
import { Command } from @process
func main() {
    cmd = Command::new("git").arg("--version")
    child = cmd.spawn(5000)
    if child.valid() {
        println(child.pid())
        status = child.wait(100)
        if !child.done() {
            child.kill()
            child.wait(3000)
        }
        println(child.status())
        child.close()
    }
    cmd.close()
    return
}
```

spawn creates the child immediately and monitors it in a host worker. Its mandatory timeout is a lifetime deadline: expiration kills and reaps the owned direct child. A shorter wait timeout only ends that wait; it does not kill a running process. kill requests cancellation of this handle's child only, not arbitrary PIDs or descendants. close disposes of the handle, and closes/reaps its own live child if needed. output starts the same engine and waits until it finishes before returning a Child with captured output.

| Command method | Result |
| --- | --- |
| `new(program)` (static) | Independent builder. |
| `arg(value)` | Append one literal argument; returns builder for chaining. |
| `current_dir(path)` | Set child working directory. |
| `env(key,value), env_remove(key), env_clear()` | Set / remove / clear inherited variables for this child only. |
| `stdin(text), stdin_bytes(Vec<int>)` | Supply UTF-8 text or raw bytes (0–255); max 64 KiB. Default stdin is closed. |
| `valid(), status()` | Builder validity; 0 means valid. Invalid mutations latch an error. |
| `spawn(timeout_ms), output(timeout_ms)` | Start a monitored child or return completed capture; 1–60000 ms. |
| `close()` | Release builder independently of its children. |

| Child method | Result |
| --- | --- |
| `valid(), pid(), done()` | Handle validity, owned OS PID for display, completion flag. |
| `status()` | Exit code or negative state/error; -7 pending. |
| `wait(ms)` | Exit code, negative failure or -8 wait deadline (0–60000 ms); does not cancel. |
| `kill()` | Request termination of its own direct child only. |
| `stdout_len(), stderr_len()` | Captured byte counts after completion. |
| `stdout(), stderr()` | Complete UTF-8 text up to 64 KiB; empty if unavailable, invalid UTF-8 or larger. |
| `stdout_chunk(offset,count), stderr_chunk(offset,count)` | Return binary byte vector (max 64 KiB per chunk). |
| `close()` | Release output and reap owned child. |

Status: -1 invalid input, -2 executable/path not found, -3 permission denied, -4 capture path collision, -5 I/O/OS failure, -6 invalid handle, -7 still running, -8 timeout, -9 capacity/output limit, -10 non-UTF-8 executable path and -256 signaled exit without a numeric status. A normal child exit code (including nonzero) is not a launch error. Check done() to distinguish a wait timeout from a completed lifetime timeout.

The engine bounds 32 builders, 16 children, 256 arguments and environment overrides, 64 KiB argument/environment metadata, 64 KiB builder stdin, and 8 MiB total captured output per child. stdout/stderr are captured into private host files with a monitored size cap, then read with a hard in-memory limit. A very fast writer can briefly exceed the disk cap before termination. Descendants that inherit handles are outside the direct child's lifetime contract. Rust handles are local to the creating thread; copied handles alias the same resource. Only run trusted executables.

This replaces neither a sandbox nor a terminal shell. For the older bounded NUL-separated manifest process API see [@io](native_services_io.md).

### Complete binary output with an explicit limit

`child.stdout_capture(limit)` and `child.stderr_capture(limit)` return an
independent `ProcessCapture`. The caller limit ranges from zero to 8 MiB,
subject to the existing combined child capture limit. `status` is zero
for available output, −9 if it exceeds the limit, or another error code;
successful empty output is distinct from failure. Use `valid()`,
`length()`, `bytes()` (a Vec<int> copy), and `close()`. A capture survives
closing the child; closing the capture invalidates aliases.
`child.running()` checks for a live child and `child.success()` requires
completion with exit code zero. No shell is introduced.
