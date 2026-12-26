# Native managed Buffer allocator benchmark

[Português (Brasil)](../pt-br/native-buffer-allocator-performance.md)

The shared VM, JIT and hosted AOT runtime uses the same managed Buffer allocator. In revision `04c7539`, every allocation rebuilt and sorted all live nonempty regions. The updated implementation keeps coalesced free intervals and a contiguous free suffix, while preserving lowest-address first fit, monotonic handles, exact zero-length behavior, zeroization on allocation/free/truncation, and the same 4096-handle / 512 KiB pool limits in this historical measurement. The harness keeps this capacity fixed to compare allocator strategy rather than the current bank size.

## Reproducible paired release measurement

Windows 11 x86-64, AMD Ryzen 7 5700G with Radeon Graphics, 16 logical CPUs, Rust 1.95.0. The same `rustc --edition=2021 -O` harness imports the actual old/current production Rust modules, checks offsets, liveness, lengths, zeroized memory, and compares identical checksums. Three warmup pairs and 16 alternating samples per workload, four iterations per sample; elapsed time is divided by four. Shared host, no CPU affinity restriction; p95 is the nearest-rank percentile. This test measures the allocator kernel, not CLI startup, source compilation, guest code generation, AOT host/guest IPC, or a different language implementation.

| Workload | Before median / p95 (ms) | After median / p95 (ms) | Median speedup |
| --- | ---: | ---: | ---: |
| Dense (4096 64-byte managed buffers allocated/freed) | 58.626 / 73.429 | 2.226 / 2.437 | 26.34× |
| Fragmented (1024 16-byte holes; 32-byte requests then exact-size hole reuse) | 52.802 / 64.829 | 4.901 / 5.960 | 10.77× |

Raw samples, source hashes and metadata: [native-buffer-allocator.json](../benchmarks/native-buffer-allocator.json).

```sh
python scripts/benchmarks/bench_native_buffer.py --samples 16 --rounds 4 --warmup 3 --output buffer-results.json
```

Do not generalize these ratios to entire programs, other sizes or competing allocators. The full host/guest service call still incurs transport overhead. The differential regression exercises 6000 deterministic allocation, free, and truncate operations against the previous sorted first-fit behavior, plus explicit fragmentation, capacity, stale handles and zeroization; the [Mikasa fixture](../../examples/native/buffer_allocator.mika) tests the public class across supported routes.
