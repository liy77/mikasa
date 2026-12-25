#!/usr/bin/env python3
"""Measure and verify compiler-command delegation in a real frontend SDK.

The SDK frontend and legacy compiler run the same tiny checked program. This
is a startup/dispatch comparison, not a ranking of language compilation or
program throughput. Build output executables are independently run and checked.
"""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import tempfile
import time

from bench_native_cli import digest, environment, finite_p95, verify_sdk_manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mikasa', required=True)
    parser.add_argument('--baseline', required=True)
    parser.add_argument('--sdk-manifest', required=True, type=Path)
    parser.add_argument('--revision', required=True)
    parser.add_argument('--baseline-revision', required=True)
    parser.add_argument('--workspace', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--samples', default=20, type=int)
    parser.add_argument('--warmup', default=3, type=int)
    parser.add_argument('--seed', default=20261224, type=int)
    args = parser.parse_args()
    if args.samples < 1 or args.warmup < 0:
        parser.error('samples must be positive, warmup nonnegative')
    paths = {}
    for name, value in [('sdk', args.mikasa), ('baseline', args.baseline)]:
        resolved = shutil.which(value)
        if not resolved:
            parser.error(f'missing {name} executable')
        paths[name] = Path(resolved).resolve()
    sdk = verify_sdk_manifest(args.sdk_manifest, paths['sdk'], args.revision)
    report = {'schema_version': 1, 'recorded_at': datetime.now(timezone.utc).isoformat(),
              'mikasa_revision': args.revision, 'baseline_mikasa_revision': args.baseline_revision,
              'methodology': {'samples': args.samples, 'warmup': args.warmup, 'seed': args.seed,
                              'description': 'Actual SDK frontend and standalone compiler, fresh processes, randomized paired rounds. Program outputs verified; emitted native executables verified outside timed build.'},
              'sdk': sdk, 'binary_sha256': {k: digest(v) for k, v in paths.items()}, 'workloads': []}
    env = dict(os.environ, LC_ALL='C', NO_COLOR='1', CLICOLOR='0', TERM='dumb')
    ext = '.exe' if os.name == 'nt' else ''
    with tempfile.TemporaryDirectory(prefix='mikasa-frontend-delegation-', dir=args.workspace) as tmp:
        root = Path(tmp)
        report['environment'] = environment(root)
        source = root / 'hello.mika'
        source.write_text('func main() { println(42) }\n', encoding='utf-8')
        commands = {'version': ['--version'], 'help': ['--help'], 'check': ['check', str(source)],
                    'run-vm': ['run', '--backend', 'vm', str(source)],
                    'run-native': ['run', '--backend', 'native', str(source)],
                    'build-native': ['build', '--backend', 'native', str(source)]}
        def run(name, argv):
            start = time.perf_counter_ns()
            result = subprocess.run(['mikasa', *argv], executable=str(paths[name]), cwd=root,
                                    env=env, capture_output=True, timeout=120, check=False)
            ms = (time.perf_counter_ns() - start) / 1e6
            if result.returncode:
                raise RuntimeError(f'{name}: {result.stderr.decode(errors="replace")}')
            return ms, result.stdout
        rng = random.Random(args.seed)
        for label, command in commands.items():
            samples = {name: [] for name in paths}
            expected = None
            for index in range(args.warmup + args.samples):
                order = list(paths)
                rng.shuffle(order)
                for name in order:
                    argv = command
                    if label == 'build-native':
                        artifact = root / f'{name}-{index}{ext}'
                        argv = [*argv, '-o', str(artifact)]
                    ms, stdout = run(name, argv)
                    if label == 'build-native':
                        executed = subprocess.run([str(artifact)], cwd=root, capture_output=True, timeout=30, check=True)
                        if executed.stdout != b'42\n' and executed.stdout != b'42\r\n':
                            raise RuntimeError(f'{name}: emitted program returned {executed.stdout!r}')
                        artifact.unlink()
                    elif label in ('run-vm', 'run-native'):
                        if stdout not in (b'42\n', b'42\r\n'):
                            raise RuntimeError(f'{name}/{label}: unexpected program output {stdout!r}')
                    elif expected is None:
                        expected = stdout
                    elif stdout != expected:
                        raise RuntimeError(f'{name}/{label}: unexpected command output')
                    if index >= args.warmup:
                        samples[name].append(ms)
            result = {'id': label, 'results': {name: {'median_ms': statistics.median(v), 'p95_ms': finite_p95(v), 'samples_ms': v} for name, v in samples.items()}}
            report['workloads'].append(result)
            args.output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
            print(label, {name: round(v['median_ms'], 3) for name, v in result['results'].items()}, flush=True)


if __name__ == '__main__':
    main()
