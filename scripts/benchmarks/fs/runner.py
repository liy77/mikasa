#!/usr/bin/env python3
"""Measure bounded ASCII-file reads on Linux; compare output byte for byte."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import shutil
import signal
import statistics
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
TOOLS = ("mikasa", "blood", "rust", "c")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def run(args, cwd, env=None, timeout=120):
    # This Linux-only runner uses a blocking pipe drain and waitpid. Python's
    # communicate(timeout=...) can switch the final child reap to a sleep/
    # polling loop, quantizing sub-millisecond process times by ~1 ms.
    # Enforce the same wall deadline with SIGALRM, without polling the child.
    def expired(_signum, _frame):
        raise subprocess.TimeoutExpired(args, timeout)

    previous = signal.signal(signal.SIGALRM, expired)
    try:
        with subprocess.Popen(args, cwd=cwd, env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE) as child:
            signal.setitimer(signal.ITIMER_REAL, timeout)
            try:
                stdout, stderr = child.communicate()
            except BaseException:
                child.kill()
                child.communicate()
                raise
            finally:
                signal.setitimer(signal.ITIMER_REAL, 0)
            result = subprocess.CompletedProcess(args, child.returncode, stdout, stderr)
    finally:
        signal.signal(signal.SIGALRM, previous)
    if result.returncode:
        raise RuntimeError(f"{args}: {result.returncode}: {result.stderr.decode(errors='replace')}")
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--astra", required=True)
    ap.add_argument("--blood", required=True)
    ap.add_argument("--rustc", default="rustc")
    ap.add_argument("--cc", default="cc")
    ap.add_argument("--baseline", type=Path, help="optional previously built Mikasa executable for a paired comparison")
    ap.add_argument("--warmup", type=int, default=3)
    ap.add_argument("--samples", type=int, default=20)
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        ap.error("Linux x86-64 required")
    if args.warmup < 1 or args.samples < 5:
        ap.error("at least one warmup and five samples required")
    tools = {}
    for name, cmd in (("mikasa", args.astra), ("blood", args.blood),
                      ("rust", args.rustc), ("c", args.cc)):
        path = shutil.which(cmd)
        if path is None:
            ap.error(f"missing {name}: {cmd}")
        tools[name] = str(Path(path).absolute())
    env = os.environ.copy()
    env.update(LC_ALL="C", BLOOD_OBJ_CACHE="0")
    data = (b"Mikasa FS benchmark 0123456789\n" * 200)[:4096]
    expected = b"409600\n" + data
    with tempfile.TemporaryDirectory(prefix="mikasa-fs-bench-") as tmp:
        root = Path(tmp)
        (root / "input.txt").write_bytes(data)
        project = root / "blood"
        project.mkdir()
        (project / "package.blood").write_text('Package { name: "fs-bench", entry: "bench.main" }\n')
        shutil.copy(HERE / "read.blood", project / "main.blood")
        commands = {
            "mikasa": [tools["mikasa"], "build", "--native", "--target", "linux-x86_64", str(HERE / "read.mika"), "-o", str(root / "mikasa")],
            "blood": [tools["blood"], "build", "--release", "--opt", "3", "--lto", "off", "-o", str(root / "blood-bin")],
            "rust": [tools["rust"], "--edition=2021", "-C", "opt-level=3", str(HERE / "read.rs"), "-o", str(root / "rust")],
            "c": [tools["c"], "-std=c11", "-O3", str(HERE / "read.c"), "-o", str(root / "c")],
        }
        binary = {name: root / ("blood-bin" if name == "blood" else name) for name in TOOLS}
        for name in TOOLS:
            run(commands[name], project if name == "blood" else root, env)
            result = run([str(binary[name])], root, env)
            if result.stdout != expected or result.stderr:
                raise RuntimeError(f"{name}: output differs from oracle or stderr is not empty")
        names = list(TOOLS)
        if args.baseline:
            # Executables must reside on the same filesystem as the other
            # products: WSL /mnt/c process startup can otherwise dominate.
            binary["baseline"] = root / "baseline"
            shutil.copy2(args.baseline.resolve(strict=True), binary["baseline"])
            result = run([str(binary["baseline"])], root, env)
            if result.stdout != expected or result.stderr:
                raise RuntimeError("baseline: output differs from oracle or stderr is not empty")
            names.append("baseline")
        samples = {name: [] for name in names}
        rng = random.Random(20261225)
        for iteration in range(args.warmup + args.samples):
            order = list(names)
            rng.shuffle(order)
            for name in order:
                start = time.perf_counter_ns()
                result = run([str(binary[name])], root, env)
                elapsed = (time.perf_counter_ns() - start) / 1e6
                if result.stdout != expected or result.stderr:
                    raise RuntimeError(f"{name}: output differs during measurement")
                if iteration >= args.warmup:
                    samples[name].append(elapsed)
        receipt = {
            "description": "101 open/read/close operations on one warm-cache 4096-byte ASCII regular file; whole final output verified each run. Wall time includes process startup and stdout capture; compilation excluded. C accepts ASCII only, not general UTF-8.",
            "platform": platform.platform(),
            "process_wait": "blocking pipe drain and waitpid; SIGALRM enforces 120-second subprocess deadline without polling",
            "cpu": next((x.partition(':')[2].strip() for x in Path('/proc/cpuinfo').read_text().splitlines() if x.startswith('model name')), 'unknown'),
            "cpu_affinity": sorted(os.sched_getaffinity(0)),
            "warmup": args.warmup, "samples": args.samples,
            "input_sha256": sha(data), "output_sha256": sha(expected),
            "source_sha256": {name: sha((HERE / ("read." + ext)).read_bytes()) for name, ext in zip(TOOLS, ("mika", "blood", "rs", "c"))},
            "versions": {name: {"description": run([path, "--help" if name == "mikasa" else "--version"], root, env).stdout.decode(errors="replace").strip().splitlines()[0], "sha256": sha(Path(path).read_bytes())} for name, path in tools.items()},
            "executables": {name: {"size": binary[name].stat().st_size, "sha256": sha(binary[name].read_bytes())} for name in names},
            "commands": {name: [Path(x).name if x.startswith("/") else x for x in command] for name, command in commands.items()},
            "timings": {name: {"median_ms": statistics.median(times), "p95_ms": sorted(times)[math.ceil(.95 * len(times)) - 1], "samples_ms": times} for name, times in samples.items()},
        }
        # rustc can be a rustup launcher; record the selected compiler too.
        sysroot = Path(run([tools["rust"], "--print", "sysroot"], root, env).stdout.decode().strip())
        receipt["versions"]["rust"]["compiler_sha256"] = sha((sysroot / "bin" / "rustc").read_bytes())
        args.out.write_text(json.dumps(receipt, indent=2) + "\n")
        print({name: round(values["median_ms"], 4) for name, values in receipt["timings"].items()})


if __name__ == "__main__":
    main()
