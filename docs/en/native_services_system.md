# @system library: time and system

[Português (Brasil)](../pt-br/native_services_system.md) · [Repository reference](../native_services_system.md)

The `@system` module provides clocks, process information, paths and permission requests. Enable host services for trusted Native programs. Generated Rust uses Cargo and JIT requires a JIT-enabled installation.

```sh
mikasa run --services main.mika
astra run main.mika
mikasa jit main.mika
astra jit main.mika
mikasa run --backend rust main.mika
```

## System permissions

Query the status on startup. Call `System::request_permission(permission)` only after explaining the purpose and receiving a user action. The example only checks camera access.

```mikasa
import { System } from @system

func main() {
    permission = System::permission_camera()
    status = System::permission_status(permission)
    println(status)
}
```

The corresponding low-level functions are `system_permission_status(permission_id: int)` (1435) and `system_request_permission(permission_id: int)` (1436). Use the identifiers on `System`.

| System identifier | Windows | macOS |
| --- | --- | --- |
| `permission_admin()` | Checks the token or requests a new instance using UAC | Checks whether the process is root |
| `permission_firewall()` | Opens network protection | Opens firewall settings |
| `permission_camera()`, `permission_microphone()`, `permission_location()` | Opens privacy settings | Opens privacy settings |
| `permission_notifications()`, `permission_full_disk()` | Opens notification or file system settings | Opens notifications or full disk access |
| `permission_screen_capture()`, `permission_accessibility()`, `permission_input_monitoring()` | Unavailable | Checks and requests access via macOS APIs |

A result of `1` confirms access and `0` means absent or denied. `2` means a settings or UAC launch was requested. `3` means a macOS request without confirmed access. Check again after the user acts or restart if needed. `-11` means the query or operation is unavailable, including settings-only queries. `-1` means invalid ID and `-5` means an OS error. Other Unix systems only check root status.

Windows launches a new instance of the host with the original arguments. The existing process keeps its token. Avoid repeating startup side effects and run only trusted programs. The user retains control of firewall rules. macOS permissions apply to the host application. Panels can vary by OS version and packaged apps still need usage declarations.

## Core API (opcodes 700–712)

| Opcode | Signature (returns `int`) | Success |
|---|---|---|
| 700 | `wall_ns()` | Unix epoch nanoseconds |
| 701 | `wall_ms()` | Unix epoch milliseconds |
| 702 | `monotonic_ns()` | Elapsed monotonic nanoseconds |
| 703 | `monotonic_ms()` | Elapsed monotonic milliseconds |
| 704 | `system_sleep_ns(nanos: int)` | 0 |
| 705 | `system_sleep_ms(millis: int)` | 0 |
| 706 | `process_id()` | Host process ID |
| 707 | `available_parallelism()` | OS estimate of available logical parallelism |
| 708 | `current_dir(offset: int, capacity: int)` | Byte count |
| 709 | `temp_dir(offset: int, capacity: int)` | Byte count |
| 710 | `current_exe(offset: int, capacity: int)` | Byte count |
| 711 | `platform(offset: int, capacity: int)` | Byte count |
| 712 | `architecture(offset: int, capacity: int)` | Byte count |

## Clocks and sleep

Wall time uses the host SystemTime, not a synthetic clock; it can move backwards
when the clock is adjusted. Values before the Unix epoch and positive values
outside i64 return -9. Milliseconds truncate sub-millisecond fractions.
Monotonic time uses the host Instant, with an origin belonging to the service
state for one logical execution, not a Unix timestamp. Do not compare origins
from distinct runs. Nanoseconds are units, not a promise of hardware resolution.

Sleep blocks the invoking thread using the host sleep primitive; scheduling
may cause oversleep. The accepted range is 0 through 60,000 ms or
60,000,000,000 ns inclusive. Negative or excessive durations are rejected
before sleeping. Repeated calls can sleep longer in total. These operations
are effectful and cannot be used in a Pure function.

### Example: elapsed time and actual host information with System

Use `System` static methods directly; no byte-bank access is needed for scalar values.

```mika
import { System } from @system

func main() {
    start = System::monotonic_millis()
    System::sleep_millis(10)
    println(System::monotonic_millis() >= start)
    println(System::wall_millis() > 0)
    println(System::process_id() > 0 && System::available_parallelism() > 0)
}
```

Runnable file: [system_elapsed_example.mika](../../examples/native/system_elapsed_example.mika). Three checks print `true`.

## Host process, platform and paths

`process_id` and `current_exe` report the actual host process, not necessarily
the source file or VM artifact. In hosted AOT with --wsl, the broker is still
the Windows host. `available_parallelism` reports the runtime's best estimate
of available logical parallelism, not instantaneous idle CPUs.
`platform` and `architecture` return host strings (e.g. windows, linux,
x86_64, aarch64).

Paths and platform strings use checked byte offsets and capacity, strict
UTF-8, no terminating NUL; the return value is the number of bytes written.
Insufficient capacity does not modify the bank. Unrepresentable path strings
return -10, not lossy text. Current and temporary directories are queried on
demand, not created. The temporary directory follows the genuine host
environment, not the separate `@io` logical environment overlay.
The service performs no global process, environment or cwd mutation.

### Example: print paths and platform with System

The class returns paths/platform as strings; manual offset writes are unnecessary.

```mika
import { System } from @system

func main() {
    println(System::current_directory())
    println(System::temp_directory())
    println(System::executable_path())
    println(System::platform())
    println(System::architecture())
}
```

Runnable file: [system_paths_example.mika](../../examples/native/system_paths_example.mika). Prints the actual host paths and platform.

## Errors and verification

| Code | Meaning |
|---|---|
| -1 | Invalid arguments, reserved arguments, duration or bank range |
| -5 | Host OS failure |
| -6 | Output capacity too small |
| -9 | Overflow or time before Unix epoch |
| -10 | Non-UTF-8 path |

Unassigned operations trap instead of silently succeeding. The service tests
use real host clocks, thread sleep, paths, process IDs and available parallelism,
with bounds and invalid UTF-8 cases. Gateway parity is exercised in the service
composition example. The service is not a sandbox and is not available to
guarded or Pure execution.

## Managed procedural helpers (compatibility)

High-level @system queries return strings directly.

- `system_current_directory() -> str`
- `system_temp_directory() -> str`
- `system_executable_path() -> str`
- `system_platform() -> str`
- `system_architecture() -> str`
- `system_os_name() -> str`
- `system_os_version() -> str`
- `system_kernel_version() -> str`
- `system_hostname() -> str`
- `system_cpu_brand() -> str`
- `system_snapshot_json() -> str`
- `system_disks_json() -> str`
- `system_networks_json() -> str`
- `system_cpus_json() -> str`

- `system_sleep_ns(nanos: int) -> int`
- `system_sleep_ms(millis: int) -> int`
- `system_os_name_into(offset: int, capacity: int) -> int`
- `system_os_version_into(offset: int, capacity: int) -> int`
- `system_kernel_version_into(offset: int, capacity: int) -> int`
- `system_hostname_into(offset: int, capacity: int) -> int`
- `system_cpu_brand_into(offset: int, capacity: int) -> int`
- `system_snapshot_json_into(offset: int, capacity: int) -> int`
- `system_disks_json_into(offset: int, capacity: int) -> int`
- `system_networks_json_into(offset: int, capacity: int) -> int`
- `system_cpus_json_into(offset: int, capacity: int) -> int`
- `system_memory_total() -> int`
- `system_memory_available() -> int`
- `system_memory_used() -> int`
- `system_memory_free() -> int`
- `system_swap_total() -> int`
- `system_swap_used() -> int`
- `system_uptime_seconds() -> int`
- `system_boot_time() -> int`
- `system_physical_cores() -> int`
- `system_logical_cores() -> int`
- `system_cpu_usage_basis_points() -> int`
- `system_refresh() -> int`
- `system_process_resident_memory() -> int`
- `system_process_virtual_memory() -> int`

Memory and swap are bytes, uptime/boot seconds, CPU basis points (10000 = 100%). CPU returns -12 until two valid samples; -11 means unavailable. Results refer to the broker host. Sysinfo offers implementations for Windows, Linux, Android, macOS and iOS with sandbox-dependent metrics. Mikasa has verified Windows/Linux; AOT remains PE/ELF x86-64 (not macOS/mobile executables).

```mika
import { system_platform, system_memory_total, system_snapshot_json } from @system
func main() {
    println(system_platform())
    println(system_memory_total())
    println(system_snapshot_json())
}
```

## Static System class

Import System from @system. It is a static utility class backed by the same native host service, not an instance, fabricated hardware data or global mutable process state.

| Static methods | Result |
| --- | --- |
| System::wall_nanos(), System::wall_millis() | Host Unix timestamps |
| System::monotonic_nanos(), System::monotonic_millis() | Execution-local monotonic clock |
| System::sleep_nanos(nanos), System::sleep_millis(millis) | 0 or negative error; blocks the calling thread |
| System::process_id(), System::available_parallelism() | Actual host process ID and OS parallelism estimate |
| System::current_directory(), System::temp_directory(), System::executable_path() | Host paths as UTF-8 text |
| System::platform(), System::architecture() | Host OS and architecture strings |
| System::os_name(), System::os_version(), System::kernel_version(), System::hostname(), System::cpu_brand() | OS and CPU information strings |
| System::memory_total(), System::memory_available(), System::memory_used(), System::memory_free(), System::swap_total(), System::swap_used() | Memory quantities in bytes |
| System::uptime_seconds(), System::boot_time() | Uptime seconds and Unix epoch boot seconds |
| System::physical_cores(), System::logical_cores() | Physical/logical core count |
| System::cpu_usage_basis_points(), System::refresh() | CPU usage in basis points and snapshot refresh status |
| System::resident_memory(), System::virtual_memory() | Host process resident/virtual memory bytes |
| System::snapshot_into(output), System::disks_into(output), System::networks_into(output), System::cpus_into(output) | JSON bytes written to a Buffer or negative status |

Numeric methods preserve the raw service's errors, clock restrictions and sampling semantics; hosted AOT reports the broker host. Text convenience methods use the existing bounded 32 KiB string helper. The JSON methods take an explicit Buffer; output capacity is checked, negative results preserve the output, and the returned byte count excludes any terminator. They leave the Buffer length unchanged so it can be reused.

```mika
import { System } from @system
import { Buffer } from @buffer

func main() {
    println(System::platform())
    println(System::architecture())
    start = System::monotonic_nanos()
    println(System::sleep_millis(10) == 0)
    println(System::monotonic_nanos() >= start)
    snapshot = Buffer::alloc(32768)
    n = System::snapshot_into(snapshot)
    if n > 0 {
        exact = snapshot.slice(0,n)
        println(exact.to_string())
        exact.free()
    }
    snapshot.free()
}
```

## Native host ABI (opcodes 1400–1411)

These read-only bindings call the target operating system through typed host
adapters, not a guest-supplied raw pointer or arbitrary syscall number. A
platform-specific function on the wrong host returns `-11`. The service
executes in the actual **host broker**; a cross-target PE/ELF or WSL guest
does not change the broker's OS or pointer width. Branch on `system_abi_id()`
before selecting target-specific functions.

| Opcode | Function | Host | Result |
|---|---|---|---|
| 1400 | `system_abi_id()` | all | 1 Windows, 2 macOS, 3 iOS, 4 Android, 5 Linux, 0 other |
| 1401 | `system_pointer_bits()` | all | Host pointer width (bits) |
| 1402 | `system_page_size()` | five above | Win32 GetNativeSystemInfo or POSIX sysconf page size, bytes |
| 1403 | `system_thread_id()` | five above | OS identifier of calling broker thread; not guest task ID |
| 1404 | `win32_allocation_granularity()` | Windows | Allocation granularity in bytes |
| 1405 | `win32_processor_architecture()` | Windows | Native SYSTEM_INFO processor architecture code; e.g. 0 x86, 9 AMD64, 12 ARM64 |
| 1406 | `win32_tick_count_ms()` | Windows | GetTickCount64 uptime milliseconds, not wall time |
| 1407 | `macos_machine_into(offset, capacity)` | macOS | uname machine UTF-8 bytes, count returned |
| 1408 | `ios_machine_into(offset, capacity)` | iOS | uname machine UTF-8 bytes, count returned |
| 1409 | `android_sdk_int()` | Android | Android SDK integer from the read-only build property |
| 1410 | `linux_uid()` | Linux | Real UID of current host process |
| 1411 | `linux_gid()` | Linux | Real GID of current host process |

`-1` invalid arguments or buffer range, `-5` OS error, `-6` insufficient
capacity, `-9` overflow, `-10` invalid encoding, `-11` unsupported host.
Errors do not write partial output. Machine strings have no trailing NUL.
These are a bounded initial ABI surface, not unrestricted Win32, Darwin,
iOS, Android NDK or Linux APIs. Mobile adapters are target-gated; this does
not establish a complete mobile Astra build, standalone AOT backend or
mobile distribution. Standalone AOT does not implement these service calls.

See [the same-source ABI example](../../examples/native/system_abi.mika).

### Advanced native hardware, clocks and kernel information (1412–1429)

| Opcode | Function | Host | Value |
|---|---|---|---|
| 1412 | `win32_qpc_ticks()` | Windows | QueryPerformanceCounter raw ticks |
| 1413 | `win32_qpc_frequency()` | Windows | QueryPerformanceFrequency ticks per second |
| 1414 | `win32_total_physical_memory()` | Windows | GlobalMemoryStatusEx total physical bytes |
| 1415 | `win32_available_physical_memory()` | Windows | GlobalMemoryStatusEx available physical bytes |
| 1416 | `linux_effective_uid()` | Linux | Effective UID |
| 1417 | `linux_effective_gid()` | Linux | Effective GID |
| 1418 | `linux_boottime_ns()` | Linux | CLOCK_BOOTTIME ns, includes suspend |
| 1419–1421 | `linux_load_1m_milli()`, `linux_load_5m_milli()`, `linux_load_15m_milli()` | Linux | getloadavg values × 1000, rounded |
| 1422 | `apple_physical_memory()` | macOS/iOS | sysctl hw.memsize, bytes |
| 1423 | `apple_logical_cpu_count()` | macOS/iOS | sysctl hw.logicalcpu |
| 1424 | `apple_physical_cpu_count()` | macOS/iOS | sysctl hw.physicalcpu |
| 1425 | `apple_uptime_raw_ns()` | macOS/iOS | CLOCK_UPTIME_RAW ns |
| 1426 | `android_boottime_ns()` | Android | CLOCK_BOOTTIME ns, includes suspend |
| 1427 | `android_uid()` | Android | Real UID of the host process |
| 1428 | `android_release_into(offset, capacity)` | Android | Android release version property; UTF-8 byte count |
| 1429 | `android_abi_into(offset, capacity)` | Android | Primary device ABI property; UTF-8 byte count |

QPC ticks are a monotonic counter, not nanoseconds; use the frequency for
conversion and take differences rather than assuming a Unix-epoch origin.
Linux load averages describe runnable/uninterruptible tasks, not CPU usage
percentages. CPU and memory numbers describe the host OS view and may not
reflect container limits or guest budgets. Darwin sysctls are read-only,
size-checked and may be unavailable under target/device restrictions.
Android property output is bounded by the platform legacy property buffer;
absent or too-long values return an error instead of a truncated success.
The Android ABI string is the device's primary ABI property, not the
architecture of the running process.

[Advanced shared ABI example](../../examples/native/system_abi_advanced.mika).

## Real POSIX resource usage

`System::process_usage()` returns a `ProcessUsage` record from getrusage on the current host process: status, user_nanos, kernel_nanos, peak_resident_bytes (maximum RSS converted from OS units), minor_faults, major_faults, voluntary_switches, involuntary_switches, block_inputs and block_outputs. The last six fields are OS counters, not bytes. `System::filesystem_usage(path)` calls statvfs on an explicit absolute path and returns FilesystemUsage: status, block_bytes, total_bytes, free_bytes, available_bytes, total_inodes and available_inodes. No file contents are read. Status 0 means success; on negative status all other fields are zero. Linux, Android, macOS and iOS use POSIX implementations; Windows and other targets return -11 (unsupported). In hosted AOT the measured process is the broker, not the PE/ELF guest.

- `system_process_usage_into(offset,capacity)`: operation 1430 writes exactly 72 bytes containing nine little-endian i64 values (not status), in the stated order.
- `system_filesystem_usage_into(path_offset,path_length,offset,capacity)`: operation 1431 writes 48 bytes containing six i64 values in the stated order. UTF-8 input is limited to 4096 bytes; errors do not modify output.

```mika
import { System, ProcessUsage, FilesystemUsage } from @system
func main() {
    usage = System::process_usage()
    if usage.status == 0 { println(usage.peak_resident_bytes) }
    disk = System::filesystem_usage(System::current_directory())
    if disk.status == 0 { println(disk.available_bytes) }
}
```

## Selecting a photo

With `--services`, check `System::has_image_picker()` before calling `System::pick_image()` or its alias `System::open_gallery()`. Both wait for a single image and return its path or an empty string on cancellation or error. Availability indicates a picker, never blanket permission.

`System::pick_image_into(output)` takes a writable Buffer and returns a UTF-8 byte count. Truncate the buffer to that count on success. Zero means cancellation. Negative codes indicate invalid arguments (-1), host error (-5), insufficient space (-6), unavailable picker (-8), invalid UTF-8 (-10) or access denied (-13).

Windows uses the system file dialog via Windows PowerShell. Linux needs a graphical session and Zenity or KDialog. macOS can use the command-line chooser or NSOpenPanel. iOS and Android require the [native host adapters](../../examples/gallery/README.md). Run the VM on a worker thread. Only the chosen photo is shared. The native adapters return temporary copies, while desktop CLI paths refer to originals.
