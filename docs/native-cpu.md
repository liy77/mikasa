# CPU information and affinity (@cpu)

[English](en/native-cpu.md) · [Português (Brasil)](pt-br/native-cpu.md)

The CPU library exposes real host CPU counters, processor metadata, runtime
architecture/features and calling-thread affinity. It uses sysinfo and narrow,
checked native Windows/Linux OS calls, not synthetic readings, shell commands
or Rust transpilation. Import raw functions or the static `Cpu` class from
`@cpu`, and `Buffer` from `@buffer`. There is one CPU sampling state per
execution, created lazily. The class needs no instance, handle or raw offsets.

Host CPU information runs in Astra VM, checked owned source, Cranelift JIT
(requires jit) and hosted PE/ELF AOT through the shared runtime. Hosted AOT
reports the **broker host** CPU, including when --wsl runs an ELF guest; it
must not pin the broker and pretend to pin the guest. Affinity operations are
therefore explicitly disabled in hosted AOT. Freestanding AOT does not run
this broker service. CPU affinity is available only where the current host OS
can be queried and restored reliably: Linux and single-processor-group
Windows, in the interpreter/owned/JIT execution thread. macOS and other
unsupported affinity hosts return unsupported rather than fake pinning.
Windows and Linux service paths were tested; macOS/mobile were not validated.

```sh
astra run examples/native/cpu_services.mika
astra run --owned examples/native/cpu_services.mika
astra jit examples/native/cpu_services.mika
astra native-services examples/native/cpu_services.mika
```

## Usage, topology and feature detection

A logical CPU **sample index** is an entry in sysinfo's current CPU table,
not an affinity processor ID. Logical and physical counts describe the
OS-reported topology; available parallelism is the runtime's estimate of
available logical parallelism (which can reflect affinity, quotas and
restrictions). Package/socket, cache, NUMA and per-core hardware feature maps
are not exposed by this API. The CPU row includes sample_index, name, brand,
vendor_id, frequency_mhz and usage_basis_points, with null for absent readings.
CPU frequency is OS-reported MHz, not guaranteed instantaneous clock or
overclock speed. An unavailable frequency is -11, never a fabricated number.

Usage is computed by sysinfo from successive real samples. The first sample
establishes a baseline; call refresh after the OS-specific
MINIMUM_CPU_UPDATE_INTERVAL. refresh returns -12 if the interval has not
elapsed. Cpu::sample() retries at 50 ms intervals (at most 40 sleeps,
approximately two seconds plus work), returning the first non--12 status.
It uses the real host sleep; no busy wait or synthetic utilization. Usage
basis points are 0–10000 inclusive (3550 = 35.50%); before a valid sample
usage returns -12 and appears as null in JSON. Refresh updates the stored
snapshot; getters do not manufacture new samples. The snapshot contains host
and runtime architecture, counts, global usage, readiness, minimum interval,
feature array and the complete CPU table.

The feature list is a bounded set of positive runtime feature detections, not
an exhaustive CPUID dump or per-core map. x86/x86-64 tests SSE family, AVX,
AVX2, AVX512F/BW/VL, FMA, AES, PCLMULQDQ, POPCNT, BMI1/2, LZCNT, ADX,
RDRAND, RDSEED and SHA with Rust's runtime feature detection. AArch64 queries
FP, NEON, AES, SHA2, CRC, LSE, DOTPROD and SVE where compiled. Other architectures
have an empty detected-feature list. Absence means not reported by this
detector, not necessarily impossible hardware support.

### Example: real sample and JSON snapshot

```mika
import { Cpu } from @cpu
import { Buffer } from @buffer

func main() {
    println(Cpu::logical_count())
    println(Cpu::physical_count())
    println(Cpu::available_parallelism())
    if Cpu::sample() == 0 {
        println(Cpu::usage_bps())
        println(Cpu::core_usage_bps(0))
    }
    snapshot = Buffer::alloc(262144)
    if Cpu::snapshot(snapshot) >= 0 {
        println(snapshot.to_string())
    }
    snapshot.free()
}
```

## Thread affinity policy

Query only the current service thread and the host process mask (Windows) or
the host process's main-thread mask (Linux). Linux has per-thread affinity,
not one common process-wide mask. The returned list holds actual OS logical
CPU IDs in signed little-endian i64 words; it is not the CPU metadata index.
The managed facade can read a list through Buffer, or first_allowed_core()
returns a real eligible CPU ID directly.

pin(id) and set_affinity(ids) only select an explicit subset of the calling
thread's original mask for this execution. No arbitrary target process or
thread ID, no process-wide mutation, no realtime/priority change, no clock
or voltage control. Duplicates, negative IDs, empty lists and lists over
1024 IDs are rejected; IDs outside the saved mask return -3. The service
verifies the actual OS mask after change; it does not silently accept an
OS-truncated subset. On verification failure it attempts to rollback to the
previous mask and returns -5. restore_affinity() restores the original mask
and verifies it; when the same thread destroys the state it also attempts
best-effort restoration. Explicit restore is recommended because external
cpuset/permission changes can make an old mask impossible to restore.
If the execution migrates to a different host thread after pinning, affinity
calls fail unsupported rather than modifying a different thread.
New OS threads may inherit affinity under normal OS scheduling rules.

Windows uses documented GetThreadGroupAffinity, SetThreadGroupAffinity and
GetProcessAffinityMask only when the OS reports a single processor group.
Multiple groups are unsupported because restoring one group mask could lose
cross-group scheduling on Windows 11. Linux uses sched_getaffinity and
sched_setaffinity for the calling thread; extremely large kernel masks that
cannot fit libc cpu_set_t return an OS error. See [Windows processor groups](https://learn.microsoft.com/en-us/windows/win32/procthread/processor-groups),
[SetThreadGroupAffinity](https://learn.microsoft.com/en-us/windows/win32/api/processtopologyapi/nf-processtopologyapi-setthreadgroupaffinity)
and [Linux affinity calls](https://man7.org/linux/man-pages/man2/sched_getaffinity.2.html).
Hosted AOT and unsupported platform affinity queries/mutations fail with
-13, and affinity_supported() is 0. This avoids confusing the broker's CPU
mask with that of the guest.

### Example: explicitly select and restore one eligible CPU

```mika
import { Cpu } from @cpu

func main() {
    if Cpu::affinity_supported() == 1 {
        id = Cpu::first_allowed_core()
        if id >= 0 {
            status = Cpu::pin(id)
            println(status)
            if status == 0 {
                // Work on the chosen CPU; restore before returning.
                println(Cpu::first_allowed_core())
            }
            println(Cpu::restore_affinity())
        }
    } else {
        println("Affinity control unavailable in this execution mode.")
    }
}
```

## Managed class API

All methods are static. Integer methods return the value/status directly.
Buffer methods return bytes written and truncate the output on success,
leave the Buffer unchanged on a service error. Text/JSON is strict UTF-8,
affinity output is binary signed i64 LE. Free each Buffer; the CPU has no
independent handle to close.

| Cpu method | Result |
|---|---|
| refresh(), sample() | Nonblocking refresh or bounded waiting for a real usage sample |
| logical_count(), physical_count(), available_parallelism() | Counts |
| usage_bps(), core_usage_bps(index), core_frequency_mhz(index) | Usage or reported frequency |
| core_name(index, Buffer), core_brand(index, Buffer), core_vendor(index, Buffer) | UTF-8 metadata |
| architecture(Buffer), features(Buffer) | Runtime architecture / feature JSON |
| snapshot(Buffer), core(index, Buffer) | Complete CPU snapshot / one CPU JSON |
| thread_affinity(Buffer), process_affinity(Buffer) | Actual affinity IDs |
| first_allowed_core() | First eligible CPU ID, or negative error |
| pin(id), set_affinity(ids: Vec<int>), restore_affinity() | Calling-thread selection and restore |
| affinity_supported() | 1 supported, 0 unsupported or negative OS error |

## Complete raw API

| Op | Signature (returns int) | Success |
|---|---|---|
| 940 | `cpu_refresh()` | Refresh sample, 0 when a new usage sample is ready; otherwise -12 |
| 941 | `cpu_logical_count()` | Host logical CPU count |
| 942 | `cpu_physical_count()` | OS physical core count, or -11 |
| 943 | `cpu_available_parallelism()` | Available logical parallelism for the calling service process/thread |
| 944 | `cpu_global_usage_bps()` | Global CPU usage in basis points |
| 945 | `cpu_core_usage_bps(index: int)` | Indexed logical CPU usage in basis points |
| 946 | `cpu_core_frequency_mhz(index: int)` | Indexed CPU frequency in MHz, or -11 |
| 947 | `cpu_core_name(index: int, offset: int, capacity: int)` | Indexed logical CPU name bytes |
| 948 | `cpu_core_brand(index: int, offset: int, capacity: int)` | CPU brand bytes |
| 949 | `cpu_core_vendor(index: int, offset: int, capacity: int)` | CPU vendor ID bytes |
| 950 | `cpu_architecture(offset: int, capacity: int)` | Runtime architecture bytes |
| 951 | `cpu_features_json(offset: int, capacity: int)` | JSON array of runtime-detected features |
| 952 | `cpu_snapshot_json(offset: int, capacity: int)` | JSON snapshot of topology, sampled usage and CPU features |
| 953 | `cpu_core_json(index: int, offset: int, capacity: int)` | JSON for one logical CPU metadata row |
| 954 | `cpu_thread_affinity(offset: int, capacity: int)` | Calling thread affinity IDs as signed LE i64 words; byte count |
| 955 | `cpu_process_affinity(offset: int, capacity: int)` | Host process mask (Windows), host main-thread mask (Linux); byte count |
| 956 | `cpu_pin(core_id: int)` | Pin calling thread to one allowed OS CPU ID; 0 |
| 957 | `cpu_set_affinity(ids: int, count: int)` | Set calling thread to count unique LE i64 IDs from bank; 0 |
| 958 | `cpu_restore_affinity()` | Restore original calling-thread mask; 0 |
| 959 | `cpu_affinity_supported()` | 1 supported, 0 explicitly unsupported, negative error |

## Error codes and limits

| Value | Meaning |
|---|---|
| -1 | Invalid range, index, count or reserved argument |
| -3 | Permission denied or CPU ID outside original eligible mask |
| -5 | OS affinity/parallelism failure or mask verification failed |
| -6 | Output buffer too small; bank unchanged |
| -9 | Numeric or service limit exceeded |
| -11 | CPU/metadata reading unavailable |
| -12 | Usage sample not ready or refresh interval not elapsed |
| -13 | Affinity unsupported (including hosted AOT), or execution has moved threads |

Unknown operations trap. The direct area is bounded to 1 MiB and the managed
Buffer pool to 31 MiB. Outputs explicitly report byte length; no trailing
NUL is written. The CPU service does not enumerate arbitrary processes or
change clock rates, voltages, boot configuration, priority or system affinity.
Use trusted programs; the guarded execution and Pure contracts do not grant
these native service effects. See [shared services](native-services.md).

### Query one CPU feature

`Cpu::has_feature(name)` uses actual runtime detection on x86/x86-64/AArch64 without parsing JSON. Returns 1 if available, 0 for a recognized but unavailable feature, -1 for invalid names, -13 for unsupported architecture. Accepted names: sse, sse2, sse3, ssse3, sse4.1, sse4.2, popcnt, aes, pclmulqdq, avx, avx2, fma, bmi1, bmi2, lzcnt, adx, rdrand, rdseed, sha, avx512f, avx512bw, avx512vl, fp, neon, sha2, crc, lse, dotprod and sve. The query describes the host, not the guest architecture.

`cpu_has_feature(offset,size)` (operation 1432) accepts a 1–32-byte ASCII feature name at the bank offset and returns the same status.

```mika
import { Cpu } from @cpu
func main() {
    if Cpu::has_feature("avx2") == 1 { println("AVX2") }
}
```
