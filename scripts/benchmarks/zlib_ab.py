"""Paired end-to-end native zlib benchmark on the documented corpora.

A fresh Linux ELF process consumes stdin and produces stdout per sample.
Fixture generation, compiler runs and output comparison are not timed.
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
import time
import zlib


def corpora():
    state = 0xD35DECDA
    noise = bytearray(320_000)
    for i in range(len(noise)):
        state = (state ^ (state << 13)) & 0xFFFFFFFF
        state ^= state >> 17
        state = (state ^ (state << 5)) & 0xFFFFFFFF
        noise[i] = state & 255
    rows = b"".join(
        (json.dumps({"id": i, "topic": "astra" if i % 3 else "mikasa",
                     "code": (i * 71) % 513, "active": i % 2 == 0},
                    separators=(",", ":")) + "\n").encode()
        for i in range(3200)
    )
    return {"repetitive": b"Mikasa\0Astra moon stars moon stars!\n" * 8000,
            "jsonl": rows, "noisy": bytes(noise)}


def run(exe, mode, data, want_success=True):
    proc = subprocess.run([str(exe), mode], input=data, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, env={"LC_ALL": "C", "PATH": "/nonexistent"},
                          timeout=12)
    if want_success:
        assert proc.returncode == 0, (exe, mode, proc.returncode, proc.stderr)
    else:
        assert proc.returncode != 0 and not proc.stdout, (exe, mode, proc.returncode)
    return proc.stdout


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def summarize(xs):
    ordered = sorted(xs)
    return {"median_ms": round(statistics.median(xs), 4),
            "p95_ms": round(ordered[math.ceil(len(xs) * .95) - 1], 4),
            "samples_ms": [round(x, 6) for x in xs]}


def validation(exe):
    samples = [b"", b"\0", b"a", b"abc", bytes(range(256)),
               b"XY" * 32768, bytes(range(256)) * 256,
               b"abc" * 133333]
    samples.extend(corpora().values())
    noise = corpora()["noisy"]
    # A periodic random block is compressible despite its byte histogram.
    samples.extend([noise[:32768] * 8, noise[:100000] + b"abcdef" * 18000 + noise[100000:200000]])
    for data in samples:
        compressed = run(exe, "c", data)
        assert zlib.decompress(compressed) == data
        for level, strategy in [(0, zlib.Z_DEFAULT_STRATEGY),
                                (5, zlib.Z_FIXED), (6, zlib.Z_DEFAULT_STRATEGY),
                                (6, zlib.Z_HUFFMAN_ONLY)]:
            c = zlib.compressobj(level=level, strategy=strategy)
            reference = c.compress(data) + c.flush()
            if len(reference) <= 400000:
                assert run(exe, "d", reference) == data
    good = zlib.compress(b"hello" * 200)
    for malformed in [good[:-1], good + b"\0", good[:-1] + bytes([good[-1] ^ 1]),
                      b"\x78\x20\0\0\0\0\0\0",
                      zlib.compress(b"z" * 484737)]:
        run(exe, "d", malformed, False)
    run(exe, "c", b"x" * 400001, False)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("baseline", type=pathlib.Path)
    parser.add_argument("candidate", type=pathlib.Path)
    parser.add_argument("reference", type=pathlib.Path)
    parser.add_argument("--runs", type=int, default=21)
    parser.add_argument("--output", type=pathlib.Path)
    parser.add_argument("--validate-only", action="store_true")
    args = parser.parse_args()
    if args.runs < 5:
        parser.error("at least five trials")
    impls = {name: getattr(args, name).resolve()
             for name in ["baseline", "candidate", "reference"]}
    validation(impls["baseline"])
    validation(impls["candidate"])
    if args.validate_only:
        print("native zlib round-trip, checksum, capacity and trailing checks passed")
        return
    result = {"suite": "freestanding native zlib A/B/C, process wall time",
              "runs_per_cell": args.runs, "warmup": 3, "machine": platform.platform(),
              "cpu": next((line.split(":", 1)[1].strip() for line in
                           pathlib.Path("/proc/cpuinfo").read_text().splitlines()
                           if line.startswith("model name")), platform.processor()),
              "cpu_affinity": sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
              "system_zlib": zlib.ZLIB_RUNTIME_VERSION,
              "executables": {k: {"path": str(v), "sha256": digest(v), "bytes": v.stat().st_size} for k, v in impls.items()},
              "corpora": {}}
    for corpus, raw in corpora().items():
        encoded = {name: run(exe, "c", raw) for name, exe in impls.items()}
        for data in encoded.values():
            assert zlib.decompress(data) == raw
            assert run(impls["reference"], "d", data) == raw
        for name, exe in impls.items():
            assert run(exe, "d", encoded["reference"]) == raw
        row = {"input_bytes": len(raw), "input_sha256": hashlib.sha256(raw).hexdigest(),
               "compressed_bytes": {k: len(v) for k, v in encoded.items()}}
        cases = [(name, mode, raw if mode == "c" else encoded["reference"],
                  encoded[name] if mode == "c" else raw)
                 for mode in ["c", "d"] for name in impls]
        times = {(name, mode): [] for name, mode, _, _ in cases}
        for iteration in range(args.runs + 3):
            for offset in range(len(cases)):
                name, mode, data, expected = cases[(iteration + offset) % len(cases)]
                start = time.perf_counter_ns()
                actual = run(impls[name], mode, data)
                elapsed = (time.perf_counter_ns() - start) / 1e6
                assert actual == expected
                if iteration >= 3:
                    times[name, mode].append(elapsed)
        row["timings"] = {name: {"compress" if mode == "c" else "decompress": summarize(times[name, mode])
                                for mode in ["c", "d"]} for name in impls}
        result["corpora"][corpus] = row
        print(corpus, row["compressed_bytes"],
              {k: {m: v["median_ms"] for m, v in ms.items()}
               for k, ms in row["timings"].items()}, flush=True)
    if args.output:
        args.output.write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
