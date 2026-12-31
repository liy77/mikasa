#!/usr/bin/env python3
"""Package already-built Mikasa SDK binaries and an optional Mocida renderer.

This is a developer/release tool, not part of the installer runtime. The
installer itself is ordinary .mika source executed as checked native AOT.
"""
import argparse
import hashlib
import json
import re
import shutil
import stat
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
TOOLS = ("mikasa", "astra", "mikasa-lsp", "mui-lsp", "lson")


def redirected(path: Path) -> bool:
    info = path.lstat()
    return stat.S_ISLNK(info.st_mode) or bool(
        getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    )


def regular(path: Path) -> bool:
    try:
        return path.is_file() and not redirected(path)
    except FileNotFoundError:
        return False


def check_binary(path: Path, windows: bool) -> None:
    if not regular(path):
        raise ValueError(f"Required binary missing: {path}")
    with path.open("rb") as f:
        header = f.read(64)
        if windows:
            if len(header) != 64 or header[:2] != b"MZ":
                raise ValueError(f"Not a Windows PE binary: {path}")
            f.seek(int.from_bytes(header[60:64], "little"))
            if f.read(6) != b"PE\0\0\x64\x86":
                raise ValueError(f"Not an x86-64 PE binary: {path}")
        elif (
            len(header) != 64
            or header[:6] != b"\x7fELF\x02\x01"
            or header[18:20] != b"\x3e\0"
        ):
            raise ValueError(f"Not an x86-64 ELF binary: {path}")


def copy_regular(src: Path, dst: Path) -> None:
    if not regular(src):
        raise ValueError(f"Not a regular payload file: {src}")
    shutil.copy2(src, dst)


def copy_tree(src: Path, dst: Path) -> None:
    if not src.is_dir() or redirected(src):
        raise ValueError(f"Not a regular input directory: {src}")
    dst.mkdir()
    for entry in sorted(src.iterdir()):
        target = dst / entry.name
        if redirected(entry):
            raise ValueError(f"Symlinks not permitted in package: {entry}")
        if entry.is_dir():
            copy_tree(entry, target)
        else:
            copy_regular(entry, target)


def digest(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def literal(text: str) -> str:
    # JSON's ASCII quoting/escaping for ordinary paths is also valid Mikasa.
    # Keep generated source ASCII and reject exotic or ambiguous file names.
    if not text.isascii() or any(c in text for c in "\\\0\r\n\""):
        raise ValueError(f"Unsupported package member name: {text!r}")
    return json.dumps(text)


def sdk_version(payload: Path) -> str:
    """The CalVer stamped into the staged compiler, or "" if it cannot run here."""
    for name in ("mikasa.exe", "mikasa"):
        tool = payload / "bin" / name
        if not tool.is_file():
            continue
        try:
            out = subprocess.run([str(tool.resolve()), "--version"], capture_output=True, timeout=30, cwd=payload.parent)
        except (OSError, subprocess.SubprocessError):
            return ""
        found = re.search(rb"mikasa v([0-9][0-9A-Za-z.+-]*)", out.stdout, re.I)
        return found.group(1).decode() if found else ""
    return ""


def batched(name: str, params: str, steps: list[tuple[int, str]], budget: int) -> list[str]:
    """Split ordered steps into batches of similar cost for progress updates."""
    batches, current, cost = [], [], 0
    for weight, line in steps:
        current.append(line)
        cost += weight
        if cost >= budget:
            batches.append(current)
            current, cost = [], 0
    if current:
        batches.append(current)
    lines = []
    for i, batch in enumerate(batches):
        lines += [f"func bool {name}_{i}({params}) {{", *batch, "    return true", "}"]
    args = ",".join(p.split(":")[0] for p in params.split(", "))
    lines.append(f"pub func int {name}_count() {{ return {len(batches)} }}")
    lines.append(f"pub func bool {name}(index: int, {params}) {{")
    lines += [f"    if index == {i} {{ return {name}_{i}({args}) }}" for i in range(len(batches))]
    lines += ["    return false", "}"]
    return lines


def manifest(payload: Path, output: Path) -> None:
    dirs, files = [], []
    for entry in sorted(payload.rglob("*")):
        relative = entry.relative_to(payload).as_posix()
        if redirected(entry):
            raise ValueError(f"Unexpected staged symlink: {entry}")
        if entry.is_dir():
            dirs.append(relative)
        elif regular(entry):
            files.append((relative, entry.stat().st_size, digest(entry), relative.startswith(("bin/", "lson/"))))
        else:
            raise ValueError(f"Unexpected staged entry: {entry}")
    if len(dirs) + len(files) > 512:
        raise ValueError("SDK manifest is limited to 512 members")
    if not files:
        raise ValueError("Cannot package an empty SDK")
    counts = {name: 0 for name in ["", *dirs]}
    for name in [*dirs, *(row[0] for row in files)]:
        counts[name.rpartition("/")[0]] += 1
    package_id = hashlib.sha256(json.dumps([dirs, files], separators=(",", ":")).encode()).hexdigest()
    lines = [
        "// Generated release-local payload manifest; do not hand edit.",
        'import { Fs } from @fs',
        'import { verify_file, ensure_dir, copy_verified_file, verify_directory, receipt_matches } from "./installer_core.mika"',
        "pub func bool payload_ready() { return true }",
        f'pub func string payload_id() {{ return "{package_id}" }}',
        f"pub func string payload_version() {{ return {literal(sdk_version(payload))} }}",
        f"pub func int payload_bytes() {{ return {sum(row[1] for row in files)} }}",
        f"pub func int payload_files() {{ return {len(files)} }}",
        "pub func int payload_tool_bytes(index: int) {",
    ]
    for i, tool in enumerate(TOOLS):
        folder = "lson" if tool == "lson" else "bin"
        size = sum(row[1] for row in files if row[0] in (f"{folder}/{tool}", f"{folder}/{tool}.exe"))
        lines.append(f"    if index == {i} {{ return {size} }}")
    lines += [
        "    return 0",
        "}",
        "pub func bool verify_layout(source: string, installed: bool) {",
        "    mut root_count = " + str(counts[""]),
        "    if installed { root_count += 1 }",
        "    if !verify_directory(source,root_count) { return false }",
    ]
    for name in sorted(dirs, key=lambda d: (d.count("/"), d)):
        lines.append(f"    if !verify_directory(source + {literal('/' + name)},{counts[name]}) {{ return false }}")
    if files:
        lines.append("    if installed && !receipt_matches(source,payload_id()) { return false }")
    lines += ["    return true", "}"]
    # Each file has a fixed cost, so many small files also advance the bar.
    weight = lambda size: size + 65536
    budget = max(1, sum(weight(row[1]) for row in files) // 12)
    lines += batched("verify_batch", "source: string", [
        (weight(size), f'    if !verify_file(source,{literal(name)},{size},"{sha}") {{ return false }}')
        for name, size, sha, _ in files
    ], budget)
    lines += batched("install_batch", "source: string, destination: string", [
        (0, f"    if !ensure_dir(destination,{literal(name)}) {{ return false }}")
        for name in sorted(dirs, key=lambda d: (d.count("/"), d))
    ] + [
        (weight(size), f'    if !copy_verified_file(source,destination,{literal(name)},{size},"{sha}",{str(executable).lower()}) {{ return false }}')
        for name, size, sha, executable in files
    ], budget)
    lines += [
        "pub func bool verify_payload(source: string, installed: bool) {",
        "    if !verify_layout(source,installed) { return false }",
        "    for i in 0..verify_batch_count() { if !verify_batch(i,source) { return false } }",
        "    return true",
        "}",
        "pub func bool install_payload(source: string, destination: string) {",
        "    for i in 0..install_batch_count() { if !install_batch(i,source,destination) { return false } }",
        "    return true",
        "}",
        "pub func bool uninstall_payload(destination: string) {",
    ]
    for name, size, sha, executable in reversed(files):
        lines.append(f'    if !verify_file(destination,{literal(name)},{size},"{sha}") {{ return false }}')
        lines.append(f"    if Fs::remove_file(destination + {literal('/' + name)}) != 0 {{ return false }}")
    for name in sorted(dirs, key=lambda d: (d.count("/"), d), reverse=True):
        lines.append(f"    if Fs::remove_dir(destination + {literal('/' + name)}) != 0 {{ return false }}")
    lines += ['    if !receipt_matches(destination,payload_id()) { return false }',
              '    if Fs::remove_file(destination + "/.mikasa-install-receipt") != 0 { return false }',
              "    return Fs::remove_dir(destination) == 0", "}", ""]
    output.write_text("\n".join(lines), encoding="utf-8")


def stage(bin_dir: Path, out: Path, target: str, renderer_dir: Path | None = None) -> None:
    windows = target == "windows-x86_64"
    suffix = ".exe" if windows else ""
    for name in TOOLS:
        check_binary(bin_dir / (name + suffix), windows)
    if renderer_dir is not None:
        check_binary(renderer_dir / ("mui-dev" + suffix), windows)
        if windows and not regular(renderer_dir / "mocida.dll"):
            raise ValueError("Windows renderer distribution must include mocida.dll")
    # Never merge with a previous package, source tree, or another output.
    out.mkdir()
    payload = out / "payload"
    payload.mkdir()
    (payload / "bin").mkdir()
    (payload / "lson").mkdir()
    for name in TOOLS:
        filename = name + suffix
        target_dir = "lson" if name == "lson" else "bin"
        dst = payload / target_dir / filename
        copy_regular(bin_dir / filename, dst)
        if not windows:
            dst.chmod(dst.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    for name in ("Cargo.toml",):
        copy_regular(ROOT / name, payload / name)
    copy_tree(ROOT / "std", payload / "std")
    # No stale Rust backend, Cargo manifest, absolute dev path or foreign import.
    for name in ("installer.mika", "installer_core.mika", "installer_ui.mika", "README.md"):
        copy_regular(HERE / name, out / name)
    copy_tree(HERE / "assets", out / "assets")
    manifest(payload, out / "payload.mika")
    if renderer_dir is not None:
        copy_tree(renderer_dir, out / "renderer")
    launcher = "install.cmd" if windows else "install.sh"
    copy_regular(HERE / launcher, out / launcher)
    if not windows:
        (out / launcher).chmod(0o755)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", required=True, type=Path, help="Release directory with all five SDK executables")
    parser.add_argument("--out", required=True, type=Path, help="New output directory; must not exist")
    parser.add_argument("--target", required=True, choices=("windows-x86_64", "linux-x86_64"))
    parser.add_argument("--renderer-dir", type=Path, help="Optional verified native Mocida mui-dev distribution directory")
    args = parser.parse_args()
    stage(args.bin_dir, args.out, args.target, args.renderer_dir)


if __name__ == "__main__":
    main()
