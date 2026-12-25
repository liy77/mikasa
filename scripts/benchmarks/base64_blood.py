"""Matched native Base64 vs Blood library comparison; uses an existing scratch folder.
Both executables process a regular file; Blood uses the fixed leaf "input".
Compile Blood fixtures with the same release profile and supply their paths.
No benchmark directories are created. All timed output is discarded after exact checks.
"""
import argparse
import base64
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import time

def measure(exe, args, cwd, expected, stderr=subprocess.PIPE):
    start = time.perf_counter_ns()
    result = subprocess.run([str(exe), *args], cwd=cwd, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE if expected is not None else subprocess.DEVNULL,
                            stderr=stderr, env={"LC_ALL":"C", "PATH":"/nonexistent"}, timeout=30)
    elapsed = (time.perf_counter_ns()-start)/1e6
    if result.returncode or (expected is not None and result.stdout != expected):
        raise RuntimeError(f"{exe}: status {result.returncode}, stdout length {len(result.stdout or b'')}: {result.stderr!r}")
    return elapsed

def stats(samples):
    return {"median_ms":round(statistics.median(samples),4),
            "p95_ms":round(sorted(samples)[math.ceil(len(samples)*.95)-1],4),
            "samples_ms":[round(t,6) for t in samples]}

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for flag in ("mikasa","blood-encode","blood-decode","workspace","output"):
        p.add_argument("--"+flag,type=Path,required=True)
    p.add_argument("--blood-version",required=True)
    p.add_argument("--revision",required=True)
    p.add_argument("--runs",type=int,default=20)
    p.add_argument("--seed",type=int,default=20261225)
    a=p.parse_args()
    if a.runs < 5: p.error("at least 5 runs")
    cwd=a.workspace.resolve(strict=True)
    input_path=cwd/"input"
    tools={name:path.resolve(strict=True) for name,path in
           (("mikasa",a.mikasa),("blood_encode",a.blood_encode),("blood_decode",a.blood_decode))}
    raw=random.Random(0x4d494b41).randbytes(16*1048576)
    encoded=base64.b64encode(raw)
    report={"suite":"16 MiB canonical standard Base64, regular-file input, end-to-end wall time, stdout discarded",
            "mikasa_revision":a.revision,"blood_version":a.blood_version,"samples":a.runs,"warmup":3,
            "environment":{"platform":platform.platform(),"cpu":next((l.split(":",1)[1].strip() for l in Path("/proc/cpuinfo").read_text().splitlines() if l.startswith("model name")),platform.processor()),"affinity":sorted(os.sched_getaffinity(0))},
            "input_bytes":len(raw),"encoded_bytes":len(encoded),
            "input_sha256":hashlib.sha256(raw).hexdigest(),"encoded_sha256":hashlib.sha256(encoded).hexdigest(),
            "executables":{k:{"name":v.name,"bytes":v.stat().st_size,"sha256":hashlib.sha256(v.read_bytes()).hexdigest()} for k,v in tools.items()},
            "operations":{}}
    # Exclusive creation ensures the harness never touches a pre-existing input.
    with input_path.open("xb") as f:
        try:
            rng=random.Random(a.seed)
            for phase, data, expected in (("encode",raw,encoded),("decode",encoded,raw)):
                f.seek(0); f.write(data); f.truncate(); f.flush()
                cases={"mikasa":(tools["mikasa"],["input"] if phase=="encode" else ["-d","input"]),
                       "blood":(tools["blood_"+phase],[])}
                samples={k:[] for k in cases}
                for exe,args in cases.values(): measure(exe,args,cwd,expected)
                for i in range(a.runs+3):
                    order=list(cases); rng.shuffle(order)
                    for name in order:
                        exe,args=cases[name]
                        t=measure(exe,args,cwd,None)
                        if i>=3:samples[name].append(t)
                for exe,args in cases.values(): measure(exe,args,cwd,expected)
                report["operations"][phase]={name:stats(times) for name,times in samples.items()}
        finally:
            input_path.unlink()
    a.output.write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print({phase:{name:values["median_ms"] for name,values in row.items()} for phase,row in report["operations"].items()})

if __name__=="__main__":main()
