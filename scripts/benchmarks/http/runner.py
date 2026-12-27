"""Measure complete HTTP/1.1 round trips on a single persistent loopback socket."""
import argparse
import hashlib
import json
import os
import platform
import random
import resource
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
WARM, COUNT = 100, 1000


def fingerprint(path):
    data = Path(path).read_bytes()
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def sample(command, size, directory):
    packet = (f"HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n"
              "Content-Type: application/octet-stream\r\n\r\n").encode() + b"x" * size
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.settimeout(10)
        port = server.getsockname()[1]
        if command[-1].endswith(".mika"):
            source = (HERE / command[-1]).read_text().replace("PORT", str(port))
            (directory / command[-1]).write_text(source)
            args = command
        else:
            args = command + [f"http://127.0.0.1:{port}/data"]
        guest = None
        env = dict(os.environ, TMPDIR=str(directory))
        cpu_start = resource.getrusage(resource.RUSAGE_CHILDREN)
        start = time.perf_counter_ns()
        with subprocess.Popen(args, stdout=subprocess.PIPE, cwd=directory, env=env) as proc:
            try:
                conn, _ = server.accept()
                with conn, conn.makefile("rb") as reader:
                    # The port is embedded in the AOT binary, so capture each
                    # actual guest before warm-up, while the launcher owns it.
                    if "native-services" in command:
                        image, = directory.glob("astra-native-service-*/guest.elf")
                        if image.read_bytes()[:4] != b"\x7fELF":
                            raise ValueError("expected native ELF")
                        guest = fingerprint(image)
                    conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    conn.settimeout(10)
                    for i in range(WARM + COUNT + 1):
                        head = reader.readline(8192)
                        if head != b"GET /data HTTP/1.1\r\n":
                            raise ValueError((command, size, i, head[:128], proc.poll(),
                                              proc.stdout.read(256) if not head and proc.poll() is not None else None))
                        while (line := reader.readline(8192)) != b"\r\n":
                            if not line.endswith(b"\r\n"):
                                raise ValueError(line)
                        if i == WARM:
                            begin = time.perf_counter_ns()
                        if i == WARM + COUNT:
                            end = time.perf_counter_ns()
                        conn.sendall(packet)
                    stdout, _ = proc.communicate(timeout=10)
                    if reader.read(1):
                        raise ValueError("extra requests")
            finally:
                if proc.poll() is None:
                    proc.kill()
        elapsed = time.perf_counter_ns() - start
        expected = str((WARM + COUNT + 1) * size).encode()
        if proc.returncode or stdout.strip() != expected:
            raise RuntimeError((command, proc.returncode, stdout))
        cpu_end = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpu_seconds = cpu_end.ru_utime + cpu_end.ru_stime - cpu_start.ru_utime - cpu_start.ru_stime
        measured = {"process_cpu_ns": round(cpu_seconds * 1e9),
                    "ns_per_get": (end - begin) / COUNT, "process_ns": elapsed}
        if guest:
            measured["guest_elf"] = guest
        return measured


def main():
    parser = argparse.ArgumentParser()
    for name in ("precise", "blood", "curl", "blood-compiler", "out"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--astra", required=True, type=Path)
    parser.add_argument("--samples", type=int, default=11)
    parser.add_argument("--revision", required=True)
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("need at least one sample")
    clients = {"Mikasa Precise": [str(args.precise.resolve())],
               "Blood Reactor": [str(args.blood.resolve())],
               "C libcurl": [str(args.curl.resolve())],
               "Python http.client": [sys.executable, str(HERE / "client.py")]}
    astra = str(args.astra.resolve())
    clients["Mikasa Astra VM"] = [astra, "run", "checked.mika"]
    clients["Mikasa Native AOT"] = [astra, "native-services", "checked.mika"]
    clients["Astra VM send"] = [astra, "run", "astra.mika"]
    clients["Native AOT send"] = [astra, "native-services", "astra.mika"]
    cpu = next(line.split(":")[-1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
               if line.startswith("model name"))
    report = dict(protocol=1, single_connection=True, affinity=sorted(os.sched_getaffinity(0)),
                  revision=args.revision, platform=platform.platform(), cpu=cpu,
                  flags={"precise": "cargo build --release", "curl": "cc -O3 -std=c17 -lcurl",
                         "blood": "BLOOD_STD_STORE=0 --frozen build --release --opt 3 --lto off",
                         "astra": "cargo build --release --locked -p astra-vm --bin astra; run or native-services (hosted ELF x86-64)"},
                  versions={tool: subprocess.check_output([path, "--version"], text=True).splitlines()[0]
                            for tool, path in [("cc", "cc"), ("libcurl", "curl-config"),
                                               ("rustc", "rustc"), ("blood", args.blood_compiler),
                                               ("python", sys.executable)]},
                  executables={k: fingerprint(v[0]) for k, v in clients.items()},
                  sources={p.name: fingerprint(p) for p in sorted(HERE.iterdir())
                           if p.is_file() and p.suffix not in (".md", ".json")},
                  engine={name: fingerprint(HERE.parents[2] / name) for name in (
                      "crates/mikasa-http/src/lib.rs", "crates/mikasa-http/src/direct.rs",
                      "std/native_easy_http.mika", "Cargo.lock", "crates/astra-vm/src/interp.rs",
                      "crates/astra-vm/src/env.rs", "crates/astra-vm/src/native_services/mod.rs",
                      "crates/astra-vm/src/native_services/http_client.rs",
                      "crates/astra-vm/src/native_contract/named_adt.rs",
                      "crates/astra-vm/src/hosted_native_services.rs",
                      "crates/astra-vm/src/hosted_native_services/mailbox.rs",
                      "crates/astra-vm/src/loader.rs", "std/native_easy_tls.mika",
                      "crates/mikasa-http/src/quic_client.rs", "crates/mikasa-http/src/secure.rs",
                      "crates/astra-vm/src/native/runtime/stream/service.rs")},
                  warmup=WARM, timed=COUNT, samples=args.samples, cases={}, seed=42)
    rng = random.Random(42)
    with tempfile.TemporaryDirectory() as tmp:
        for size in (64, 4096, 65536):
            runs = {k: [] for k in clients}
            order = list(clients)
            orders = []
            for _ in range(args.samples):
                rng.shuffle(order)
                orders.append(order.copy())
                for key in order:
                    runs[key].append(sample(clients[key], size, Path(tmp)))
            medians = {k: statistics.median(s["ns_per_get"] for s in v) for k, v in runs.items()}
            print(size, medians, flush=True)
            report["cases"][size] = dict(median_ns=medians, runs=runs, order=orders)
    args.out.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
