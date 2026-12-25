#!/usr/bin/env python3
"""Matched supplemental grep comparisons across output densities and sizes.

Uses real CLI binaries, ordered warmups/randomized rounds, independently
constructed expected bytes, and accepts exit 1 only for a no-match input.
The primary four-workload CLI receipt is produced by bench_native_cli.py.
"""
import argparse
import contextlib
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import random
import shutil
import signal
import statistics
import subprocess
import tempfile
import time

from bench_native_cli import digest, environment, finite_p95, verify_sdk_manifest

CASES = {
    'small-mixed': (40_000, 'mixed'),
    'small-sparse': (40_000, 'sparse'),
    'small-no-match': (40_000, 'none'),
    'small-dense': (40_000, 'dense'),
    'large-mixed': (1_200_000, 'mixed'),
    'large-no-match': (1_200_000, 'none'),
    'dense': (400_000, 'dense'),
    'sparse': (400_000, 'sparse'),
    'no-match': (400_000, 'none'),
    'shift-to-dense': (400_000, 'shift-dense'),
    'shift-to-sparse': (400_000, 'shift-sparse'),
    'variable-length': (250_000, 'varied'),
    'stdin-mixed': (400_000, 'mixed'),
}


def create_fixture(path, expected, count, kind, seed):
    rng = random.Random(seed)
    matches = 0
    with path.open('wb') as source, expected.open('wb') as result:
        for i in range(count):
            hit = {
                'mixed': i % 4 == 0,
                'dense': True,
                'sparse': i == count // 2,
                'none': False,
                'shift-dense': i >= count // 50,
                'shift-sparse': i < count // 50,
                'varied': i % 7 == 0,
            }[kind]
            level = 'WARN' if hit else 'INFO'
            tail = ('x' * rng.randint(0, 210)) if kind == 'varied' else 'source=unit-07 subsystem=ingest operation=decode'
            record = f'{level} event-{i+1:08d} {tail}\n'.encode()
            source.write(record)
            if hit:
                result.write(record)
                matches += 1
    return matches


def invoke(executable, argv, env, stdout, status, stdin_path=None):
    # Opening a redirected stdin is outside the timed process, like shell
    # redirection. For regular-file arguments the tool opens its own file.
    with stdin_path.open('rb') if stdin_path else contextlib.nullcontext(subprocess.DEVNULL) as source:
        start = time.perf_counter_ns()
        if hasattr(signal, 'SIGALRM'):
            # Use the same deadline for every competitor, without the timed
            # waitpid polling latency that can dominate millisecond workloads.
            def expired(signum, frame):
                raise TimeoutError('grep subprocess exceeded 120 seconds')
            previous = signal.signal(signal.SIGALRM, expired)
            try:
                with subprocess.Popen([executable, *argv], env=env, stdin=source,
                                      stdout=stdout, stderr=subprocess.PIPE) as process:
                    signal.setitimer(signal.ITIMER_REAL, 120)
                    try:
                        _, errors = process.communicate()
                    except BaseException:
                        process.kill()
                        process.communicate()
                        raise
                    finally:
                        signal.setitimer(signal.ITIMER_REAL, 0)
            finally:
                signal.setitimer(signal.ITIMER_REAL, 0)
                signal.signal(signal.SIGALRM, previous)
        else:
            process = subprocess.run([executable, *argv], env=env, stdin=source,
                                     stdout=stdout, stderr=subprocess.PIPE, timeout=120, check=False)
            errors = process.stderr
        elapsed = (time.perf_counter_ns() - start) / 1e6
    if process.returncode != status:
        raise RuntimeError(f'{executable}: expected status {status}, got {process.returncode}: {errors[:500]!r}')
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['mikasa', 'baseline-mikasa', 'ripgrep', 'bgrep', 'revision', 'baseline-revision']:
        parser.add_argument('--'+name, required=True)
    parser.add_argument('--sdk-manifest', type=Path, help='verify complete installed frontend SDK')
    parser.add_argument('--baseline-sdk-manifest', type=Path, help='verify a complete SDK used as the paired reference, not as an external rival')
    parser.add_argument('--alternate-mikasa', help='optional third Mikasa executable; separate build experiment, not an external rival')
    parser.add_argument('--alternate-build', help='required build/profile description when timing an alternate Mikasa executable')
    parser.add_argument('--alternate-sdk-manifest', type=Path, help='verify a complete SDK used as the third Mikasa executable')
    parser.add_argument('--alternate-revision', help='revision of the alternate SDK manifest')
    parser.add_argument('--startup-output', type=Path, help='separate receipt for an empty regular file (process-entry proxy; not one of the 13 scan workloads)')
    parser.add_argument('--frontend-core', type=Path, help='record pinned sibling core for a derived frontend; grep never launches it')
    parser.add_argument('--workspace', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--samples', type=int, default=20)
    parser.add_argument('--warmup', type=int, default=3)
    parser.add_argument('--seed', type=int, default=20261224)
    args = parser.parse_args()
    if args.samples < 1 or args.warmup < 0:
        parser.error('samples must be positive, warmup nonnegative')
    if bool(args.alternate_mikasa) != bool(args.alternate_build):
        parser.error('--alternate-mikasa and --alternate-build must be supplied together')
    if bool(args.alternate_sdk_manifest) != bool(args.alternate_revision) or (args.alternate_sdk_manifest and not args.alternate_mikasa):
        parser.error('alternate SDK manifest requires alternate executable and revision')
    tools = {}
    env = dict(os.environ)
    env.pop('RIPGREP_CONFIG_PATH', None)
    env.update(LC_ALL='C', NO_COLOR='1', CLICOLOR='0', TERM='dumb')
    names = ['mikasa', 'baseline_mikasa', 'ripgrep', 'bgrep']
    if args.alternate_mikasa:
        names.append('alternate_mikasa')
    for name in names:
        resolved = shutil.which(getattr(args, name))
        if not resolved:
            parser.error(f'missing {name} executable')
        path = str(Path(resolved).resolve())
        info = subprocess.run([path, '--version'], env=env, capture_output=True, check=True)
        version = (info.stdout + info.stderr).decode(errors='replace').strip().splitlines()[0]
        tools[name] = (path, version, digest(Path(path)))
    report = {'schema_version': 1, 'recorded_at': datetime.now(timezone.utc).isoformat(),
              'mikasa_revision': args.revision, 'baseline_mikasa_revision': args.baseline_revision,
              'methodology': {'samples': args.samples, 'warmup': args.warmup, 'seed': args.seed,
                              'process_wait': 'blocking communicate and waitpid; SIGALRM 120s' if hasattr(signal, 'SIGALRM') else 'subprocess.run with timeout 120s',
                              'description': 'Fresh processes, warm local files, seeded randomized interleaving, stdout to null. Exact independent expected output and exit status verified before and after timing.',
                              'cpu_affinity': sorted(os.sched_getaffinity(0)) if hasattr(os, 'sched_getaffinity') else None},
              'tools': {name: {'version': version, 'binary_sha256': sha, 'binary_size_bytes': Path(path).stat().st_size} for name, (path, version, sha) in tools.items()}, 'workloads': []}
    if args.alternate_build:
        report['methodology']['alternate_mikasa_build'] = args.alternate_build
    if args.alternate_sdk_manifest:
        report['methodology']['alternate_sdk_reference'] = verify_sdk_manifest(args.alternate_sdk_manifest, tools['alternate_mikasa'][0], args.alternate_revision)
    if args.sdk_manifest:
        report["methodology"]["sdk_frontend"] = verify_sdk_manifest(args.sdk_manifest, tools["mikasa"][0], args.revision)
    if args.baseline_sdk_manifest:
        report['methodology']['paired_sdk_reference'] = verify_sdk_manifest(args.baseline_sdk_manifest, tools['baseline_mikasa'][0], args.baseline_revision)
    if args.frontend_core:
        core = args.frontend_core.resolve()
        report['methodology']['derived_frontend'] = {'core_sha256': digest(core), 'core_size_bytes': core.stat().st_size, 'scope': 'only directly executed grep frontend measured; compiler core is a separate sibling for other commands'}
    rng = random.Random(args.seed)
    with tempfile.TemporaryDirectory(prefix='mikasa-grep-variants-', dir=args.workspace) as tmp:
        cwd = Path(tmp)
        report['environment'] = environment(cwd)
        cases = {'empty-file': (0, 'none'), **CASES} if args.startup_output else CASES
        for label, (count, kind) in cases.items():
            path, expected, actual = (cwd / x for x in ('input.log', 'expected.log', 'actual.log'))
            matched = create_fixture(path, expected, count, kind, args.seed)
            expected_size, expected_sha = expected.stat().st_size, digest(expected)
            status = 0 if matched else 1
            stdin_path = path if label.startswith('stdin-') else None
            argv = {name: (['grep'] if name in ('mikasa', 'baseline_mikasa', 'alternate_mikasa') else []) + ['-F', 'WARN', '-' if stdin_path else str(path)] for name in tools}
            samples = {name: [] for name in tools}
            def verify(name):
                with actual.open('wb') as out:
                    invoke(tools[name][0], argv[name], env, out, status, stdin_path)
                if actual.stat().st_size != expected_size or digest(actual) != expected_sha:
                    raise RuntimeError(f'{label}/{name}: output mismatch')
            for name in tools:
                verify(name)
            for round_index in range(args.warmup + args.samples):
                order = list(tools)
                rng.shuffle(order)
                for name in order:
                    ms = invoke(tools[name][0], argv[name], env, subprocess.DEVNULL, status, stdin_path)
                    if round_index >= args.warmup:
                        samples[name].append(ms)
            for name in tools:
                verify(name)
            result = {'id': label, 'rows': count, 'matches': matched, 'input_bytes': path.stat().st_size,
                      'input_sha256': digest(path), 'output_bytes': expected_size, 'output_sha256': expected_sha,
                      'exit_status': status, 'input_mode': 'stdin' if stdin_path else 'file', 'results': {name: {'median_ms': statistics.median(v), 'p95_ms': finite_p95(v), 'samples_ms': v} for name, v in samples.items()}}
            if label == 'empty-file':
                startup = {**report, 'workloads': [result]}
                startup['methodology'] = {
                    **report['methodology'],
                    'description': 'Empty regular input, same command and blocking wait as scan workloads. Process-entry proxy includes file open/check/close and process shutdown; not a direct internal scan measurement.',
                }
                args.startup_output.write_text(json.dumps(startup, indent=2) + '\n', encoding='utf-8')
            else:
                report['workloads'].append(result)
                args.output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
            print(label, {name: round(values['median_ms'], 3) for name, values in result['results'].items()}, flush=True)


if __name__ == '__main__':
    main()
