#!/usr/bin/env python3
"""Build and package a complete, version-pinned Mikasa frontend SDK.

The installed `bin/mikasa` executes the shared host tools directly and loads
its adjacent compiler core only for other commands. The ordinary single-file
`cargo build --bin mikasa` executable and legacy release assets are unchanged.
This staging route does not modify PATH or an existing installation.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent


def sha256(path):
    h = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def command(args, env=None):
    subprocess.run(args, cwd=ROOT, env=env, check=True)


def host_target():
    info = subprocess.check_output(['rustc', '-vV'], text=True)
    return next(line.split(':', 1)[1].strip() for line in info.splitlines() if line.startswith('host:'))


def revision():
    try:
        return subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT,
                                       text=True, stderr=subprocess.DEVNULL).strip()
    except (OSError, subprocess.CalledProcessError):
        return 'unknown'


def copy_executable(source, target):
    if not source.is_file():
        raise FileNotFoundError(source)
    shutil.copyfile(source, target)
    target.chmod(0o755)
    if sha256(source) != sha256(target):
        raise RuntimeError(f'copy verification failed: {target.name}')


def package(args):
    target = args.target or host_target()
    ext = '.exe' if 'windows' in target else ''
    target_dir = args.target_dir.absolute()
    out = args.out.absolute()
    archive = args.archive.absolute() if args.archive else None
    if out.exists() or out.is_symlink() or (archive and (archive.exists() or archive.is_symlink())):
        raise FileExistsError('output directory/archive must not already exist')
    out.parent.mkdir(parents=True, exist_ok=True)
    flags = ['cargo', 'build', '--locked', '--release', '--target', target, '--target-dir', str(target_dir)]
    if args.jobs:
        flags.extend(['-j', str(args.jobs)])
    packages = ['-p', 'mikasa', '--bin', 'mikasa', '-p', 'astra-vm', '--bin', 'astra']
    if args.with_lsp:
        packages.extend(['-p', 'mikasa-lsp', '--bin', 'mikasa-lsp'])
    command(flags + packages)
    release = target_dir / target / 'release'
    core = release / ('mikasa' + ext)
    core_hash = sha256(core)
    core_name = f'mikasa-core-{core_hash}{ext}'
    build_env = dict(os.environ, MIKASA_CORE_NAME=core_name)
    command(flags + ['-p', 'mikasa-frontend', '--bin', 'mikasa-frontend'], env=build_env)
    frontend = release / ('mikasa-frontend' + ext)
    with tempfile.TemporaryDirectory(prefix='.mikasa-sdk-', dir=out.parent) as temp:
        stage = Path(temp) / 'sdk'
        bin_dir = stage / 'bin'
        bin_dir.mkdir(parents=True)
        copy_executable(core, bin_dir / core_name)
        copy_executable(frontend, bin_dir / ('mikasa' + ext))
        copy_executable(frontend, bin_dir / ('cforge' + ext))
        copy_executable(release / ('astra' + ext), bin_dir / ('astra' + ext))
        if args.with_lsp:
            copy_executable(release / ('mikasa-lsp' + ext), bin_dir / ('mikasa-lsp' + ext))
        manifest = {'schema_version': 1, 'revision': args.revision or revision(), 'target': target,
                    'core': core_name, 'core_sha256': core_hash,
                    'files': {path.name: sha256(path) for path in sorted(bin_dir.iterdir())}}
        (stage / 'sdk.json').write_text(json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
        (stage / 'README.txt').write_text(
            'Mikasa paired SDK\n\nRun bin/mikasa or add bin to PATH. Keep all files in bin together.\n'
            'The compiler core is pinned by name; do not rename it. Update this experimental\n'
            'paired SDK by building/extracting a complete new SDK. The legacy standalone\n'
            'Mikasa executable retains its original update behavior.\n', encoding='utf-8')
        # Do not replace an existing installation. The directory is staged atomically.
        stage.rename(out)
    if archive:
        archive.parent.mkdir(parents=True, exist_ok=True)
        if archive.name.endswith('.zip'):
            with zipfile.ZipFile(archive, 'x', compression=zipfile.ZIP_DEFLATED) as result:
                for path in sorted(out.rglob('*')):
                    if path.is_file():
                        result.write(path, path.relative_to(out).as_posix())
        elif archive.name.endswith('.tar.gz'):
            with tarfile.open(archive, 'x:gz') as result:
                for path in sorted(out.rglob('*')):
                    if path.is_file():
                        result.add(path, arcname=path.relative_to(out).as_posix(), recursive=False)
        else:
            raise ValueError('--archive must end in .zip or .tar.gz')
    print(json.dumps(manifest, indent=2))
    print(f'Complete SDK: {out / "bin" / ("mikasa" + ext)}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', help='Rust target triple; default host target')
    parser.add_argument('--target-dir', type=Path, default=ROOT / 'target')
    parser.add_argument('--out', type=Path, required=True, help='new SDK directory (must not exist)')
    parser.add_argument('--archive', type=Path, help='optional new .zip or .tar.gz SDK archive')
    parser.add_argument('--revision', help='exact source revision, useful for exported source trees')
    parser.add_argument('--with-lsp', action='store_true')
    parser.add_argument('-j', '--jobs', type=int)
    args = parser.parse_args()
    if args.jobs is not None and args.jobs < 1:
        parser.error('--jobs must be positive')
    if args.archive and not args.archive.name.endswith(('.zip', '.tar.gz')):
        parser.error('--archive must end in .zip or .tar.gz')
    package(args)


if __name__ == '__main__':
    main()
