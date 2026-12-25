#!/usr/bin/env python3
"""Benchmark ten synced atomic file replacements, checking the result after each run."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import tempfile
import time

HERE = Path(__file__).resolve().parent
NAMES = ('mikasa', 'blood', 'rust', 'c')
DATA = b'Mikasa filesystem benchmark: atomic file replacement.\n'

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

# Use the same blocking wait and deadline as the read comparison.
from runner import run

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--astra', required=True)
    parser.add_argument('--blood', required=True)
    parser.add_argument('--rustc', default='rustc')
    parser.add_argument('--cc', default='cc')
    parser.add_argument('--baseline', type=Path, help='previous Mikasa executable for a matched comparison')
    parser.add_argument('--mikasa-sync-mode', choices=('osync-small', 'fsync'), default='osync-small', help='record the actual native synchronization implementation')
    parser.add_argument('--samples', type=int, default=20)
    parser.add_argument('--warmup', type=int, default=3)
    parser.add_argument('--work-dir', type=Path, help='existing filesystem directory for fixtures and executables')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    if platform.system() != 'Linux' or platform.machine() != 'x86_64': parser.error('Linux x86-64 required')
    if args.samples < 5 or args.warmup < 1: parser.error('at least five samples and one warmup required')
    tools = {}
    for name, exe in zip(NAMES, (args.astra, args.blood, args.rustc, args.cc)):
        found = shutil.which(exe)
        if not found: parser.error(f'missing {name}: {exe}')
        tools[name] = str(Path(found).absolute())
    env = dict(os.environ, LC_ALL='C', BLOOD_OBJ_CACHE='0')
    with tempfile.TemporaryDirectory(prefix='mikasa-fs-write-', dir=args.work_dir) as tmp:
        root = Path(tmp)
        project = root / 'blood-project'
        project.mkdir()
        (project / 'package.blood').write_text('Package { name: "fs-write-bench", entry: "bench.main" }\n')
        shutil.copy(HERE / 'write.blood', project / 'main.blood')
        commands = {
            'mikasa': [tools['mikasa'], 'build', '--native', '--target', 'linux-x86_64', str(HERE / 'write.mika'), '-o', str(root / 'mikasa')],
            'blood': [tools['blood'], 'build', '--release', '--opt', '3', '--lto', 'off', '-o', str(root / 'blood')],
            'rust': [tools['rust'], '--edition=2021', '-C', 'opt-level=3', str(HERE / 'write.rs'), '-o', str(root / 'rust')],
            'c': [tools['c'], '-std=c11', '-O3', str(HERE / 'write.c'), '-o', str(root / 'c')],
        }
        for name in NAMES:
            run(commands[name], project if name == 'blood' else root, env)
        names = list(NAMES)
        if args.baseline:
            shutil.copy2(args.baseline.resolve(strict=True), root / 'baseline')
            names.append('baseline')
        samples = {name: [] for name in names}
        rng = random.Random(20261225)
        for iteration in range(args.warmup + args.samples):
            order = list(names)
            rng.shuffle(order)
            for name in order:
                start = time.perf_counter_ns()
                result = run([str(root / name)], root, env)
                elapsed = (time.perf_counter_ns() - start) / 1e6
                if result.stdout != b'ok\n' or result.stderr or (root / 'output.txt').read_bytes() != DATA:
                    raise RuntimeError(f'{name}: output differs or stderr is not empty')
                if (root / 'staged.tmp').exists() or (root / 'output.txt.mikasa-tmp').exists(): raise RuntimeError(f'{name}: stale temporary file')
                if iteration >= args.warmup: samples[name].append(elapsed)
        receipt = {
            'description': f'10 sequential atomic replacements of a {len(DATA)}-byte file; exclusive sibling temp, write, full file-integrity synchronization, close and rename; no parent directory fsync. Process wall time includes startup; compilation and verification are excluded.',
            'process_wait': 'blocking pipe drain and waitpid; SIGALRM enforces 120-second subprocess deadline without polling',
            'mikasa_sync_mode': args.mikasa_sync_mode,
            'limitations': 'Successful isolated writes only. Mikasa uses its library with generated temp names, mode 0600 and a single write; other programs implement the operations directly with a fixed temp name. Blood uses mode 0644, Rust uses 0666 and C uses 0600, all subject to umask. Differences in collision handling, partial writes, cleanup, error handling and durability guarantees preclude full API equivalence.',
            'platform': platform.platform(),
            'filesystem_magic': run(['stat', '-f', '-c', '%T', str(root)], root, env).stdout.decode().strip(),
            'filesystem_type': run(['findmnt', '-n', '-o', 'FSTYPE', '--target', str(root)], root, env).stdout.decode().strip() if shutil.which('findmnt') else 'unavailable',
            'cpu': next((x.partition(':')[2].strip() for x in Path('/proc/cpuinfo').read_text().splitlines() if x.startswith('model name')), 'unknown'),
            'cpu_affinity': sorted(os.sched_getaffinity(0)), 'warmup': args.warmup, 'samples': args.samples,
            'payload_bytes': len(DATA), 'payload_sha256': hashlib.sha256(DATA).hexdigest(),
            'source_sha256': {name: sha(HERE / ('write.' + ext)) for name, ext in zip(NAMES, ('mika','blood','rs','c'))},
            'versions': {name: {'description': run([exe, '--help' if name == 'mikasa' else '--version'], root, env).stdout.decode(errors='replace').strip().splitlines()[0], 'sha256': sha(Path(exe))} for name, exe in tools.items()},
            'executables': {name: {'size': (root / name).stat().st_size, 'sha256': sha(root / name)} for name in names},
            'commands': {name: [Path(arg).name if arg.startswith('/') else arg for arg in command] for name, command in commands.items()},
            'timings': {name: {'median_ms': statistics.median(values), 'p95_ms': sorted(values)[math.ceil(.95*len(values))-1], 'samples_ms': values} for name, values in samples.items()},
        }
        sysroot = Path(run([tools['rust'], '--print', 'sysroot'], root, env).stdout.decode().strip())
        receipt['versions']['rust']['compiler_sha256'] = sha(sysroot / 'bin' / 'rustc')
        args.out.write_text(json.dumps(receipt, indent=2) + '\n')
        print({name: round(values['median_ms'], 4) for name, values in receipt['timings'].items()})

if __name__ == '__main__': main()
