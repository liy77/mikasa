# @system — managed platform classes

[Português (Brasil)](../pt-br/system-platform-classes.md) · [Raw system API](native_services_system.md).

These are read-only native OS queries surfaced as static Mikasa classes.
The shared service broker queries the actual running host. No OS pointers,
kernel handles or arbitrary system calls are exposed. Native service-backed
AOT builds real PE/ELF code on the supported Windows/Linux hosts and brokers
those operations; freestanding AOT does not provide these classes. VM, owned
VM and optional JIT use the same service dispatcher. Precise uses actual
Rust OS/FFI APIs separately. macOS/iOS/Android toolchain exposure is not the
same as verified end-to-end deployment to those platforms.

```mika
import { System, Win32, Linux } from @system
func main() {
    println(System::pageSize())
    if System::isLinux() {
        println(Linux::effectiveUid())
    }
    if Win32::supported() {
        println(Win32::allocationGranularity())
    }
}
```

## Shared System identity

| Static method | Meaning |
| --- | --- |
| `abiId()` | 1 Windows, 2 macOS, 3 iOS, 4 Android, 5 Linux, 0 unknown |
| `pointerBits()` | Host pointer width |
| `pageSize()` | OS page size in bytes |
| `threadId()` | Calling host thread ID, not a guest task ID |
| `isWindows()`, `isMacOS()`, `isIOS()`, `isAndroid()`, `isLinux()` | Exact host ABI checks |

Each platform class also offers `supported()`, equivalent to its exact
ABI check. The class being importable is not a claim that it is supported
on the running OS.

## Win32

`allocationGranularity()` bytes; `processorArchitecture()` native Windows
numeric architecture; `tickCountMillis()` system elapsed milliseconds;
`qpcTicks()` performance counter ticks; `qpcFrequency()` ticks/second;
`totalPhysicalMemory()` and `availablePhysicalMemory()` bytes.

## Linux

`uid()`, `gid()`, `effectiveUid()`, `effectiveGid()` are numeric host
process identities; `bootTimeNanos()` is elapsed boot-clock nanoseconds,
not a Unix timestamp; `load1mMilli()`, `load5mMilli()`, `load15mMilli()`
are load averages multiplied by 1000, not percent CPU.

## MacOS and IOS

Both classes expose `machine()`, `machineInto(output: Buffer)`,
`physicalMemory()`, `logicalCpuCount()`, `physicalCpuCount()`,
and `uptimeRawNanos()`. The machine string is the bounded machine
architecture identifier from uname, not an Apple marketing device name.
The latter four use the shared Apple query operations but the class itself
requires its specific OS: `MacOS` on macOS, `IOS` on iOS.

## Android

`sdkInt()` is the Android SDK level; `bootTimeNanos()` is elapsed boot
clock nanoseconds; `uid()` is the calling process UID; `release()` and
`abi()` expose bounded OS release and primary ABI strings.
`releaseInto(output: Buffer)` and `abiInto(output: Buffer)` give explicit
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
