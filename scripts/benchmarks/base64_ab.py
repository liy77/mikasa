"""Paired freestanding Base64 A/B and installed coreutils comparison.
Uses the documented 16 MiB binary workload and canonical no-wrap output.
"""
import argparse
import base64
import hashlib
import json
import math
import os
import pathlib
import platform
import random
import shutil
import statistics
import subprocess
import tempfile
import time

def invoke(exe, args, input_bytes=None):
    return subprocess.run([str(exe), *args], input=input_bytes,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          env={"LC_ALL": "C", "PATH": "/nonexistent"}, timeout=20)

def validation(exe):
    rng = random.Random(0x4d494b41)
    for n in list(range(35)) + [65534, 65535, 65536, 65537, 65539, 131071, 131072]:
        raw = rng.randbytes(n)
        enc = invoke(exe, [], raw)
        assert enc.returncode == 0 and enc.stdout == base64.b64encode(raw)
        dec = invoke(exe, ["-d"], enc.stdout)
        assert dec.returncode == 0 and dec.stdout == raw
    invalid_results=[]
    for bad in [b"A", b"AB==", b"AAB=", b"====", b"AA=A", b"AA==AAAA",
                b"AAAA\n", b"AAAA ", b"____", b"AAA", b"\xffAAA", b"AAA=" + b"AA=="]:
        result = invoke(exe, ["-d"], bad)
        assert result.returncode != 0, (bad, result)
        invalid_results.append((result.returncode,result.stdout))
    return invalid_results

def summarize(times):
    ordered = sorted(times)
    return {"median_ms": round(statistics.median(ordered), 4),
            "p95_ms": round(ordered[math.ceil(.95*len(ordered))-1],4),
            "samples_ms":[round(x,6) for x in times]}

def main():
    p=argparse.ArgumentParser()
    p.add_argument("baseline",type=pathlib.Path)
    p.add_argument("candidate",type=pathlib.Path)
    p.add_argument("--runs",type=int,default=11)
    p.add_argument("--reference",type=pathlib.Path,
                   help="explicit base64 executable (check the recorded version before calling it GNU)")
    p.add_argument("--output",type=pathlib.Path)
    p.add_argument("--validate-only",action="store_true")
    a=p.parse_args()
    if a.runs<5: p.error("at least five samples")
    reference = a.reference or shutil.which("base64")
    if reference is None: p.error("base64 not found; pass --reference")
    tools={"baseline":a.baseline.resolve(),"candidate":a.candidate.resolve(),
           "reference":pathlib.Path(reference).resolve()}
    assert validation(tools["baseline"]) == validation(tools["candidate"])
    if a.validate_only:
        print("canonical and malformed base64 cases passed")
        return
    report={"suite":"16 MiB Base64 file, process wall time, stdout /dev/null",
            "runs_per_cell":a.runs,"warmup":3,"machine":platform.platform(),
            "cpu":next((line.split(":",1)[1].strip() for line in pathlib.Path("/proc/cpuinfo").read_text().splitlines() if line.startswith("model name")),platform.processor()),
            "cpu_affinity":sorted(os.sched_getaffinity(0)),
            "reference_version":subprocess.check_output([str(tools["reference"]),"--version"],text=True).splitlines()[0],
            "executables":{k:{"path":str(v),"sha256":hashlib.sha256(v.read_bytes()).hexdigest(),"bytes":v.stat().st_size} for k,v in tools.items()}}
    with tempfile.TemporaryDirectory(prefix="mikasa-base64-ab-") as tmp:
        root=pathlib.Path(tmp); raw=root/"input"; encoded=root/"encoded"
        data=random.Random(0x4d494b41).randbytes(16*1048576)
        raw.write_bytes(data); encoded.write_bytes(base64.b64encode(data))
        report["input_bytes"]=len(data)
        report["input_sha256"]=hashlib.sha256(data).hexdigest()
        report["encoded_bytes"]=encoded.stat().st_size
        cases=[]
        for phase in ["encode","decode"]:
            expected=encoded.read_bytes() if phase=="encode" else data
            for name,exe in tools.items():
                args=[str(raw)] if phase=="encode" else ["-d",str(encoded)]
                if name=="reference" and phase=="encode":args=["-w0",str(raw)]
                checked=invoke(exe,args)
                assert checked.returncode==0 and checked.stdout==expected, (name,phase)
                cases.append((name,phase,exe,args,expected))
        times={(name,phase):[] for name,phase,*_ in cases}
        for i in range(a.runs+3):
            for j in range(len(cases)):
                name,phase,exe,args,_=cases[(i+j)%len(cases)]
                start=time.perf_counter_ns()
                result=subprocess.run([str(exe),*args],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,
                                      env={"LC_ALL":"C","PATH":"/nonexistent"},timeout=20)
                elapsed=(time.perf_counter_ns()-start)/1e6
                assert result.returncode==0
                if i>=3:times[name,phase].append(elapsed)
        for name,phase,exe,args,expected in cases:
            result=invoke(exe,args)
            assert result.returncode==0 and result.stdout==expected
        report["timings"]={name:{phase:summarize(times[name,phase]) for phase in ["encode","decode"]} for name in tools}
    print({name:{phase:values["median_ms"] for phase,values in phases.items()} for name,phases in report["timings"].items()})
    if a.output:a.output.write_text(json.dumps(report,indent=2)+"\n")

if __name__=="__main__":main()
