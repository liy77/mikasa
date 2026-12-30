#!/usr/bin/env python3
"""Interleave two astra builds on the secure.py fixture. See README.md.

    python3 scripts/benchmarks/http/compare.py --server S --before OLD --after NEW \
        --before-revision REV --after-revision REV --samples 21 --out compare.json

Each round runs every client of both builds in a shuffled order, so slow drift
on the host reaches both. The receipt is reference_only: it compares two Mikasa
revisions and is not a public ranking.
"""
import argparse
import base64
import json
import os
import platform
import random
import statistics
import subprocess
import tempfile
from pathlib import Path

import secure
from runner import COUNT, HERE, WARM, fingerprint

CLIENTS = {
    "Mikasa Astra VM": ("run", "checked.mika"),
    "Mikasa Native AOT": ("native-services", "checked.mika"),
    "Astra VM send": ("run", "astra.mika"),
    "Native AOT send": ("native-services", "astra.mika"),
}


def summary(before, after):
    """Medians in nanoseconds and the change of each round's pair."""
    a = [r["ns_per_get"] for r in before]
    b = [r["ns_per_get"] for r in after]
    if not a or len(a) != len(b):
        raise ValueError("need the same number of samples")
    changes = [100 * (y / x - 1) for x, y in zip(a, b)]
    old, new = statistics.median(a), statistics.median(b)
    return {"before_ns": old, "after_ns": new, "change_percent": round(100 * (new / old - 1), 2),
            "paired_change_percent": round(statistics.median(changes), 2),
            "rounds_after_faster": sum(y < x for x, y in zip(a, b)), "rounds": len(a)}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for arg in ("server", "before", "after", "out"):
        p.add_argument("--" + arg, type=Path, required=True)
    p.add_argument("--before-revision", required=True)
    p.add_argument("--after-revision", required=True)
    p.add_argument("--protocol", type=int, choices=(2, 3), default=2)
    p.add_argument("--samples", type=int, default=21)
    p.add_argument("--sizes", default="64,4096,65536,1048576")
    a = p.parse_args()
    if a.samples < 1:
        p.error("need at least one sample")
    builds = {"before": (str(a.before.resolve()), a.before_revision),
              "after": (str(a.after.resolve()), a.after_revision)}
    clients = {f"{side}/{name}": [exe, *args] for side, (exe, _) in builds.items() for name, args in CLIENTS.items()}
    cpu = next(s.split(":")[-1].strip() for s in Path("/proc/cpuinfo").read_text().splitlines()
               if s.startswith("model name"))
    report = dict(reference_only=True,
                  reference_reason="Interleaved comparison of two astra builds. Public tables use one revision.",
                  protocol=a.protocol, platform=platform.platform(), cpu=cpu,
                  affinity=sorted(os.sched_getaffinity(0)), server=fingerprint(a.server),
                  root=fingerprint(secure.CA), single_connection=True,
                  flags={"astra": "cargo build --release --locked -p astra-vm --bin astra",
                         "server": "cargo build --release --locked"},
                  versions={"rustc": subprocess.check_output(["rustc", "--version"], text=True).strip()},
                  builds={side: {"revision": rev, **fingerprint(exe)} for side, (exe, rev) in builds.items()},
                  sources={n: fingerprint(HERE / n) for n in
                           ("compare.py", "secure.py", "runner.py", "server.rs", "checked.mika", "astra.mika", "secure.mika")},
                  warmup=WARM, timed=COUNT, samples=a.samples, seed=42, cases={})
    rng = random.Random(42)
    server = a.server.resolve()
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        (d / "ca.der").write_bytes(secure.CA.read_bytes())
        (d / "ca.pem").write_bytes(b"-----BEGIN CERTIFICATE-----\n" + base64.encodebytes(secure.CA.read_bytes())
                                   + b"-----END CERTIFICATE-----\n")
        for size in map(int, a.sizes.split(",")):
            runs = {k: [] for k in clients}
            order, orders = list(clients), []
            for _ in range(a.samples):
                rng.shuffle(order)
                orders.append(order.copy())
                for k in order:
                    runs[k].append(secure.sample(server, clients[k], a.protocol, size, d))
            result = {n: summary(runs["before/" + n], runs["after/" + n]) for n in CLIENTS}
            for n, r in result.items():
                print(size, n, json.dumps(r), flush=True)
            report["cases"][size] = {"summary": result, "runs": runs, "order": orders}
            a.out.write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    main()
