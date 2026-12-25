#!/usr/bin/env python3
"""Matched process-entry proxy, with separate glibc linker diagnostics.

An empty regular file exercises the same grep path and exit contract as the
scan fixtures. This is not a direct measurement of internal scan time.
"""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import random
import re
import shutil
import statistics
import subprocess
import tempfile

from bench_native_cli import digest, environment, finite_p95
from bench_native_grep_variants import invoke


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mikasa', action='append', required=True, metavar='NAME=EXECUTABLE')
    parser.add_argument('--bgrep', required=True)
    parser.add_argument('--ripgrep', required=True)
    parser.add_argument('--workspace', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--samples', type=int, default=100)
    parser.add_argument('--warmup', type=int, default=5)
    parser.add_argument('--seed', type=int, default=20261225)
    parser.add_argument('--loader-diagnostics', type=int, default=8,
                        help='additional untimed LD_DEBUG runs per Mikasa on glibc Linux; 0 disables')
    args = parser.parse_args()
    if args.samples < 1 or args.warmup < 0 or args.loader_diagnostics < 0:
        parser.error('samples must be positive and warmups/diagnostic runs nonnegative')
    names = {}
    for spec in args.mikasa:
        name, sep, executable = spec.partition('=')
        if not sep or not name or not executable or name in names or name in ('blood', 'ripgrep'):
            parser.error('--mikasa requires a unique NAME=EXECUTABLE (not blood/ripgrep)')
        names[name] = executable
    mikasa_names = set(names)
    names.update(blood=args.bgrep, ripgrep=args.ripgrep)
    tools = {}
    env = dict(os.environ, LC_ALL='C', NO_COLOR='1', CLICOLOR='0', TERM='dumb')
    for key in ('RIPGREP_CONFIG_PATH', 'LD_DEBUG', 'LD_DEBUG_OUTPUT'):
        env.pop(key, None)
    report = {
        'schema_version': 1,
        'recorded_at': datetime.now(timezone.utc).isoformat(),
        'methodology': {
            'samples': args.samples, 'warmup': args.warmup, 'seed': args.seed,
            'description': 'Empty regular file using identical grep arguments, randomized interleaving, blocking wait, verified empty output and exit 1. Includes process startup, file open/check/close and shutdown; not internal scan time.',
            'loader_diagnostics': 'Separate untimed LD_DEBUG=statistics calls, if available; excludes instrumentation overhead from benchmark',
            'cpu_affinity': sorted(os.sched_getaffinity(0)) if hasattr(os, 'sched_getaffinity') else None,
        },
        'tools': {}, 'results': {}, 'loader_diagnostics': {},
    }
    for name, executable in names.items():
        resolved = shutil.which(executable)
        if not resolved:
            parser.error(f'missing executable {name}')
        path = Path(resolved).resolve()
        version = subprocess.check_output([path, '--version'], env=env, stderr=subprocess.STDOUT, text=True)
        tools[name] = path
        report['tools'][name] = {'binary_sha256': digest(path), 'binary_size_bytes': path.stat().st_size,
                                 'version': version.splitlines()[0]}
    rng = random.Random(args.seed)
    with tempfile.TemporaryDirectory(dir=args.workspace, prefix='mikasa-entry-') as tmp:
        path = Path(tmp) / 'input.log'
        path.write_bytes(b'')
        report['environment'] = environment(Path(tmp))
        report['input_sha256'] = digest(path)
        report['expected_output_sha256'] = digest(path)
        report['exit_status'] = 1
        commands = {name: (['grep'] if name in mikasa_names else []) + ['-F', 'WARN', str(path)]
                    for name in tools}
        def verify(name):
            proc = subprocess.run([tools[name], *commands[name]], env=env, capture_output=True, timeout=120)
            if proc.returncode != 1 or proc.stdout != b'':
                raise RuntimeError(f'{name}: invalid empty input result, {proc.returncode}: {proc.stderr[:500]!r}')
        times = {name: [] for name in tools}
        for name in tools:
            verify(name)
        for i in range(args.warmup + args.samples):
            order = list(tools)
            rng.shuffle(order)
            for name in order:
                value = invoke(tools[name], commands[name], env, subprocess.DEVNULL, 1)
                if i >= args.warmup:
                    times[name].append(value)
        for name, values in times.items():
            verify(name)
            report['results'][name] = {'median_ms': statistics.median(values),
                                        'p95_ms': finite_p95(values), 'samples_ms': values}
        for name in sorted(mikasa_names):
            data = []
            for _ in range(args.loader_diagnostics):
                proc = subprocess.run([tools[name], *commands[name]], env=dict(env, LD_DEBUG='statistics'),
                                      capture_output=True, text=True, timeout=120)
                if proc.returncode != 1 or proc.stdout:
                    raise RuntimeError(f'{name}: invalid diagnostic result')
                def get(key):
                    match = re.search(key + r':\s+(\d+)', proc.stderr)
                    return int(match.group(1)) if match else None
                data.append({'loader_cycles': get('total startup time in dynamic loader'),
                             'relocation_cycles': get('time needed for relocation'),
                             'relative_relocations': get('number of relative relocations')})
            report['loader_diagnostics'][name] = data
    args.output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print({name: round(values['median_ms'], 3) for name, values in report['results'].items()})


if __name__ == '__main__':
    main()
