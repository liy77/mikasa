# Managed native system service ABI (700–712)

[English](../en/native_services_system.md)

Referência técnica do ABI compartilhado pelo VM, JIT e AOT hospedado. Consulte o [guia em português](native-services.md) para execução, banco binário, limites e exemplos; os identificadores e descritores abaixo são mantidos iguais ao contrato do runtime.

This service is designed for Astra backends which wire the common native
gateway. It does not change direct freestanding Astra clock implementations.
Each SystemState captures a monotonic origin when created. An instance should
belong to the program, not individual workers, so timestamps share an origin.
The service performs no global environment, process, or working-directory
mutations.

| Operation | Four i64 arguments | Success |
|---|---|---|
| 700 wall_ns | 0, 0, 0, 0 | Unix epoch nanoseconds |
| 701 wall_ms | 0, 0, 0, 0 | Unix epoch milliseconds |
| 702 mono_ns | 0, 0, 0, 0 | monotonic nanoseconds since state creation |
| 703 mono_ms | 0, 0, 0, 0 | monotonic milliseconds since state creation |
| 704 sleep_ns | nanoseconds, 0, 0, 0 | 0 |
| 705 sleep_ms | milliseconds, 0, 0, 0 | 0 |
| 706 process_id | 0, 0, 0, 0 | actual host process ID |
| 707 available_parallelism | 0, 0, 0, 0 | OS-reported logical parallelism, at least 1 |
| 708 current_dir | destination offset, capacity, 0, 0 | bytes written |
| 709 temp_dir | destination offset, capacity, 0, 0 | bytes written |
| 710 current_exe | destination offset, capacity, 0, 0 | bytes written |
| 711 platform | destination offset, capacity, 0, 0 | bytes written |
| 712 architecture | destination offset, capacity, 0, 0 | bytes written |

Wall time uses the host SystemTime, is neither guaranteed monotonic nor
immune to clock adjustment; times before the Unix epoch and positive values
outside i64 return -9. Milliseconds truncate sub-millisecond fractions.
Monotonic time uses host Instant and represents elapsed time since state
creation, never an epoch timestamp. Sleep uses the host thread sleep and
blocks the invoking thread; scheduling may cause oversleep. Individual sleep
calls accept 0 through 60,000 milliseconds or 60,000,000,000 nanoseconds
inclusive. Larger durations and negative durations are rejected before sleep.
Repeated calls may of course sleep longer in total.

Process ID and executable path refer to the actual process hosting the
service, not necessarily the source program or VM artifact. Parallelism is
the host runtime's best estimate, not a promise that many logical CPUs are
currently idle. The platform and architecture values are Rust's host strings
(e.g. windows, linux, x86_64, aarch64).

String outputs use checked byte offsets in the common bank with strict UTF-8,
no terminating NUL, and return the number of bytes written; no modification
on buffer failure. Nonrepresentable path strings return -10, not lossy text.
The current and temp directory are looked up on demand, and no directories
are created. Temporary directory refers to the real host's environment,
not a logical environment overlay from another service.

Expected failures return negative i64 codes: -1 invalid arguments (including
nonzero reserved arguments), duration or range; -5 host OS failure; -6 output
capacity too small; -9 overflow or time before Unix epoch; -10 non-UTF-8 path.
Unassigned operations return a runtime error rather than silently succeeding.

Standalone unit tests use the real host clocks, sleeping thread, paths,
process IDs, available parallelism and bounds checks. They also test invalid
UTF-8 paths on Unix. Gateway-specific parity tests belong to the caller.
