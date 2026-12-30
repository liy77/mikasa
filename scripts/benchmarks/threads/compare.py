#!/usr/bin/env python3
"""Compare two Astra builds on thread, synchronization and code generation fixtures.

Each fixture prints a checksum and the nanoseconds it measured around its own
work. Runs of the two builds alternate, and both must print the same checksum.
"""
import argparse, datetime, hashlib, json, os, platform, statistics, subprocess, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOSTED = {"tasks"}
EXE = ".exe" if os.name == "nt" else ""


def identity(path):
    data = Path(path).read_bytes()
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def run(cmd, timeout):
    start = time.perf_counter_ns()
    out = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    wall = time.perf_counter_ns() - start
    if out.returncode != 0:
        raise RuntimeError(f"{' '.join(map(str, cmd))}: exit {out.returncode}: {out.stderr.strip()}")
    lines = out.stdout.split()
    if len(lines) != 2:
        raise RuntimeError(f"unexpected output {out.stdout!r}")
    return lines[0], int(lines[1]), wall


def cpu():
    if os.name == "nt":
        return platform.processor()
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.machine()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--before", required=True, help="baseline astra executable")
    p.add_argument("--after", required=True, help="new astra executable")
    p.add_argument("--before-revision", default="not recorded")
    p.add_argument("--after-revision", default="not recorded")
    p.add_argument("--build-flags", default="not recorded")
    p.add_argument("--samples", type=int, default=7)
    p.add_argument("--warmup", type=int, default=1)
    p.add_argument("--only", nargs="*")
    p.add_argument("--timeout", type=int, default=120)
    p.add_argument("--output")
    a = p.parse_args()
    builds = {"before": str(Path(a.before).resolve()), "after": str(Path(a.after).resolve())}
    receipt = {
        "benchmark": "native-threads-codegen-ab",
        "date": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
        "os": platform.platform(),
        "cpu": cpu(),
        "logical_cpus": os.cpu_count(),
        "method": "Each fixture times its own work with mono_nanos. Builds alternate and swap order on every sample. Checksums must match.",
        "samples": a.samples,
        "warmup": a.warmup,
        "build_flags": a.build_flags,
        "compilers": {
            "before": {"revision": a.before_revision, **identity(builds["before"])},
            "after": {"revision": a.after_revision, **identity(builds["after"])},
        },
        "workloads": {},
    }
    failed = False
    with tempfile.TemporaryDirectory(prefix="mikasa-ab-") as tmp:
        for src in sorted(HERE.glob("*.mika")):
            name = src.stem
            if a.only and name not in a.only:
                continue
            entry = {"source": identity(src)}
            receipt["workloads"][name] = entry
            try:
                cmds = {}
                for side, astra in builds.items():
                    if name in HOSTED:
                        cmds[side] = [astra, "native-services", str(src)]
                        entry[side] = {"command": "astra native-services FILE", "executable": "not applicable (hosted run)"}
                    else:
                        exe = str(Path(tmp) / f"{name}-{side}{EXE}")
                        subprocess.run([astra, "native", str(src), "-o", exe], check=True, capture_output=True, text=True)
                        cmds[side] = [exe]
                        entry[side] = {"command": "astra native FILE -o OUT", "executable": identity(exe)}
                    entry[side]["ns"] = []
                    entry[side]["wall_ns"] = []
                checks = set()
                for i in range(a.warmup + a.samples):
                    for side in (["before", "after"] if i % 2 == 0 else ["after", "before"]):
                        check, ns, wall = run(cmds[side], a.timeout)
                        checks.add(check)
                        if i >= a.warmup:
                            entry[side]["ns"].append(ns)
                            entry[side]["wall_ns"].append(wall)
                if len(checks) != 1:
                    raise RuntimeError(f"checksums differ: {sorted(checks)}")
                entry["checksum"] = checks.pop()
                for side in builds:
                    entry[side]["median_ns"] = int(statistics.median(entry[side]["ns"]))
                    entry[side]["median_wall_ns"] = int(statistics.median(entry[side]["wall_ns"]))
                b, c = entry["before"]["median_ns"], entry["after"]["median_ns"]
                entry["speedup"] = round(b / c, 3)
                print(f"{name:18} {b/1e6:10.2f} ms -> {c/1e6:10.2f} ms  {b/c:7.2f}x", flush=True)
            except (RuntimeError, subprocess.SubprocessError) as e:
                failed = True
                entry["error"] = f"{e} {getattr(e, 'stderr', '') or ''}".strip()
                print(f"{name:18} ERROR {entry['error']}", flush=True)
    if a.output:
        Path(a.output).write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8", newline="\n")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
