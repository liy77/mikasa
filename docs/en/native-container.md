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
        if version.stdout_len() <= 65536 {
            println(version.stdout_text())
        }
    }
    version.close()
    listed = engine.all_containers(10000)
    println(listed.status())
    if listed.valid() && listed.stdout_len() <= 65536 {
        println(listed.stdout_text())
    }
    listed.close()
    engine.close()
}
```

For Windows, change the first argument to "docker.exe". version() is read-only; all_containers() contacts the already running engine but does not create or change containers. Use the same source on all backends. If a daemon is not running, the process may be valid but have a nonzero exit status and diagnostic stderr.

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
| version(timeout_ms) | Client --version |
| info(timeout_ms) | Engine information |
| containers(timeout_ms) / all_containers(timeout_ms) | Running / all containers |
| images(timeout_ms) | Image list |
| inspect(name, timeout_ms) / logs(name, timeout_ms) | Inspect or read finite logs |
| start(name, timeout_ms) / stop(name, timeout_ms) | Change the container state |
| remove(name, timeout_ms) | Remove a container, without forced removal |
| pull(image, timeout_ms) | Download an image |
| run_detached(image, name, timeout_ms) | Run a named detached container |
| command(verb) | Builder for any engine CLI subcommand |

| ContainerCommand method | Meaning |
| --- | --- |
| arg(value: &str) | Append one argument; 0 on success, negative on failure |
| status() | 0 ready or a negative error (invalid argument poisons the builder) |
| run(timeout_ms) | Execute synchronously and return ContainerResult |
| close() | Release the builder; does not stop any container |

| ContainerResult method | Meaning |
| --- | --- |
| valid() | Child completed and output can be read; does not imply exit 0 |
| status() | Actual exit code, or negative service error |
| stdout_len() / stderr_len() | Captured byte count, or negative status |
| stdout_chunk(offset, count) / stderr_chunk(offset, count) | Binary-safe Vec<int> with up to 65,536 bytes from a byte offset |
| stdout_text() / stderr_text() | Strict UTF-8 text up to 65,536 bytes, or empty on error; use chunks for binary |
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
    plan.memory_mib(64)
    plan.cpu_milli(250)
    plan.pids_limit(32)
    plan.tmp_mib(0)
    plan.auto_remove(true)
    if plan.status() == 0 {
        count = plan.arg_count()
        for i in 0..count { println(plan.arg_at(i)) }
    }
    _closed = plan.close()
}
```

Default arguments: network disabled; no automatic image download; read-only root; all Linux capabilities dropped; no-new-privileges; UID/GID 65532; 256 MiB memory and equal memory+swap limit (no additional swap requested); one CPU; 128 processes; 16 MiB `/tmp` tmpfs (nosuid/noexec/nodev). No host mounts or credentials are added. The engine must support these flags and resource controls. Check the actual command status: a rootless engine, unsupported cgroup setup, remote daemon or incompatible image may refuse the plan. The API cannot attest OS enforcement.

| ContainerPlan method | Effect |
| --- | --- |
| linux(image, name) / from_json(text) | Create a plan from explicit identifiers or validated JSON |
| status() / close() | 0 ready, negative error; release shared plan handle |
| memory_mib(n) / cpu_milli(n) / pids_limit(n) | 16–1,048,576 MiB; 100–64,000 milli-CPU; 16–4,096 PIDs |
| tmp_mib(n) | 0 disables tmpfs; otherwise 1–4,096 MiB, not above memory |
| user(uid, gid) | Nonzero numeric UID and GID, each at most 2,147,483,647 |
| network(name) | Default none; explicitly select bridge or a named network; host/container modes rejected |
| pull_policy(policy) | never (default), missing, always |
| detached(bool) / auto_remove(bool) | Both off by default; explicitly request background execution or removal on exit |
| publish_loopback(host, container) | Publish a TCP port on the host's 127.0.0.1 only; 1–65,535, at most 16 ports, requires a network other than none |
| exec_tmp_mib(n) | Off by default; adds a private executable tmpfs at /var/tmp/exec (mode 0700, owned by the container user) for runtimes that emit code at startup |
| restart_policy(policy) | no, always, unless-stopped or on-failure; cannot be combined with auto_remove |
| env(key, value) | Add/replace an explicit environment value |
| bind_read_only(host, target) / bind_read_write(host, target) | Explicit absolute host path and container path |
| volume_read_only(name, target) / volume_read_write(name, target) | Explicit named volume; the engine may create it |
| command_arg(value) | Append one argument after the image |
| arg_count() / arg_at(index) | Preview exact engine arguments, starting with run, no executable included |
| command(executable) | Create a separate ContainerCommand without executing |
| run(executable, timeout_ms) | Execute explicitly via the selected engine and return ContainerResult |

Setters return 0 or a negative error and an invalid plan stays invalid. Arguments and configuration are bounded: 64 KiB JSON/command manifest, up to 128 environment entries and 128 command arguments (4 KiB per value), 32 mounts; Astra additionally limits live shared resources. Mount paths must be clean absolute paths with forward slashes, without comma/equal/quote/control characters; overlapping mounts, direct socket paths and common sensitive paths such as /proc, /sys, /dev and /run are refused. These checks are syntactic, not filesystem or namespace security validation. Explicit mounts can expose sensitive data through aliases, symlinks or parent directories; trusted code must select them. Preview contains environment values; do not log secrets.

### Declarative configuration

Pass a JSON string (e.g. a bounded file read using @fs) to `ContainerPlan::from_json`. Nothing is automatically executed when the JSON is loaded. Unknown fields and invalid values are rejected, not ignored.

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

Only image and name are required. Additional optional keys are uid, gid, detached, mounts, restart, exec_tmp_mib and ports. Each port is an object with host and container integers and is published on 127.0.0.1. Every mount is an object with kind ("bind" or "volume"), source, target and read_only (boolean). A writable mount, named network or new pull policy is an explicit relaxation, not a default. The engine's exit code and diagnostics determine success; loading a plan does not check whether an image, volume, or network exists.

### Lifecycle and finite observation

Use ContainerEngine::open(executable) with a trusted absolute CLI path. Existing start, stop, inspect and remove methods remain available. New methods `logs_tail(name, lines, timeout_ms)` (0–10,000 lines), `stats(name, timeout_ms)` (one finite sample, no streaming), `restart(name, timeout_ms)` and `wait(name, timeout_ms)` complement them. Explicitly stop/remove a container when needed; closing handles frees Mikasa resources only. Client timeout does not stop an independently running container.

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
        println(sample.memory_used_bytes())
        println(sample.memory_limit_bytes())
        println(sample.cpu_milli_percent())
        println(sample.pids())
    }
    config = engine.inspect_resources("demo", 5000)
    if config.valid() { println(config.cpu_milli()) }
    _closed = engine.close()
}
```

Select the installed trusted engine executable (e.g. an absolute path or docker.exe on Windows). These methods run on the service host in hosted AOT; they are not freestanding system calls.

| ContainerStats method | Meaning |
| --- | --- |
| valid() / status() | Parsed snapshot or error; status 0 means success |
| memory_used_bytes() / memory_limit_bytes() | Memory in bytes, as reported by the CLI |
| cpu_milli_percent() / memory_milli_percent() | 1,000 units per percent (12.5% = 12,500) |
| pids() | Reported PID/task count |
| network_received_bytes() / network_sent_bytes() | Reported received/sent bytes |
| block_read_bytes() / block_written_bytes() | Reported block I/O bytes |

`sample(name, timeout_ms)` runs `stats --no-stream --format json -- NAME`. Docker's JSON object and Podman's one-element JSON array are supported. Missing or unavailable fields return -1 rather than zero. The CLI often formats bytes in rounded SI/IEC units; the parser converts those values to bytes, **not** exact cgroup counters. Docker CLI Linux memory excludes some file cache; Podman accounting may differ. CPU and memory percentages are snapshots, not a guaranteed sampling interval; CPU can exceed 100% across cores. Stopped containers and engines without relevant counters may return unavailable values.

| ContainerInspect method | Meaning |
| --- | --- |
| valid() / status() | Parsed configuration or error |
| memory_limit_bytes() / memory_swap_limit_bytes() | Configured memory and total memory+swap |
| cpu_milli() / pids_limit() | Configured milli-CPU and PID limit |
| running_state() | 1 running, 0 not running, -1 unavailable |
| pid() / exit_code() | Engine-reported PID and exit code |
| restart_mode() | 0 no restart, 1 on failure, 2 always, 3 unless stopped, -1 unknown |
| restart_max_retries() | Configured retry count |

`inspect_resources(name, timeout_ms)` explicitly requests a container from the engine's inspect JSON. The values are configuration, not usage. A zero memory or CPU limit indicates no explicit limit where reported by the engine. For combined memory+swap and PIDs, -1 means unlimited (engine value) and -2 means unavailable; for other fields -1 means unavailable. Always check valid() first. The parser supports NanoCpus or CPU quota/period. Not every engine/version supplies every field. No secret environment data from the raw inspect result is returned by this typed API.

Use `update_resources(name, cpu_milli, memory_mib, swap_total_mib, pids, timeout_ms)` to deliberately change existing Linux-container resource limits. CPU/PIDs 0 means unchanged, and memory/swap must both be 0 (unchanged) or a valid pair. CPU accepts 100–64,000 milli-CPU, memory 16–1,048,576 MiB, combined memory+swap at least memory and at most 1,048,576 MiB, and PIDs 16–4,096. The call rejects a no-op. CPU uses the same decimal --cpus flag as ContainerPlan (250 milli-CPU becomes 0.250), not a mixture of NanoCPUs and explicit quota/period. The memory and memory-swap flags are always passed together; no implicit engine default or unlimited swap is requested. Docker documents equal memory and total memory+swap as disabling extra swap; Podman documents the latter as greater than memory, so explicitly choose a greater total for Podman where required. An engine rejection is returned unchanged. The engine may reject settings on unsupported cgroups or when a new memory limit is below actual usage. No automatic fallback or retry is performed.

```mika
import { ContainerEngine } from @container
func main() {
    engine = ContainerEngine::open("docker")
    result = engine.update_resources("demo", 500, 256, 512, 64, 5000)
    println(result.status())
    result.close()
    _closed = engine.close()
}
```

`set_restart_policy(name, policy, max_retries, timeout_ms)` accepts "no", "always", "unless-stopped", or "on-failure". Only on-failure permits a nonzero retry count, 1–1,000. Zero omits the retry count. Both mutation APIs return the existing ContainerResult, including actual exit code/diagnostic output; status 0 is acknowledgement, not proof of cgroup enforcement. Restart policy can cause a future restart; resource updates may disrupt a running application. These methods are not an isolation boundary.

The typed snapshots have a 65,536-byte JSON limit; oversized, malformed or multi-container responses fail, and process errors preserve their status. Standard 1–60,000 ms timeout and bounded process output apply. Consult the upstream [Docker stats](https://docs.docker.com/reference/cli/docker/container/stats/), [Docker update](https://docs.docker.com/reference/cli/docker/container/update/), [Podman stats](https://docs.podman.io/en/stable/markdown/podman-stats.1.html) and [Podman update](https://docs.podman.io/en/stable/markdown/podman-update.1.html) documentation for platform-specific behavior. The tests use a real subprocess with known JSON and exact argument validation, not a daemon.

### Additional engine operations

`pause(name,timeout_ms)` and `unpause(name,timeout_ms)` suspend and resume an
existing container. `networks(timeout_ms)` and `volumes(timeout_ms)` list
engine networks and volumes. All are real calls to the configured CLI,
without a shell; subject names follow `--`. Close the returned result.
Structured metrics also accept Podman's `net_io` and `block_io` fields.
