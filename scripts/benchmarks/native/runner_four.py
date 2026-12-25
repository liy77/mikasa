#!/usr/bin/env python3
"""Four-compiler, checked-i64 comparison on Linux x86-64.

Same source algorithms/checksums as runner.rs; Blood's independent package store
is warm during samples (like the OS page cache for the other compilers), but its
compiled-object cache is explicitly disabled. Unique output on every compile.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import resource
import shutil
import statistics
import subprocess
import tempfile
import time

CASES = {
    'recurrence': 1766709249, 'addsub': 6340620445103,
    'branch': 743708, 'calls': 28712, 'signed': 66813327,
    'links': 131068846558, 'scale': 130816,
}
LABELS = ('mikasa', 'rust', 'c', 'blood')
# Balanced Latin orders; each compiler occupies every ordinal once per cycle.
ORDER = ((0, 1, 3, 2), (1, 2, 0, 3), (2, 3, 1, 0), (3, 0, 2, 1))
FIXTURES = Path(__file__).resolve().parent


def executable(name):
    result = shutil.which(name)
    if not result:
        raise ValueError(f'missing executable: {name}')
    # Do not resolve symlinks: rustup selects by basename.
    return str(Path(result).absolute())


def run(command, cwd=None, environment=None):
    started = time.perf_counter_ns()
    result = subprocess.run(command, cwd=cwd, env=environment, capture_output=True)
    return time.perf_counter_ns() - started, result


def checked(result, label):
    if result.returncode:
        raise RuntimeError(f'{label}: {result.returncode}\n{result.stderr.decode(errors="replace")}\n{result.stdout.decode(errors="replace")}')


def sha(path):
    with open(path, 'rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def package(directory, text):
    directory.mkdir()
    (directory / 'package.blood').write_text('Package { name: "native-bench", entry: "bench.main" }\n')
    (directory / 'main.blood').write_text(text)


def scale_sources(directory):
    mika = []; rust = []; c = ['#include "checked.h"']; blood = ['namespace bench']
    for n in range(512):
        mika.append(f'func int f{n}(x: int) {{ return x + {n} }}')
        rust.append(f'fn f{n}(x: i64) -> i64 {{ x + {n} }}')
        c.append(f'static int64_t f{n}(int64_t x) {{ return add(x, {n}); }}')
        blood.append(f'fn step_{n}(x: i64) -> i64 {{ x + {n} }}')
    mika.extend(['func main() {', 'mut acc = 0'])
    rust.extend(['fn main() {', 'let mut acc = 0i64;'])
    c.extend(['int main(void) {', 'int64_t acc = 0;'])
    blood.extend(['pub fn main() needs { std.sys.Stdio } fails { std.sys.IoError } {', 'let acc: i64 = 0'])
    for n in range(512):
        mika.append(f'acc = f{n}(acc)'); rust.append(f'acc = f{n}(acc);')
        c.append(f'acc = f{n}(acc);'); blood.append(f'acc = step_{n}(acc)')
    mika.extend(['println(acc)', '}']); rust.extend(['println!("{acc}");', '}'])
    c.extend(['return answer(acc);', '}']); blood.extend(['std.sys.Stdio.write_out("$acc\\n")?', '}'])
    for ext, source in [('mika', mika), ('rs', rust), ('c', c), ('blood', blood)]:
        (directory / f'scale.{ext}').write_text('\n'.join(source) + '\n')


def build(directory, name, tool, compiler, output):
    env = os.environ.copy()
    cwd = directory
    if tool == 'mikasa':
        args = ['build', f'{name}.mika', '--backend', 'native', '--target', 'linux-x86_64']
    elif tool == 'rust':
        args = ['--edition=2021', '-C', 'opt-level=3', '-C', 'overflow-checks=yes', '-C', 'panic=abort', f'{name}.rs']
    elif tool == 'c':
        args = ['-std=c23', '-O3', f'{name}.c']
    else:
        cwd = directory / f'{name}-blood'
        env['BLOOD_OBJ_CACHE'] = '0'
        args = ['build', '--release', '--opt', '3', '--lto', 'off']
    return run([compiler, *args, '-o', str(output)], cwd=cwd, environment=env)


def probes(directory, tools):
    outcomes = {}
    for name, op, helper, a, b, reason in [
        ('add_max', '+', 'add', 2**63-1, 1, 'overflow'),
        ('sub_min', '-', 'sub', -2**63, 1, 'overflow'),
        ('mul_max', '*', 'mul', 2**63-1, 2, 'overflow'),
        ('rem_min', '%', 'rem', -2**63, -1, 'overflow'),
        ('rem_zero', '%', 'rem', 123, 0, 'zero'),
    ]:
        (directory / f'{name}.mika').write_text(f'func int probe(a: int, b: int) {{ return a {op} b }}\nfunc main() {{ println(probe({a}, {b})) }}\n')
        (directory / f'{name}.rs').write_text(f'fn probe(a:i64,b:i64)->i64 {{ a {op} b }}\nfn main() {{ println!("{{}}", probe({a}, {b})); }}\n')
        c_a = 'INT64_MIN' if a == -2**63 else str(a)
        (directory / f'{name}.c').write_text(f'#include "checked.h"\nint main(void) {{ return answer({helper}({c_a}, {b})); }}\n')
        # Express MIN without an overflowing positive literal/unary negation.
        blood_a = '(-9223372036854775807i64 - 1)' if a == -2**63 else f'{a}i64'
        package(directory / f'{name}-blood', f'namespace bench\nfn probe(a: i64, b: i64) -> i64 {{ a {op} b }}\npub fn main() needs {{ std.sys.Stdio }} fails {{ std.sys.IoError }} {{\nlet value = probe({blood_a}, {b}i64)\nstd.sys.Stdio.write_out("$value\\n")?\n}}\n')
        outcomes[name] = {}
        for tool in LABELS:
            path = directory / f'{name}-{tool}.out'
            checked(build(directory, name, tool, tools[tool], path)[1], f'{name}/{tool} compile')
            _, result = run([str(path)], cwd=directory)
            stderr = result.stderr.decode(errors='replace')
            expected = ('division_by_zero' if reason == 'zero' else 'integer_overflow') if tool == 'blood' else (reason if tool == 'rust' else 'integer overflow or division by zero')
            if result.returncode == 0 or result.stdout or expected not in stderr:
                raise RuntimeError(f'{name}/{tool}: expected {expected}, got rc={result.returncode}, stderr={stderr!r}, stdout={result.stdout!r}')
            outcomes[name][tool] = {'returncode': result.returncode, 'stderr': stderr}
    return outcomes


def summary(samples):
    ordered = sorted(samples)
    return {'median_us': statistics.median(samples) / 1000, 'p90_us': ordered[math.ceil(len(ordered) * .9) - 1] / 1000, 'raw_ns': samples}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mikasa', required=True)
    parser.add_argument('--blood', required=True)
    parser.add_argument('--rustc', default='rustc')
    parser.add_argument('--cc', default='cc')
    parser.add_argument('--warmup', type=int, default=4)
    parser.add_argument('--samples', type=int, default=12)
    parser.add_argument('--case', choices=CASES, action='append')
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--workspace', type=Path, help='Existing local workspace for temporary fixtures and executables')
    parser.add_argument('--mikasa-source-revision', help='Exact source commit used to build the Mikasa executable')
    parser.add_argument('--mikasa-build', help='Mikasa compiler build command and profile, for provenance')
    parser.add_argument('--blood-archive', type=Path, help='Optional official archive to hash for provenance')
    parser.add_argument('--wait-before-measurement', action='store_true', help='Wait for Enter after untimed probes so other builds can finish')
    args = parser.parse_args()
    if platform.system() != 'Linux' or platform.machine() != 'x86_64':
        parser.error('Linux x86-64 required')
    if args.warmup < 1 or args.samples < 1:
        parser.error('positive warmup and samples required')
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    os.environ['LC_ALL'] = 'C'
    tools = dict(zip(LABELS, map(executable, (args.mikasa, args.rustc, args.cc, args.blood))))
    versions = {}
    for label, path in tools.items():
        command = [path, '-Vv' if label == 'rust' else '--version' if label != 'blood' else '-V']
        _, result = run(command)
        checked(result, f'{label} version')
        versions[label] = {'version': result.stdout.decode(errors='replace').strip(), 'sha256': sha(path), 'command': path}
        if label == 'rust':
            # rustup's launcher and the compiler are distinct executables.
            _, sysroot = run([path, '--print', 'sysroot'])
            checked(sysroot, 'rust sysroot')
            actual = Path(sysroot.stdout.decode().strip()) / 'bin' / 'rustc'
            versions[label]['compiler_sha256'] = sha(actual)
            versions[label]['compiler_path'] = str(actual)
    if args.mikasa_source_revision:
        versions['mikasa']['source_revision'] = args.mikasa_source_revision
    if args.mikasa_build:
        versions['mikasa']['build'] = args.mikasa_build
    if args.blood_archive:
        versions['blood']['release_archive'] = args.blood_archive.name
        versions['blood']['release_archive_sha256'] = sha(args.blood_archive)
    # Blood invokes a native Clang linker driver; record the actual driver
    # and lld when present, rather than implying its compiler hash alone
    # captures every dependency involved in creating a native executable.
    blood_cc = os.environ.get('BLOOD_CC') or shutil.which('clang')
    if blood_cc:
        driver = executable(blood_cc)
        _, result = run([driver, '--version'])
        checked(result, 'Blood linker driver version')
        versions['blood']['linker_driver'] = {'version': result.stdout.decode(errors='replace').strip(), 'sha256': sha(driver), 'command': driver}
    lld = shutil.which('ld.lld')
    if lld:
        _, result = run([lld, '--version'])
        checked(result, 'lld version')
        versions['blood']['lld'] = {'version': result.stdout.decode(errors='replace').strip(), 'sha256': sha(lld), 'command': lld}
    cpus = sorted(os.sched_getaffinity(0))
    receipt = {'schema_version': 2, 'recorded_at': datetime.now(timezone.utc).isoformat(), 'platform': platform.platform(), 'cpu': next((x.partition(':')[2].strip() for x in Path('/proc/cpuinfo').read_text().splitlines() if x.startswith('model name')), 'unknown'), 'affinity': cpus, 'warmup': args.warmup, 'samples': args.samples, 'versions': versions,
               'commands': {'mikasa': 'build SOURCE --backend native --target linux-x86_64 -o OUT', 'rust': '--edition=2021 -C opt-level=3 -C overflow-checks=yes -C panic=abort SOURCE -o OUT', 'c': '-std=c23 -O3 SOURCE -o OUT', 'blood': 'BLOOD_OBJ_CACHE=0 blood build --release --opt 3 --lto off -o OUT (warm project store)'}, 'cases': {}}
    output = args.out.absolute()
    def save():
        output.write_text(json.dumps(receipt, indent=2) + '\n')
    with tempfile.TemporaryDirectory(prefix='mikasa-native-four-', dir=args.workspace) as tmp:
        directory = Path(tmp)
        filesystem = subprocess.run(['stat', '-f', '-c', '%T', str(directory)], capture_output=True, text=True, check=True)
        receipt['filesystem'] = filesystem.stdout.strip()
        receipt['checked_header_sha256'] = sha(FIXTURES / 'checked.h')
        receipt['methodology'] = {'process_timing': 'blocking subprocess.run, includes startup and output capture', 'order': 'balanced Latin orders', 'artifact_sizes': 'actual unstripped outputs, per measured compilation; SHA-256 checked again before execution', 'output_verification': 'exact expected stdout bytes, empty stderr, successful exit for every warmup and measured run', 'scale_run': 'checksum verified, runtime deliberately omitted'}
        shutil.copy(FIXTURES / 'checked.h', directory)
        scale_sources(directory)
        for name in args.case or CASES:
            if name != 'scale':
                for ext in ('mika', 'rs', 'c', 'blood'):
                    shutil.copy(FIXTURES / f'{name}.{ext}', directory)
            package(directory / f'{name}-blood', (directory / f'{name}.blood').read_text())
        receipt['probes'] = probes(directory, tools)
        print('checked overflow/remainder probes: all four passed', flush=True)
        save()
        if args.wait_before_measurement:
            input('Probes complete. Press Enter when the benchmark host is quiet: ')
        for name in args.case or CASES:
            measurements = {phase: {label: [] for label in LABELS} for phase in ('compile', 'run')}
            sizes = {label: [] for label in LABELS}
            binary_hashes = {label: [] for label in LABELS}
            expected = f'{CASES[name]}\n'.encode()
            for phase in measurements:
                for index in range(args.warmup + args.samples):
                    order = ORDER[index % len(ORDER)]
                    for tool_idx in order:
                        tool = LABELS[tool_idx]
                        path = directory / f'{name}-{tool}-{index}.out'
                        if phase == 'compile':
                            elapsed, result = build(directory, name, tool, tools[tool], path)
                        else:
                            if index >= args.warmup:
                                sample_index = index - args.warmup
                                if path.stat().st_size != sizes[tool][sample_index] or sha(path) != binary_hashes[tool][sample_index]:
                                    raise RuntimeError(f'{name}/{tool}: measured executable changed before execution')
                            elapsed, result = run([str(path)], cwd=directory)
                            if result.stdout != expected or result.stderr:
                                raise RuntimeError(f'{name}/{tool}: expected {expected!r}, got {result.stdout!r}, {result.stderr!r}')
                            path.unlink()
                        checked(result, f'{name}/{tool}/{phase}')
                        if index >= args.warmup:
                            measurements[phase][tool].append(elapsed)
                            if phase == 'compile':
                                sizes[tool].append(path.stat().st_size)
                                binary_hashes[tool].append(sha(path))
            # Runtime of the scale case is not a meaningful comparison: every
            # compiler may fold all 512 calls, but we still verify the checksum.
            if name == 'scale':
                del measurements['run']
            receipt['cases'][name] = {'checksum': CASES[name], 'source_sha256': {tool: sha(directory / f'{name}.{ext}') for tool, ext in zip(LABELS, ('mika', 'rs', 'c', 'blood'))}, 'timings': {phase: {tool: summary(samples) for tool, samples in values.items()} for phase, values in measurements.items()}, 'executable_size_bytes': {tool: {'samples': sizes[tool], 'sha256': sorted(set(binary_hashes[tool])), 'sample_sha256': binary_hashes[tool]} for tool in LABELS}, 'output_verification': {'stdout_sha256': hashlib.sha256(expected).hexdigest(), 'stdout_bytes': len(expected), 'exit_status': 0, 'stderr_bytes': 0, 'verified_runs': {tool: args.warmup + args.samples for tool in LABELS}}}
            save()
            print(name, json.dumps({phase: {tool: round(statistics.median(samples) / 1000, 3) for tool, samples in values.items()} for phase, values in measurements.items()}), flush=True)


if __name__ == '__main__':
    main()
