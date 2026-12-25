#!/usr/bin/env python3
"""Pair current managed Buffer kernel with an exact source baseline.

The same optimized Rust harness imports each production Buffer allocator. Only
its timed in-process work is recorded (no process startup, AOT broker, or guest
compilation). Every iteration verifies offsets, size, liveness and zeroization.
"""
import argparse
import hashlib
import json
import math
import os
import pathlib
import platform
import statistics
import subprocess
import tempfile
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parents[2]
ALLOCATOR = pathlib.Path("crates/astra-vm/src/native_services/buffer.rs")
HARNESS = pathlib.Path("scripts/native_buffer_benchmark.rs")


def run(*argv, **kwargs):
    return subprocess.check_output(argv, cwd=ROOT, **kwargs)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def cpu_model():
    if os.name == "nt":
        import winreg
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
            return winreg.QueryValueEx(key, "ProcessorNameString")[0].strip()
    try:
        for line in pathlib.Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                return line.partition(":")[2].strip()
    except OSError:
        pass
    return platform.processor()


def summary(samples):
    return {
        "median_ms": statistics.median(samples),
        "p95_ms": sorted(samples)[math.ceil(0.95 * len(samples)) - 1],
        "samples_ms": samples,
    }


def build(folder, module, harness):
    src = folder / ALLOCATOR
    bench = folder / HARNESS
    src.parent.mkdir(parents=True)
    bench.parent.mkdir(parents=True)
    src.write_bytes(module)
    bench.write_bytes(harness)
    binary = folder / ("bench.exe" if os.name == "nt" else "bench")
    subprocess.run(["rustc", "--edition=2021", "-O", str(bench), "-o", str(binary)], check=True, cwd=ROOT)
    return binary


def trial(binary, case, rounds):
    elapsed, checksum = run(str(binary), case, str(rounds), text=True).strip().split()
    return float(elapsed), int(checksum)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", default="04c7539b17821f0389678fa8665676cc6f12ea2f")
    parser.add_argument("--samples", type=int, default=16)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--output", type=pathlib.Path)
    args = parser.parse_args()
    if min(args.samples, args.rounds, args.warmup) < 1:
        parser.error("samples, rounds and warmup must be positive")
    old = run("git", "show", f"{args.baseline}:{ALLOCATOR.as_posix()}")
    new = (ROOT / ALLOCATOR).read_bytes()
    harness = (ROOT / HARNESS).read_bytes()
    result = {
        "recorded_at": datetime.now(timezone.utc).isoformat(),
        "scope": "in-process allocator kernel; not end-to-end or a Rust/other-language comparison",
        "baseline_revision": run("git", "rev-parse", args.baseline, text=True).strip(),
        "baseline_allocator_sha256": digest(old),
        "current_allocator_sha256": digest(new),
        "harness_sha256": digest(harness),
        "platform": platform.platform(),
        "cpu": cpu_model(),
        "logical_cpus": os.cpu_count(),
        "host_isolation": "shared machine, no affinity restriction",
        "rustc": run("rustc", "--version", text=True).strip(),
        "samples": args.samples,
        "warmup_pairs": args.warmup,
        "rounds_per_sample": args.rounds,
        "workloads": {},
    }
    with tempfile.TemporaryDirectory(prefix="mika-buffer-bench-") as temp:
        binaries = {"baseline": build(pathlib.Path(temp) / "before", old, harness),
                    "optimized": build(pathlib.Path(temp) / "after", new, harness)}
        result["executables"] = {name: {"bytes": path.stat().st_size, "sha256": digest(path.read_bytes())} for name, path in binaries.items()}
        for case in ("dense", "fragmented"):
            results = {name: [] for name in binaries}
            expected = None
            for sample in range(args.warmup + args.samples):
                # ABBA alternation controls order; all outputs are validated.
                order = list(binaries) if sample % 2 == 0 else list(reversed(binaries))
                for name in order:
                    timing, checksum = trial(binaries[name], case, args.rounds)
                    if expected is None:
                        expected = checksum
                    assert checksum == expected, (name, case, checksum, expected)
                    if sample >= args.warmup:
                        results[name].append(timing)
            result["workloads"][case] = {"checksum": expected, **{k: summary(v) for k, v in results.items()}}
    data = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(data, encoding="utf-8", newline="\n")
    print(data, end="")


if __name__ == "__main__":
    main()
