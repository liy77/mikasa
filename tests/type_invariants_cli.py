#!/usr/bin/env python3
"""Exercise type invariants through both user-facing CLIs."""
import argparse
from pathlib import Path
import subprocess
import tempfile


BASE = (Path(__file__).resolve().parents[1] / "examples/mikasa/type_invariants.mika").read_text(encoding="utf-8")
EXPECTED = ["false", "3", "4", "99"]


def run(exe, directory, *args, failure=None):
    p = subprocess.run([str(exe), *args], cwd=directory, capture_output=True,
                       encoding="utf-8", errors="replace", timeout=180)
    log = p.stdout + p.stderr
    if failure:
        assert p.returncode != 0 and failure in p.stderr, (args, log)
    else:
        assert p.returncode == 0, (args, log)
    return p.stdout.splitlines()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mikasa", required=True, type=Path)
    parser.add_argument("--astra", required=True, type=Path)
    parser.add_argument("--jit", action="store_true", help="Astra was explicitly built with JIT enabled")
    args = parser.parse_args()
    mikasa, astra = [tool.resolve(strict=True) for tool in (args.mikasa, args.astra)]
    with tempfile.TemporaryDirectory(prefix="mikasa-invariant-cli-") as scratch:
        directory = Path(scratch)
        (directory / "properties.kson").write_text(
            'name = "invariant_probe"\nversion = "0.1.0"\nedition = 2021\n', encoding="utf-8")
        source = directory / "main.mika"
        for spec, replacement in (("literal", BASE),
                                  ("constructor", BASE.replace("Inventory { quantity: 3, capacity: 5 }", "Inventory::new(3, 5)"))):
            source.write_text(replacement, encoding="utf-8")
            for tool in [mikasa, astra]:
                output = run(tool, directory, "run", *(["--backend", "rust"] if tool == mikasa else []), "main.mika")
                assert [x for x in output if x in EXPECTED] == EXPECTED, (spec, tool, output)
        source.write_text(BASE, encoding="utf-8")
        run(astra, directory, "build", "main.mika", "-o", "public.ast")
        assert int.from_bytes((directory / "public.ast").read_bytes()[8:10], "little") == 5
        assert run(astra, directory, "run", "public.ast") == EXPECTED
        for route in [["run", "--owned", "main.mika"],
                      ["build", "--owned", "main.mika", "-o", "owned.ast"],
                      ["check", "--native", "--target", "windows-x86_64", "main.mika"]]:
            run(astra, directory, *route, failure="type invariants are not supported")
        assert not (directory / "owned.ast").exists()
        if args.jit:
            run(astra, directory, "jit", "main.mika", failure="type invariants are not supported")
        source.write_text(BASE.replace("inventory.quantity = 4", "inventory.quantity = 40"), encoding="utf-8")
        for tool in [mikasa, astra]:
            run(tool, directory, *(["--release"] if tool == mikasa else []),
                "run", *(["--backend", "rust"] if tool == mikasa else []),
                "main.mika", failure="type invariant failed for Inventory")
        print("type invariants: literal and constructor; transactional setter/write; Astra v5 and strict backends")


if __name__ == "__main__":
    main()
