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

## Typed Linux container plans

`@containers` is an alias of `@container`. The new `ContainerPlan` is a validated, reusable argument builder for Linux containers, including Linux containers served by Docker Desktop. Construction and preview **never** execute an engine. This is a service-backed AOT API, not a standalone ELF container engine.

```mika
import { ContainerPlan } from @containers
func main() {
    plan = ContainerPlan::linux("mikasa-scratch:local", "demo")
    plan.memoryMiB(64)
    plan.cpuMilli(250)
    plan.pidsLimit(32)
    plan.tmpMiB(0)
    plan.autoRemove(true)
    if plan.status() == 0 {
        count = plan.argCount()
        for i in 0..count { println(plan.argAt(i)) }
    }
    _closed = plan.close()
}
```

Default arguments: network disabled; no automatic image download; read-only root; all Linux capabilities dropped; no-new-privileges; UID/GID 65532; 256 MiB memory and equal memory+swap limit (no additional swap requested); one CPU; 128 processes; 16 MiB `/tmp` tmpfs (nosuid/noexec/nodev). No host mounts or credentials are added. The engine must support these flags and resource controls. Check the actual command status: a rootless engine, unsupported cgroup setup, remote daemon or incompatible image may refuse the plan. The API cannot attest OS enforcement.

| ContainerPlan method | Effect |
| --- | --- |
| linux(image, name) / fromJson(text) | Create a plan from explicit identifiers or validated JSON |
| status() / close() | 0 ready, negative error; release shared plan handle |
| memoryMiB(n) / cpuMilli(n) / pidsLimit(n) | 16–1,048,576 MiB; 100–64,000 milli-CPU; 16–4,096 PIDs |
| tmpMiB(n) | 0 disables tmpfs; otherwise 1–4,096 MiB, not above memory |
| user(uid, gid) | Nonzero numeric UID and GID, each at most 2,147,483,647 |
| network(name) | Default none; explicitly select bridge or a named network; host/container modes rejected |
| pullPolicy(policy) | never (default), missing, always |
| detached(bool) / autoRemove(bool) | Both off by default; explicitly request background execution or removal on exit |
| env(key, value) | Add/replace an explicit environment value |
| bindReadOnly(host, target) / bindReadWrite(host, target) | Explicit absolute host path and container path |
| volumeReadOnly(name, target) / volumeReadWrite(name, target) | Explicit named volume; the engine may create it |
| commandArg(value) | Append one argument after the image |
| argCount() / argAt(index) | Preview exact engine arguments, starting with run, no executable included |
| command(executable) | Create a separate ContainerCommand without executing |
| run(executable, timeoutMs) | Execute explicitly via the selected engine and return ContainerResult |

Setters return 0 or a negative error and an invalid plan stays invalid. Arguments and configuration are bounded: 64 KiB JSON/command manifest, up to 128 environment entries and 128 command arguments (4 KiB per value), 32 mounts; Astra additionally limits live shared resources. Mount paths must be clean absolute paths with forward slashes, without comma/equal/quote/control characters; overlapping mounts, direct socket paths and common sensitive paths such as /proc, /sys, /dev and /run are refused. These checks are syntactic, not filesystem or namespace security validation. Explicit mounts can expose sensitive data through aliases, symlinks or parent directories; trusted code must select them. Preview contains environment values; do not log secrets.

### Declarative configuration

Pass a JSON string (e.g. a bounded file read using @fs) to `ContainerPlan::fromJson`. Nothing is automatically executed when the JSON is loaded. Unknown fields and invalid values are rejected, not ignored.

```json
{
  "image": "mikasa-scratch:local",
  "name": "demo",
  "memory_mib": 64,
  "cpu_milli": 250,
  "pids": 32,
  "tmp_mib": 0,
  "auto_remove": true,
  "network": "none",
  "pull": "never",
  "env": {"MODE": "demo"},
  "args": []
}
```

Only image and name are required. Additional optional keys are uid, gid, detached and mounts. Every mount is an object with kind ("bind" or "volume"), source, target and read_only (boolean). A writable mount, named network or new pull policy is an explicit relaxation, not a default. The engine's exit code and diagnostics determine success; loading a plan does not check whether an image, volume, or network exists.

### Lifecycle and finite observation

Use ContainerEngine::open(executable) with a trusted absolute CLI path. Existing start, stop, inspect and remove methods remain available. New methods `logsTail(name, lines, timeoutMs)` (0–10,000 lines), `stats(name, timeoutMs)` (one finite sample, no streaming), `restart(name, timeoutMs)` and `wait(name, timeoutMs)` complement them. Explicitly stop/remove a container when needed; closing handles frees Mikasa resources only. Client timeout does not stop an independently running container.

### Ultra-small scratch image

See [container-scratch example](https://github.com/liy77/mikasa/tree/main/examples/native/container-scratch) in the repository: a freestanding Linux x86-64 AOT executable, no base OS or service broker, and a reproducible OCI layout generated by a Python standard-library-only packer. The verified example built a **618 B executable**, **475 B compressed layer**, and **1,529 B (1.49 KiB) total OCI file contents**. Two layouts were byte-identical; the ELF ran directly on Linux. These sizes are for this minimal example, not a general guarantee; no Docker/Podman daemon was used to test running the OCI image. Other native targets and hosted programs needing shared libraries or the Astra broker are not supported by this scratch packer.

## Monitor running containers and update limits

The typed operations use the existing engine CLI and return explicit status values. They work against a single container selected by name or ID, with no shell, and do not implicitly start, stop, pull, or create a container.

```mika
import { ContainerEngine } from @containers

func main() {
    engine = ContainerEngine::open("docker")
    sample = engine.sample("demo", 5000)
    if sample.valid() {
        println(sample.memoryUsedBytes())
        println(sample.memoryLimitBytes())
        println(sample.cpuMilliPercent())
        println(sample.pids())
    }
    config = engine.inspectResources("demo", 5000)
    if config.valid() { println(config.cpuMilli()) }
    _closed = engine.close()
}
```

Select the installed trusted engine executable (e.g. an absolute path or docker.exe on Windows). These methods run on the service host in hosted AOT; they are not freestanding system calls.

| ContainerStats method | Meaning |
| --- | --- |
| valid() / status() | Parsed snapshot or error; status 0 means success |
| memoryUsedBytes() / memoryLimitBytes() | Memory in bytes, as reported by the CLI |
| cpuMilliPercent() / memoryMilliPercent() | 1,000 units per percent (12.5% = 12,500) |
| pids() | Reported PID/task count |
| networkReceivedBytes() / networkSentBytes() | Reported received/sent bytes |
| blockReadBytes() / blockWrittenBytes() | Reported block I/O bytes |

`sample(name, timeoutMs)` runs `stats --no-stream --format json -- NAME`. Docker's JSON object and Podman's one-element JSON array are supported. Missing or unavailable fields return -1 rather than zero. The CLI often formats bytes in rounded SI/IEC units; the parser converts those values to bytes, **not** exact cgroup counters. Docker CLI Linux memory excludes some file cache; Podman accounting may differ. CPU and memory percentages are snapshots, not a guaranteed sampling interval; CPU can exceed 100% across cores. Stopped containers and engines without relevant counters may return unavailable values.

| ContainerInspect method | Meaning |
| --- | --- |
| valid() / status() | Parsed configuration or error |
| memoryLimitBytes() / memorySwapLimitBytes() | Configured memory and total memory+swap |
| cpuMilli() / pidsLimit() | Configured milli-CPU and PID limit |
| runningState() | 1 running, 0 not running, -1 unavailable |
| pid() / exitCode() | Engine-reported PID and exit code |
| restartMode() | 0 no restart, 1 on failure, 2 always, 3 unless stopped, -1 unknown |
| restartMaxRetries() | Configured retry count |

`inspectResources(name, timeoutMs)` explicitly requests a container from the engine's inspect JSON. The values are configuration, not usage. A zero memory or CPU limit indicates no explicit limit where reported by the engine. For combined memory+swap and PIDs, -1 means unlimited (engine value) and -2 means unavailable; for other fields -1 means unavailable. Always check valid() first. The parser supports NanoCpus or CPU quota/period. Not every engine/version supplies every field. No secret environment data from the raw inspect result is returned by this typed API.

Use `updateResources(name, cpuMilli, memoryMiB, swapTotalMiB, pids, timeoutMs)` to deliberately change existing Linux-container resource limits. CPU/PIDs 0 means unchanged, and memory/swap must both be 0 (unchanged) or a valid pair. CPU accepts 100–64,000 milli-CPU, memory 16–1,048,576 MiB, combined memory+swap at least memory and at most 1,048,576 MiB, and PIDs 16–4,096. The call rejects a no-op. CPU uses the same decimal --cpus flag as ContainerPlan (250 milli-CPU becomes 0.250), not a mixture of NanoCPUs and explicit quota/period. The memory and memory-swap flags are always passed together; no implicit engine default or unlimited swap is requested. Docker documents equal memory and total memory+swap as disabling extra swap; Podman documents the latter as greater than memory, so explicitly choose a greater total for Podman where required. An engine rejection is returned unchanged. The engine may reject settings on unsupported cgroups or when a new memory limit is below actual usage. No automatic fallback or retry is performed.

```mika
import { ContainerEngine } from @container
func main() {
    engine = ContainerEngine::open("docker")
    result = engine.updateResources("demo", 500, 256, 512, 64, 5000)
    println(result.status())
    result.close()
    _closed = engine.close()
}
```

`setRestartPolicy(name, policy, maxRetries, timeoutMs)` accepts "no", "always", "unless-stopped", or "on-failure". Only on-failure permits a nonzero retry count, 1–1,000. Zero omits the retry count. Both mutation APIs return the existing ContainerResult, including actual exit code/diagnostic output; status 0 is acknowledgement, not proof of cgroup enforcement. Restart policy can cause a future restart; resource updates may disrupt a running application. These methods are not an isolation boundary.

The typed snapshots have a 65,536-byte JSON limit; oversized, malformed or multi-container responses fail, and process errors preserve their status. Standard 1–60,000 ms timeout and bounded process output apply. Consult the upstream [Docker stats](https://docs.docker.com/reference/cli/docker/container/stats/), [Docker update](https://docs.docker.com/reference/cli/docker/container/update/), [Podman stats](https://docs.podman.io/en/stable/markdown/podman-stats.1.html) and [Podman update](https://docs.podman.io/en/stable/markdown/podman-update.1.html) documentation for platform-specific behavior. The tests use a real subprocess with known JSON and exact argument validation, not a daemon.

### Additional engine operations

`pause(name,timeoutMs)` and `unpause(name,timeoutMs)` suspend and resume an
existing container. `networks(timeoutMs)` and `volumes(timeoutMs)` list
engine networks and volumes. All are real calls to the configured CLI,
without a shell; subject names follow `--`. Close the returned result.
Structured metrics also accept Podman's `net_io` and `block_io` fields.
