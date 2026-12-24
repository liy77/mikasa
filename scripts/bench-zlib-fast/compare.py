"""Reproducible, in-process codec benchmark; no network or private inputs."""
import argparse, json, pathlib, random, statistics, subprocess, tempfile, time, zlib
def corpora():
    r=random.Random(0x4D494B41)
    return {
        "repetition": (b"zero\x00 and high byte \xff JSON payload\n"*16384)[:524288],
        "json-lines": b"".join((json.dumps({"id":i,"name":f"item-{i%113}","active":i%3==0,"count":i*17},separators=(",",":"))+"\n").encode() for i in range(6500)),
        "random": bytes(r.randrange(256) for _ in range(524288)),
        "mixed": b"".join((b"Mika-record:"*70+bytes(r.randrange(256) for _ in range(192))) for _ in range(512)),
    }
def perf(f, expected, size, n):
    for _ in range(3): assert f()==expected
    samples=[]
    for _ in range(n):
        start=time.perf_counter_ns(); result=f(); samples.append(time.perf_counter_ns()-start); assert result==expected
    return size/1048576/(statistics.median(samples)/1e9), sorted(samples)[max(0,(95*n+99)//100-1)]/1e6
def main():
    p=argparse.ArgumentParser()
    p.add_argument("binary",help="Path to built mikasa-zlib-benchmark executable")
    p.add_argument("--runs",type=int,default=31);a=p.parse_args()
    if a.runs<5:p.error("minimum 5 runs")
    binary=str(pathlib.Path(a.binary).resolve())
    print(f"system Python zlib {zlib.ZLIB_RUNTIME_VERSION}, {a.runs} trials/cell")
    print("corpus\tinput\tcodec\toutput\tMiB/s median\tp95 ms\tcompression ratio (out/in)")
    with tempfile.TemporaryDirectory() as d:
        raw=pathlib.Path(d)/"raw"; reference=pathlib.Path(d)/"reference"
        for name,data in corpora().items():
            raw.write_bytes(data);ref=zlib.compress(data,1);reference.write_bytes(ref)
            rows=subprocess.check_output([binary,str(raw),str(reference),str(a.runs)],text=True)
            for row in rows.splitlines():
                codec,nout,speed,p95=row.split("\t");ratio=int(nout)/len(data) if "decode" not in codec else 1.0
                print(f"{name}\t{len(data)}\t{row}\t{ratio:.5f}")
            for level in (1,9):
                out=zlib.compress(data,level);speed,p95=perf(lambda:zlib.compress(data,level),out,len(data),a.runs)
                print(f"{name}\t{len(data)}\tsystem-level-{level}\t{len(out)}\t{speed:.2f}\t{p95:.3f}\t{len(out)/len(data):.5f}")
            speed,p95=perf(lambda:zlib.decompress(ref),data,len(data),a.runs)
            print(f"{name}\t{len(data)}\tsystem-decode\t{len(data)}\t{speed:.2f}\t{p95:.3f}\t1.00000")
if __name__=="__main__":main()
