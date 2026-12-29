# @system — managed platform classes

[Português (Brasil)](../pt-br/system-platform-classes.md) · [Raw system API](native_services_system.md).

These are read-only native OS queries surfaced as static Mikasa classes.
The shared service broker queries the actual running host. No OS pointers,
kernel handles or arbitrary system calls are exposed. Native service-backed
AOT builds real PE/ELF code on the supported Windows/Linux hosts and brokers
those operations; freestanding AOT does not provide these classes. VM, owned
VM and optional JIT use the same service dispatcher. Generated Rust uses actual
Rust OS/FFI APIs separately. macOS/iOS/Android toolchain exposure is not the
same as verified end-to-end deployment to those platforms.

```mika
import { System, Win32, Linux } from @system
func main() {
    println(System::page_size())
    if System::is_linux() {
        println(Linux::effective_uid())
    }
    if Win32::supported() {
        println(Win32::allocation_granularity())
    }
}
```

## Shared System identity

| Static method | Meaning |
| --- | --- |
| `abi_id()` | 1 Windows, 2 macOS, 3 iOS, 4 Android, 5 Linux, 0 unknown |
| `pointer_bits()` | Host pointer width |
| `page_size()` | OS page size in bytes |
| `thread_id()` | Calling host thread ID, not a guest task ID |
| `is_windows()`, `is_macos()`, `is_ios()`, `is_android()`, `is_linux()` | Exact host ABI checks |

Each platform class also offers `supported()`, equivalent to its exact
ABI check. The class being importable is not a claim that it is supported
on the running OS.

## Win32

`allocation_granularity()` bytes; `processor_architecture()` native Windows
numeric architecture; `tick_count_millis()` system elapsed milliseconds;
`qpc_ticks()` performance counter ticks; `qpc_frequency()` ticks/second;
`total_physical_memory()` and `available_physical_memory()` bytes.

## Linux

`uid()`, `gid()`, `effective_uid()`, `effective_gid()` are numeric host
process identities; `boot_time_nanos()` is elapsed boot-clock nanoseconds,
not a Unix timestamp; `load1m_milli()`, `load5m_milli()`, `load15m_milli()`
are load averages multiplied by 1000, not percent CPU.

## MacOS and IOS

Both classes expose `machine()`, `machine_into(output: Buffer)`,
`physical_memory()`, `logical_cpu_count()`, `physical_cpu_count()`,
and `uptime_raw_nanos()`. The machine string is the bounded machine
architecture identifier from uname, not an Apple marketing device name.
The latter four use the shared Apple query operations but the class itself
requires its specific OS: `MacOS` on macOS, `IOS` on iOS.

## Android

`sdk_int()` is the Android SDK level; `boot_time_nanos()` is elapsed boot
clock nanoseconds; `uid()` is the calling process UID; `release()` and
`abi()` expose bounded OS release and primary ABI strings.
`release_into(output: Buffer)` and `abi_into(output: Buffer)` give explicit
status rather than returning an empty string.

## Errors and text

Scalar and Into operations preserve the native signed status: negative
values denote errors, including `-11` on the wrong platform, `-5` OS
error, `-6` insufficient output, `-9` limit, `-10` encoding, `-1` invalid
argument. A nonnegative Into result gives the written byte count; truncate
the buffer to that count before reading. Convenience text methods return
empty on error or lack of a value. Use Into methods when the cause
matters. The older System text conveniences now likewise return empty
instead of trying to truncate a Buffer with a negative size.

[Cross-host fixture](../../examples/native/system_platform_classes.mika)
checks host identity, live queries on the matching platform and the
explicit wrong-target statuses.
