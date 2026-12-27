"""Persistent HTTP/2 and HTTP/3 loopback benchmarks. See README.md."""
import argparse
import base64
import json
import os
import platform
import random
import resource
import select
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from runner import HERE, WARM, COUNT, fingerprint

ROOT = HERE.parents[2]
CA = ROOT / 'crates/astra-vm/src/native_services/test_tls/ca.der'


def read(server):
    if not select.select([server.stdout], [], [], 120)[0]:
        raise TimeoutError('server did not acknowledge the transfer')
    value = server.stdout.readline().strip()
    if not value:
        raise RuntimeError('server rejected client, path, protocol, or connection reuse')
    return value


def acknowledge(server):
    server.stdin.write(b"ok\n")
    server.stdin.flush()


def sample(server_bin, client, protocol, size, directory):
    with subprocess.Popen([server_bin, str(protocol), str(size)], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, bufsize=0) as server:
        try:
            port = read(server).decode()
            url = 'https://127.0.0.1:' + port + '/data'
            args = client.copy()
            if args[-1].endswith('.mika'):
                code = (HERE / args[-1]).read_text()
                imports, main = code.split('func main()')
                code = (imports + (HERE / 'secure.mika').read_text() + '\nfunc main()' +
                        main.replace('HttpRequest::get("http://127.0.0.1:PORT/data")', 'secure_request()'))
                (directory / args[-1]).write_text(code.replace('PORT', port).replace('PROTOCOL', str(protocol)))
            else:
                args.extend([url, str(protocol), 'ca.pem'])
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
            start = time.perf_counter_ns()
            env = dict(os.environ, TMPDIR=str(directory))
            with subprocess.Popen(args, stdout=subprocess.PIPE, cwd=directory, env=env) as proc:
                try:
                    if read(server) != b"connected":
                        raise RuntimeError('missing handshake')
                    measured = {}
                    if "native-services" in args:
                        image, = directory.glob("astra-native-service-*/guest.elf")
                        if image.read_bytes()[:4] != b"\x7fELF":
                            raise ValueError("expected native ELF")
                        measured["guest_elf"] = fingerprint(image)
                    acknowledge(server)
                    elapsed = int(read(server))
                    stdout, _ = proc.communicate(timeout=15)
                    if proc.returncode or stdout.strip() != str((WARM + COUNT + 1) * size).encode():
                        raise RuntimeError((args, proc.returncode, stdout))
                    after = resource.getrusage(resource.RUSAGE_CHILDREN)
                    measured.update(ns_per_get=elapsed / COUNT, process_ns=time.perf_counter_ns() - start,
                                    process_cpu_ns=round((after.ru_utime + after.ru_stime -
                                                          before.ru_utime - before.ru_stime) * 1e9))
                finally:
                    if proc.poll() is None:
                        proc.kill()
            acknowledge(server)
            if server.wait(timeout=10):
                raise RuntimeError('server failed')
            return measured
        finally:
            if server.poll() is None:
                server.kill()


def main():
    parser = argparse.ArgumentParser()
    for arg in ('server', 'precise', 'astra', 'curl', 'out'):
        parser.add_argument('--' + arg, type=Path, required=True)
    parser.add_argument('--curl-library', type=Path)
    parser.add_argument('--samples', type=int, default=11)
    parser.add_argument('--revision', required=True)
    parser.add_argument('--protocol', type=int, choices=(2, 3), required=True)
    a = parser.parse_args()
    if a.samples < 1:
        parser.error('need at least one sample')
    astra = str(a.astra.resolve())
    clients = {'Mikasa Precise': [str(a.precise.resolve())],
               'Mikasa Astra VM': [astra, 'run', 'checked.mika'],
               'Mikasa Native AOT': [astra, 'native-services', 'checked.mika'],
               'Astra VM send': [astra, 'run', 'astra.mika'],
               'Native AOT send': [astra, 'native-services', 'astra.mika'],
               'C libcurl': [str(a.curl.resolve())]}
    cpu = next(s.split(':')[-1].strip() for s in Path('/proc/cpuinfo').read_text().splitlines()
               if s.startswith('model name'))
    report = dict(protocol=a.protocol, revision=a.revision, platform=platform.platform(), cpu=cpu,
                  affinity=sorted(os.sched_getaffinity(0)),
                  server=fingerprint(a.server), root=fingerprint(CA), single_connection=True,
                  flags={'precise': 'cargo build --release --locked', 'server': 'cargo build --release --locked',
                         'curl': 'cc -O3 -std=c17 with dynamic libcurl',
                         'astra': 'cargo build --release --locked -p astra-vm --bin astra'},
                  versions={tool: subprocess.check_output([cmd, '--version'], text=True).splitlines()[0]
                            for tool, cmd in [('cc','cc'), ('rustc','rustc'), ('libcurl', a.curl.resolve())]},
                  executables={k: fingerprint(v[0]) for k,v in clients.items()},
                  sources={p.name:fingerprint(p) for p in sorted(HERE.iterdir())
                           if p.is_file() and p.suffix not in ('.md','.json')},
                  engine={str(p.relative_to(ROOT)):fingerprint(p)
                          for p in sorted((ROOT/'crates/mikasa-http/src').glob('*.rs'))},
                  warmup=WARM, timed=COUNT, samples=a.samples, cases={}, seed=42)
    if a.curl_library:
        report['curl_library'] = fingerprint(a.curl_library)
    rng = random.Random(42)
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        (directory/'ca.der').write_bytes(CA.read_bytes())
        (directory/'ca.pem').write_bytes(b'-----BEGIN CERTIFICATE-----\n' +
            base64.encodebytes(CA.read_bytes()) + b'-----END CERTIFICATE-----\n')
        for size in (64, 4096, 65536):
            runs = {k: [] for k in clients}
            order = list(clients)
            orders = []
            for _ in range(a.samples):
                rng.shuffle(order)
                orders.append(order.copy())
                for key in order:
                    runs[key].append(sample(a.server.resolve(), clients[key], a.protocol, size, directory))
            medians = {k:statistics.median(run['ns_per_get'] for run in samples)
                       for k,samples in runs.items()}
            print(a.protocol, size, medians, flush=True)
            report['cases'][size] = dict(median_ns=medians, runs=runs, order=orders)
    a.out.write_text(json.dumps(report, indent=2) + '\n')


if __name__ == '__main__':
    main()
