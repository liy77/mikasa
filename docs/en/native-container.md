# Container management (@container)

[Português (Brasil)](../pt-br/native-container.md)

Use Docker or Podman from Mikasa with the same class API on Astra VM, optional JIT, service-backed native AOT and the Rust transpiler. The library launches an explicitly selected container engine CLI using argument vectors. It does **not** implement OCI isolation, install an engine, start a daemon, or invoke a shell. A compatible Docker or Podman CLI and (for daemon operations) its running engine are required, with appropriate permissions.

## Read-only version and list

Choose the executable installed on the system running the program. On Windows use docker.exe or podman.exe (a real executable, not a batch wrapper); on Linux/macOS, docker or podman. An absolute path is recommended when controlling which binary runs. Hosted AOT runs the tool on the service host, not the emitted guest's namespace.

```mika
import { ContainerEngine, ContainerResult } from @container

func main() {
    engine = ContainerEngine::open("docker")
    version = engine.version(5000)
    if version.valid() && version.status() == 0 {
        if version.stdoutLen() <= 65536 {
            println(version.stdoutText())
        }
    }
    version.close()
    listed = engine.allContainers(10000)
    println(listed.status())
    if listed.valid() && listed.stdoutLen() <= 65536 {
        println(listed.stdoutText())
    }
    listed.close()
    engine.close()
}
```

For Windows, change the first argument to "docker.exe". version() is read-only; allContainers() contacts the already running engine but does not create or change containers. Use the same source on all backends. If a daemon is not running, the process may be valid but have a nonzero exit status and diagnostic stderr.

## Explicit arguments, without a shell

Build commands with command() and arg() when you need flags not covered by a convenience method. Every arg() is exactly one argument, including whitespace and shell metacharacters. A NUL or a manifest exceeding 64 KiB invalidates the builder and prevents execution.

```mika
import { ContainerEngine } from @container

func main() {
    engine = ContainerEngine::open("docker")
    command = engine.command("ps")
    command.arg("--all")
    command.arg("--format")
    command.arg("{{.ID}} {{.Names}}")
    result = command.run(10000)
    println(result.status())
    result.close()
    command.close()
    engine.close()
}
```

A minimal Rust std::process comparison for the same argv (without the Mikasa wrapper's bounded capture and timeout):

```rust
use std::process::Command;
let output = Command::new("docker")
    .args(["ps", "--all", "--format", "{{.ID}} {{.Names}}"])
    .output()?;
println!("{:?}", output.status.code());
```

## API

| ContainerEngine method | Effect |
| --- | --- |
| ContainerEngine::open(executable: &str) | Create a reusable engine descriptor; does not launch it |
| valid() / close() | Descriptor liveness and release |
| version(timeoutMs) | Client --version |
| info(timeoutMs) | Engine information |
| containers(timeoutMs) / allContainers(timeoutMs) | Running / all containers |
| images(timeoutMs) | Image list |
| inspect(name, timeoutMs) / logs(name, timeoutMs) | Inspect or read finite logs |
| start(name, timeoutMs) / stop(name, timeoutMs) | Change the container state |
| remove(name, timeoutMs) | Remove a container, without forced removal |
| pull(image, timeoutMs) | Download an image |
| runDetached(image, name, timeoutMs) | Run a named detached container |
| command(verb) | Builder for any engine CLI subcommand |

| ContainerCommand method | Meaning |
| --- | --- |
| arg(value: &str) | Append one argument; 0 on success, negative on failure |
| status() | 0 ready or a negative error (invalid argument poisons the builder) |
| run(timeoutMs) | Execute synchronously and return ContainerResult |
| close() | Release the builder; does not stop any container |

| ContainerResult method | Meaning |
| --- | --- |
| valid() | Child completed and output can be read; does not imply exit 0 |
| status() | Actual exit code, or negative service error |
| stdoutLen() / stderrLen() | Captured byte count, or negative status |
| stdoutChunk(offset, count) / stderrChunk(offset, count) | Binary-safe Vec<int> with up to 65,536 bytes from a byte offset |
| stdoutText() / stderrText() | Strict UTF-8 text up to 65,536 bytes, or empty on error; use chunks for binary |
| close() | Release the result; copied handles alias the same resource |

A result can be read in multiple chunks. Combine the bytes before decoding text if a UTF-8 sequence spans chunk boundaries. Empty chunks also represent invalid range or closed handles; use valid() and stream length to distinguish those cases. Timeout is 1–60,000 ms. Each process captures up to 8 MiB combined output; Astra also uses its shared resource and byte-bank limits. Negative statuses include -1 invalid, -2 executable not found, -3 permission denied, -7 closed handle, -8 timeout and -9 limit. valid() distinguishes process failures from launch failures.

**Important:** container operations may outlive the client timeout because the engine runs independently. This library is not a security sandbox; trusted code selects the engine and arguments, and normal engine permissions apply. Do not supply untrusted engine options. Only explicitly chosen commands run. The current API is finite/noninteractive (stdin closed, no TTY or attach streaming).

[Shared process and I/O service](native_services_io.md)

