#!/usr/bin/env python3
"""Check bounded fs using real Astra and Mikasa binaries with disposable files."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = ROOT / "examples" / "mikasa" / "portable-fs.mika"
EXPECTED = [
    r"C:\assets\ui\inventory.mui", "ação", "byte_limit_exceeded",
    "a.txt", "z.txt", "entry_limit_exceeded", "replacement",
]


def run(cwd, *args, ok=True):
    child = subprocess.run(args, cwd=cwd, capture_output=True, text=True,
                           encoding="utf-8", errors="replace", timeout=150)
    assert ((child.returncode == 0) == ok), (
        args, child.returncode, child.stdout, child.stderr
    )
    return child


def fixture(cwd, *, host_paths=False):
    source = EXAMPLE.read_text(encoding="utf-8")
    sub = cwd / "fixture"
    if host_paths:
        # Test the same host API regardless of each launcher's process cwd.
        for relative, path in (("fixture/z.txt", sub / "z.txt"), ("fixture", sub)):
            source = source.replace(json.dumps(relative), json.dumps(path.as_posix(), ensure_ascii=False))
    (cwd / "main.mika").write_text(source, encoding="utf-8")
    (cwd / "a.bin").write_bytes(b"x")
    (cwd / "z.bin").write_bytes("ação".encode())
    sub.mkdir()
    (sub / "a.txt").write_bytes(b"x")
    (sub / "z.txt").write_bytes("ação".encode())
    return sub


def output(child):
    lines = child.stdout.splitlines()
    assert lines[-len(EXPECTED):] == EXPECTED, lines
    return lines


def main():
    cli = argparse.ArgumentParser()
    cli.add_argument("--astra", required=True, type=lambda x: str(Path(x).resolve()))
    cli.add_argument("--mikasa", required=True, type=lambda x: str(Path(x).resolve()))
    args = cli.parse_args()
    with tempfile.TemporaryDirectory(prefix="mikasa-portable-fs-") as temp:
        base = Path(temp)
        # Virtual writes never persist to disk, even though the host has the same path.
        virtual = base / "virtual"
        virtual.mkdir()
        sub = fixture(virtual)
        child = run(virtual, args.astra, "test", "main.mika",
                    "--file", "fixture/a.txt=a.bin", "--file", "fixture/z.txt=z.bin")
        output(child)
        assert sub.joinpath("z.txt").read_bytes() == "ação".encode()

        for label, exe, command in [
            ("vm", args.astra, ("run", "main.mika")),
            ("transpiled", args.mikasa, ("run", "--backend", "rust", "main.mika")),
        ]:
            cwd = base / label
            cwd.mkdir()
            sub = fixture(cwd, host_paths=True)
            if label == "transpiled":
                (cwd / "properties.kson").write_text('name = "files_example"\nversion = "0.1.0"\nedition = 2021\n',
                                                     encoding="utf-8")
            child = run(cwd, exe, *command)
            assert "running via astra" not in (child.stdout + child.stderr).lower()
            if label == "transpiled":
                assert any(cwd.glob("**/__mikasa__/std/fs/src/lib.rs")), child.stdout
            output(child)
            assert sub.joinpath("z.txt").read_bytes() == b"replacement"
            assert sorted(p.name for p in sub.iterdir()) == ["a.txt", "z.txt"]

        # Explicit backend check cannot fall back on host filesystem operations.
        native = run(virtual, args.astra, "check", "main.mika", "--native", ok=False)
        assert "native" in (native.stdout + native.stderr).lower(), native.stderr
        effects = (virtual / "main.mika").read_text(encoding="utf-8").replace(
            "needs(fs, io)", "needs(io)"
        )
        (virtual / "missing-effect.mika").write_text(effects, encoding="utf-8")
        reject = run(virtual, args.astra, "test", "missing-effect.mika",
                     "--file", "fixture/a.txt=a.bin", "--file", "fixture/z.txt=z.bin", ok=False)
        assert "fs" in (reject.stdout + reject.stderr).lower(), reject.stderr
    print("portable fs: virtual, host VM, Rust transpilation and rejection paths passed")


if __name__ == "__main__":
    main()
