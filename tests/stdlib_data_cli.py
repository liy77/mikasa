"""Exercise Mikasa-transpiled, ordinary VM, AST, and explicit native refusal."""
import argparse
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

expected = [
    "null", "true", "json_type", "7", "1.25", "true", "Ana",
    "json_integer_range", "18446744073709551615", "6", "1", "8",
    "true", "true", "true", "outra, coluna", 'uma"citação', "true", "true",
]

def test(mikasa, astra):
    source = Path(__file__).resolve().parents[1] / "examples/mikasa/data_values.mika"
    with TemporaryDirectory(prefix="mikasa-stdlib-data-") as work:
        root = Path(work)
        fixture = root / "data_values.mika"
        fixture.write_bytes(source.read_bytes())
        env = os.environ.copy()
        env.pop("CARGO_TARGET_DIR", None)
        env["CARGO_NET_OFFLINE"] = "true"
        def run(*args):
            return subprocess.run(
                [str(arg) for arg in args], cwd=root, env=env,
                capture_output=True, encoding="utf-8", errors="replace", timeout=240,
            )
        def check_run(*args):
            out = run(*args)
            assert out.returncode == 0, out.stderr + out.stdout
            # Native launcher can report build progress; compare all program
            # output, which we keep free of build log prefixes.
            lines = [line for line in out.stdout.splitlines() if line in expected]
            assert lines == expected, (out.stdout, out.stderr)
        check_run(astra, "run", fixture)
        ast = root / "data.ast"
        out = run(astra, "build", fixture, "-o", ast)
        assert out.returncode == 0 and ast.is_file(), out.stderr + out.stdout
        check_run(astra, "run", ast)
        out = run(mikasa, "init")
        assert out.returncode == 0 and (root / "properties.kson").is_file(), out.stderr + out.stdout
        generated = root / "dist"
        check_run(mikasa, "run", "--backend", "rust", fixture, "-o", generated)
        assert any(generated.glob("**/__mikasa__/std/csv_text/src/lib.rs")), "expected actual generated Rust stdlib"
        assert any(generated.glob("**/__mikasa__/std/json/src/lib.rs")), "expected actual generated Rust JSON stdlib"
        for module, fn, args in [("csv_text", "parse", '"a,b"'), ("json", "decode", '"null"')]:
            probe = root / f"{module}_unsupported.mika"
            probe.write_text(
                f"import {{ {fn} }} from @{module}\nfunc main() {{ {fn}({args}) }}\n",
                encoding="utf-8",
            )
            exe = root / f"{module}.exe"
            out = run(astra, "build", probe, "--native", "--target", "windows-x86_64", "-o", exe)
            assert out.returncode != 0 and not exe.exists(), out.stderr + out.stdout
            diagnostic = out.stderr + out.stdout
            assert "native" in diagnostic.lower() and (
                module in diagnostic or f"unknown native function `{fn}`" in diagnostic
            ), diagnostic
        print("Data stdlib: Rust + VM + AST parity; explicit native refuses host values")

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--mikasa", type=Path, required=True)
    parser.add_argument("--astra", type=Path, required=True)
    args = parser.parse_args()
    test(args.mikasa.resolve(), args.astra.resolve())
