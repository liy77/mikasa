# Native time

[Portugues (Brasil)](../pt-br/native-time.md)

The direct Astra compiler supports the named time imports in this guide on
Linux x86-64 ELF and Windows x86-64 PE. Programs execute the operating
system's clocks and sleep primitives directly; there is no embedded Rust
runtime, VM fallback, or synthetic clock.

## Real clocks and sleeps

| Function | Meaning |
| --- | --- |
| now_secs(), now_ms(), now_nanos() | Nonnegative seconds, milliseconds, or nanoseconds since the Unix epoch |
| mono_ms(), mono_nanos() | Milliseconds or nanoseconds from an unspecified monotonic origin |
| sleep_secs(s), sleep_ms(ms), sleep_nanos(ns) | Block the calling thread for at least the requested nonnegative duration |
| iso8601(secs), now_iso() | UTC text YYYY-MM-DDTHH:MM:SSZ, with years 0000 through 9999 |

Linux calls clock_gettime using CLOCK_REALTIME or CLOCK_MONOTONIC, and uses
nanosleep with its interrupted remainder retried. Windows uses
GetSystemTimePreciseAsFileTime (available on Windows 8 or later) for wall
clock readings, QueryPerformanceCounter/QueryPerformanceFrequency for
monotonic clocks, and Sleep with a checked monotonic deadline. Windows
wall readings represent FILETIME's 100 ns units; nanos are a unit, not a
promise that a clock resolves every nanosecond. Sleep may overshoot because
the OS schedules threads. A clock failure, negative sleep, invalid UTC
year, or arithmetic overflow stops the native process. Wall-clock time
can move backwards as system time is adjusted. Do not treat monotonic
values as Unix timestamps or compare origins from unrelated processes.

These operations are safe for separate native workers because they keep
scratch state on each thread's stack. Time is effectful: clock and sleep
calls cannot satisfy a Pure contract. Formatting a supplied timestamp and
checked duration arithmetic are deterministic.

## Concrete typed records

The native library additionally provides three distinct checked records:
Duration (nonnegative i64 nanoseconds), Instant (monotonic reading), and
SystemTime (Unix nanoseconds). Use these named constructors and functions.

| Function | Result |
| --- | --- |
| duration_from_secs(s), duration_from_millis(ms), duration_from_nanos(ns) | Duration |
| duration_as_secs(d), duration_as_millis(d), duration_as_nanos(d) | int, rounded down |
| duration_add(a,b), duration_sub(a,b) | Duration; overflow and negative duration trap |
| instant_now() | Instant |
| instant_elapsed(i), instant_duration_since(later,earlier) | Duration; reversed instants trap |
| instant_add(i,d) | Instant |
| system_time_now() | SystemTime |
| system_time_since_epoch(t), system_time_duration_since(later,earlier) | Duration |
| sleep_duration(d) | void |

Importing Duration, Instant or SystemTime explicitly also enables associated constructors such as Duration::from_millis(60), Instant::now(), and SystemTime::now(), plus their respective as_millis/as_nanos/as_secs, elapsed/duration_since, and since_epoch methods. The same checked free functions remain available with named imports.

The native type representation is a concrete record, not a Rust std::time
ABI. Public operations validate incoming record fields; signed nanosecond
storage limits duration and epoch time to i64::MAX nanoseconds (roughly
292 years, so Unix nanoseconds stop around 2262). Seconds and milliseconds
clock readings use their respective larger range directly.
These concrete record helpers are direct-AOT-specific for now; do not
assume the new exports work in VM/JIT, in Rust-transpiled code, or with
native source locks. The existing Rust/ordinary VM scalar time helpers
remain separate, including their longstanding mono_ms origin and negative
sleep behavior.

## Run the actual native example

```sh
astra native examples/native/time.mika --target windows-x86_64 -o time.exe
# Linux: astra native examples/native/time.mika --target linux-x86_64 -o time
```

The [example](../../examples/native/time.mika) uses typed elapsed time and
real sleep on both supported targets.
