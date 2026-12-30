#!/usr/bin/env python3
"""Profile the HTTP/2 clients of secure.py on a Linux host without perf.

    python3 scripts/benchmarks/http/profiler.py --server S --precise P --astra A \
        --curl C --revision REV --samples 7 --out profile.json

Each run records CPU time, run-queue wait and context switches per thread
from /proc, plus read/write system calls. One more run per client samples
wall-clock stacks with sampler.c (LD_PRELOAD). Use unstripped executables.
"""
import argparse
import base64
import bisect
import collections
import json
import os
import platform
import random
import re
import statistics
import struct
import subprocess
import tempfile
import threading
from pathlib import Path

import secure
from runner import COUNT, HERE, WARM, fingerprint

GROUPS = [
    ("syscall", r"^<syscall>|^(__)?epoll|futex|^__lll|pthread_cond|^(__)?(libc_|GI_)?_*(read|write|recv|send|poll|ppoll)\b|nanosleep"),
    ("clock", r"^\[vdso\]|^clock_gettime|^__vdso"),
    ("alloc", r"malloc|^(__libc_)?free$|cfree|realloc|unlink_chunk|tcache|^_int_|sysmalloc|madvise"),
    ("memcpy", r"memcpy|memmove|memset|memcmp|bcmp"),
    ("reqwest", r"^reqwest::"),
    ("hyper-util", r"^hyper_util::"),
    ("h2", r"^h2::"),
    ("hyper", r"^hyper::"),
    ("http/bytes", r"^(http|bytes|http_body|http_body_util|url)::"),
    ("tls", r"^(rustls|tokio_rustls|ring|webpki)::|GFp|^ring_core|(?i:aes|chacha|gcm|sha256|sha512)"),
    ("tokio/futures", r"^(tokio|mio|futures|want|tower|pin_project)"),
    ("mikasa-http", r"^mikasa_http::"),
    ("mailbox/broker", r"^astra_vm::hosted_native_services"),
    ("services", r"^astra_vm::(native_services|native_ir)"),
    ("vm", r"^astra_vm::(interp|env|value|vm)"),
    ("astra", r"^astra"),
    ("std", r"^(std|core|alloc|hashbrown)::"),
]
GENERIC = ("other", "std", "alloc", "memcpy", "clock")
INNER = re.compile(r"\b(reqwest|hyper_util|hyper|h2|rustls|tokio_rustls|tokio|mikasa_http|astra_vm)::[\w:]*")


def group(name):
    if name == "<syscall>":
        return "syscall"
    name = re.sub(r"^[<&*\s]+|^(mut|dyn) ", "", name)
    for label, pattern in GROUPS:
        if re.search(pattern, name):
            return label
    return "other"


def owner(stack):
    """Innermost frame that belongs to a known component."""
    for frame in stack:
        g = group(frame)
        if g not in GENERIC:
            return g
        # Drop glue and std wrappers name the component they work for.
        found = INNER.search(frame)
        if found:
            return group(found.group(0))
    return "other"


def tasks(pid):
    out = {}
    try:
        tids = os.listdir(f"/proc/{pid}/task")
    except OSError:
        return out
    for tid in tids:
        base = f"/proc/{pid}/task/{tid}/"
        try:
            cpu, wait, _ = map(int, Path(base + "schedstat").read_text().split())
            status = dict(line.split(":", 1) for line in Path(base + "status").read_text().splitlines())
            out[tid] = dict(name=status["Name"].strip(), cpu=cpu, wait=wait,
                            vol=int(status["voluntary_ctxt_switches"]),
                            invol=int(status["nonvoluntary_ctxt_switches"]))
        except (OSError, KeyError, ValueError):
            pass
    return out


def io(pid):
    try:
        return {k: int(v) for k, v in (line.split(": ") for line in Path(f"/proc/{pid}/io").read_text().splitlines())}
    except OSError:
        return {}


def children(pid):
    found = []
    for tid in os.listdir(f"/proc/{pid}/task"):
        found += Path(f"/proc/{pid}/task/{tid}/children").read_text().split()
    return found


def delta(before, after, n=WARM + COUNT):
    rows = []
    for tid, b in after.items():
        a = before.get(tid)
        if a:
            rows.append(dict(thread=b["name"], cpu_us_per_get=(b["cpu"] - a["cpu"]) / 1000 / n,
                             runqueue_us_per_get=(b["wait"] - a["wait"]) / 1000 / n,
                             voluntary_switches_per_get=(b["vol"] - a["vol"]) / n,
                             involuntary_switches_per_get=(b["invol"] - a["invol"]) / n))
    return sorted(rows, key=lambda r: -r["cpu_us_per_get"])


SYMBOLS = {}


def segments(data):
    """(file offset, virtual address, file size) of each ELF64 LOAD segment."""
    start, = struct.unpack_from("<Q", data, 0x20)
    size, count = struct.unpack_from("<HH", data, 0x36)
    found = []
    for i in range(count):
        kind, _, offset, address, _, length = struct.unpack_from("<IIQQQQ", data, start + i * size)
        if kind == 1:
            found.append((offset, address, length))
    return found


def symbols(path):
    if path not in SYMBOLS:
        table = {}
        for flags in (["-n", "-S", "-C", "--defined-only"], ["-n", "-S", "-D", "--defined-only"]):
            text = subprocess.run(["nm", *flags, path], capture_output=True, text=True, errors="replace").stdout
            for line in text.splitlines():
                parts = line.split(" ", 3)
                if len(parts) == 4 and parts[2] in "tTwWi":
                    table.setdefault(int(parts[0], 16), (int(parts[1], 16), parts[3].split("@")[0]))
        keys = sorted(table)
        data = Path(path).read_bytes()
        SYMBOLS[path] = (keys, [table[k] for k in keys], segments(data), data)
    return SYMBOLS[path]


def lookup(path, offset, leaf):
    """Name of the code at a file offset. Linkers may shift code from its file offset."""
    keys, names, loads, data = symbols(path)
    if leaf and b"\x0f\x05" in (data[offset:offset + 2], data[offset - 2:offset]):
        return "<syscall>"
    for start, address, length in loads:
        if start <= offset < start + length:
            at = offset - start + address
            i = bisect.bisect_right(keys, at) - 1
            # Stripped libraries hide internal functions; do not borrow a neighbour's name.
            if i >= 0 and at < keys[i] + max(names[i][0], 1):
                return names[i][1]
            break
    return Path(path).name


def short(name):
    name = re.sub(r"::h[0-9a-f]{16}$", "", name)
    return name if len(name) <= 120 else name[:70] + "..." + name[-47:]


def parse(text):
    maps, stacks = [], []
    for line in text.splitlines():
        f = line.split()
        if f[:1] == ["M"]:
            lo, hi = (int(x, 16) for x in f[1].split("-"))
            maps.append((lo, hi, int(f[3], 16), f[6] if len(f) > 6 else ""))
        elif f[:1] == ["S"]:
            stacks.append((f[1], [int(x, 16) for x in f[2:]]))
    return maps, stacks


def summarize(stacks):
    """Shares of the samples on the threads that drive the HTTP client."""
    busy = collections.Counter(tid for tid, s in stacks
                               if any(re.search(r"(h2|hyper|reqwest|rustls)::", f) for f in s))
    if not busy:
        return {"samples": len(stacks), "note": "no HTTP frame found"}
    most = busy.most_common(1)[0][1]
    main = {tid for tid, n in busy.items() if n * 4 >= most}
    mine = [s for tid, s in stacks if tid in main]
    leaf, comp, incl, funcs = (collections.Counter() for _ in range(4))
    for s in mine:
        leaf[group(s[0])] += 1
        comp[owner(s)] += 1
        if group(s[0]) != "syscall":
            funcs[short(s[0])] += 1
        for g in {group(f) for f in s}:
            incl[g] += 1

    def pct(counter, k=40):
        return {g: round(100 * v / len(mine), 1) for g, v in counter.most_common(k)}

    return {"samples": len(mine), "threads": len(main), "self_percent": pct(leaf), "owner_percent": pct(comp),
            "inclusive_percent": pct(incl), "top_user_functions_percent": pct(funcs, 25)}


def symbolize(path):
    maps, stacks = parse(Path(path).read_text())
    cache = {}

    def sym(pc, leaf=False):
        if (pc, leaf) not in cache:
            cache[pc, leaf] = "?"
            for lo, hi, off, name in maps:
                if lo <= pc < hi:
                    cache[pc, leaf] = lookup(name, pc - lo + off, leaf) if name.startswith("/") else name or "?"
                    break
        return cache[pc, leaf]

    # backtrace() repeats the interrupted frame after its own two frames.
    return summarize([(tid, [sym(pcs[0], True), *(sym(pc - 1) for pc in pcs[4:])]) for tid, pcs in stacks if pcs])


def run(server_bin, client, size, directory, sampler=None):
    with subprocess.Popen([server_bin, "2", str(size)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          bufsize=0) as server:
        try:
            port = secure.read(server).decode()
            args = client.copy()
            if args[-1].endswith(".mika"):
                imports, main = (HERE / args[-1]).read_text().split("func main()")
                code = (imports + (HERE / "secure.mika").read_text() + "\nfunc main()" +
                        main.replace('HttpRequest::get("http://127.0.0.1:PORT/data")', "secure_request()"))
                (directory / args[-1]).write_text(code.replace("PORT", port).replace("PROTOCOL", "2"))
            else:
                args += [f"https://127.0.0.1:{port}/data", "2", "ca.pem"]
            env = dict(os.environ, TMPDIR=str(directory))
            gate, dump = directory / "gate", directory / "dump"
            gate.unlink(missing_ok=True)
            dump.unlink(missing_ok=True)
            if sampler:
                env.update(LD_PRELOAD=str(sampler), SAMPLER_GATE=str(gate), SAMPLER_OUT=str(dump))
            with subprocess.Popen(args, stdout=subprocess.PIPE, cwd=directory, env=env) as proc:
                try:
                    if secure.read(server) != b"connected":
                        raise RuntimeError("missing handshake")
                    pids = {"client": proc.pid, "server": server.pid}
                    kids = children(proc.pid)
                    if kids:
                        pids["guest"] = kids[0]
                    before = {k: tasks(p) for k, p in pids.items()}
                    io0 = {k: io(p) for k, p in pids.items()}
                    # The client exits right after the last reply, so keep the latest snapshot.
                    after, io1, stop = dict(before), dict(io0), threading.Event()

                    def watch():
                        while not stop.wait(0.005):
                            for k, p in pids.items():
                                t, i = tasks(p), io(p)
                                if i and t.keys() >= before[k].keys():
                                    after[k], io1[k] = t, i

                    watcher = threading.Thread(target=watch)
                    watcher.start()
                    gate.touch()
                    secure.acknowledge(server)
                    try:
                        elapsed = int(secure.read(server))
                    finally:
                        stop.set()
                        watcher.join()
                    stdout, _ = proc.communicate(timeout=30)
                    if proc.returncode or stdout.strip() != str((WARM + COUNT + 1) * size).encode():
                        raise RuntimeError((args, proc.returncode, stdout))
                finally:
                    if proc.poll() is None:
                        proc.kill()
            secure.acknowledge(server)
            server.wait(timeout=10)
        finally:
            if server.poll() is None:
                server.kill()
    n = WARM + COUNT
    result = {"ns_per_get": elapsed / COUNT,
              "threads": {k: delta(before[k], after[k]) for k in pids},
              "io_per_get": {k: {m: (io1[k][m] - io0[k][m]) / n for m in ("syscr", "syscw", "rchar", "wchar")}
                             for k in pids}}
    if sampler:
        result["stacks"] = symbolize(dump)
    return result


def medians(runs):
    out = {"us_per_get": round(statistics.median(r["ns_per_get"] for r in runs) / 1000, 1)}
    for who in runs[0]["threads"]:
        row = {}
        for key in ("cpu_us_per_get", "runqueue_us_per_get", "voluntary_switches_per_get", "involuntary_switches_per_get"):
            row[key] = round(statistics.median(sum(t[key] for t in r["threads"][who]) for r in runs), 2)
        for key in ("syscr", "syscw"):
            row[key + "_per_get"] = round(statistics.median(r["io_per_get"][who][key] for r in runs), 2)
        out[who] = row
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for a in ("server", "precise", "astra", "curl", "out"):
        p.add_argument("--" + a, type=Path, required=True)
    p.add_argument("--revision", required=True)
    p.add_argument("--samples", type=int, default=7)
    a = p.parse_args()
    astra = str(a.astra.resolve())
    clients = {"Mikasa Precise": [str(a.precise.resolve())],
               "Mikasa Astra VM": [astra, "run", "checked.mika"],
               "Mikasa Native AOT": [astra, "native-services", "checked.mika"],
               "Astra VM send": [astra, "run", "astra.mika"],
               "Native AOT send": [astra, "native-services", "astra.mika"],
               "C libcurl": [str(a.curl.resolve())]}
    cpu = next(s.split(":")[-1].strip() for s in Path("/proc/cpuinfo").read_text().splitlines()
               if s.startswith("model name"))
    report = dict(protocol=2, revision=a.revision, platform=platform.platform(), cpu=cpu,
                  affinity=sorted(os.sched_getaffinity(0)), samples=a.samples, seed=42,
                  method="Per-thread /proc schedstat, context switches and /proc io between the first response "
                         "and the last 5 ms snapshot before the client exits, divided by 1100 requests, so "
                         "counters can be slightly low. /proc io counts read and write calls, not recv or send. "
                         "Wall-clock stacks come from one extra run with an LD_PRELOAD sampler (200 us tick) on "
                         "the threads that drive the HTTP client; release inlining blurs attribution and <syscall> is a sample inside or right after a system call. These runs are "
                         "diagnostics, not the published timings.",
                  flags={"precise": "cargo build --release --locked", "server": "cargo build --release --locked",
                         "curl": "cc -O3 -std=c17 with dynamic libcurl",
                         "astra": "cargo build --release --locked -p astra-vm --bin astra",
                         "sampler": "cc -O2 -shared -fPIC sampler.c -lpthread"},
                  server=fingerprint(a.server), executables={k: fingerprint(v[0]) for k, v in clients.items()},
                  cases={})
    rng = random.Random(42)
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        (d / "ca.der").write_bytes(secure.CA.read_bytes())
        (d / "ca.pem").write_bytes(b"-----BEGIN CERTIFICATE-----\n" + base64.encodebytes(secure.CA.read_bytes())
                                   + b"-----END CERTIFICATE-----\n")
        subprocess.run(["cc", "-O2", "-shared", "-fPIC", str(HERE / "sampler.c"), "-o", str(d / "sampler.so"),
                        "-lpthread"], check=True)
        report["sampler"] = fingerprint(d / "sampler.so")
        server = str(a.server.resolve())
        for size in (64, 65536):
            case = report["cases"][size] = {k: {"runs": []} for k in clients}
            order = list(clients)
            for _ in range(a.samples):
                rng.shuffle(order)
                for k in order:
                    case[k]["runs"].append(run(server, clients[k], size, d))
            for k, c in clients.items():
                case[k] = {"median": medians(case[k]["runs"]), **case[k]}
                if k != "C libcurl":
                    case[k]["profile"] = run(server, c, size, d, d / "sampler.so")["stacks"]
                print(size, k, json.dumps(case[k]["median"]), flush=True)
            a.out.write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    main()
