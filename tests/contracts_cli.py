#!/usr/bin/env python3
"""Run contract regressions against freshly built Mikasa and Astra CLIs."""

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile


EXAMPLE = Path(__file__).resolve().parents[1] / "examples" / "mikasa" / "contracts.mika"
CASES = {
    "pass": (EXAMPLE.read_text(encoding="utf-8"), "12", None),
    "early": (EXAMPLE.read_text(encoding="utf-8").replace("credit(7, 5)", "credit(7, 0)"), "7", None),
    "requires": ("""
func int check(x: int) requires { x > 0 } {
    println("body executed")
    return x
}
func main() {
    println("{}", check(0))
}
""", None, "requires"),
    "ensures": ("""
func int check(x: int) ensures { result > old(x) } {
    if x == 7 { return x }
    return x + 1
}
func main() {
    println("{}", check(7))
}
""", None, "ensures"),
}


OVERFLOW = """
func int overflow_check(x: int) requires { x + 1 < 0 } { return x }
func main() {
    println("{}", overflow_check(9223372036854775807))
}
"""


def run_case(exe, case, source, expected, failure, *, rust=False, release=False):
    with tempfile.TemporaryDirectory(prefix=f"mikasa-contract-{case}-") as tmp:
        path = Path(tmp) / "main.mika"
        path.write_text(source.lstrip(), encoding="utf-8")
        (Path(tmp) / "properties.kson").write_text(
            'name = "contract_probe"\nversion = "0.1.0"\nedition = 2021\n',
            encoding="utf-8",
        )
        p = subprocess.run(
            [str(exe), *(["--release"] if release else []), "run", *(["--backend", "rust"] if rust else []), "main.mika"],
            cwd=tmp, capture_output=True,
            encoding="utf-8", errors="replace", timeout=180,
        )
    combined = p.stdout + p.stderr
    assert "running via Astra" not in combined, combined
    if case == "overflow":
        assert p.returncode != 0 and any(
            "overflow" in line.lower() and ("arithmetic" in line.lower() or "addition" in line.lower())
            for line in combined.splitlines()
        ), combined
    elif failure is not None:
        assert p.returncode != 0, f"expected error exit: {combined}"
        # A compiler syntax failure is not a contract failure. Require the
        # runtime diagnostic to identify the check, not just the source text.
        assert any(
            failure in line.lower()
            and ("violat" in line.lower() or "failed" in line.lower())
            for line in combined.splitlines()
        ), combined
        assert "body executed" not in p.stdout.splitlines(), combined
    else:
        assert p.returncode == 0, combined
        assert expected in p.stdout.splitlines(), combined


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mikasa", required=True, type=Path)
    parser.add_argument("--astra", required=True, type=Path)
    args = parser.parse_args()
    assert shutil.which("cargo") and shutil.which("rustc"), "Rust transpiler regression requires Cargo and rustc"
    for kind, exe in (("mikasa", args.mikasa), ("astra", args.astra)):
        for case, (source, expected, failure) in CASES.items():
            run_case(exe.resolve(strict=True), case, source, expected, failure, rust=kind == "mikasa")
            print(f"ok {kind}: {case}", flush=True)
        run_case(exe.resolve(strict=True), "overflow", OVERFLOW, None, None, rust=kind == "mikasa", release=kind == "mikasa")
        print(f"ok {kind}: overflow", flush=True)


if __name__ == "__main__":
    main()
