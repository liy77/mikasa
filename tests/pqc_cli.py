"""Run the same ML-KEM walkthrough on generated Rust and the ordinary Astra VM."""
import argparse
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

COMPLETE = "ML-KEM-768 exchange complete"


def test(mikasa, astra):
    source = Path(__file__).resolve().parents[1] / "examples/mikasa/ml-kem-768.mika"
    env = os.environ.copy()
    env["CARGO_NET_OFFLINE"] = "true"

    with TemporaryDirectory(prefix="mikasa-pqc-") as work:
        root = Path(work)
        path = root / source.name
        path.write_bytes(source.read_bytes())

        def run(*args):
            return subprocess.run(
                [str(arg) for arg in args],
                cwd=root, env=env, capture_output=True,
                encoding="utf-8", errors="replace", timeout=360,
                check=False,
            )

        def ok(out):
            assert out.returncode == 0, out.stderr + out.stdout
            return out

        out = ok(run(mikasa, "init"))
        assert (root / "properties.kson").is_file(), out.stdout
        plain = root / "plain.mika"
        plain.write_text('func main() { println("plain") }\n', encoding="utf-8")
        plain_dist = root / "plain-output"
        ok(run(mikasa, "build", "--backend", "rust", plain, "-o", plain_dist))
        plain_manifest = (plain_dist / "rust/Cargo.toml").read_text(encoding="utf-8")
        assert "aws-lc-rs" not in plain_manifest and "mikasa_pqc" not in plain_manifest
        assert not (plain_dist / "rust/__mikasa__/std/pqc").exists()
        dist = root / "pqc-output"
        out = ok(run(mikasa, "run", "--backend", "rust", path, "-o", dist))
        assert sum(line == COMPLETE for line in out.stdout.splitlines()) == 1, out.stdout
        manifest = dist / "rust/__mikasa__/std/pqc/Cargo.toml"
        text = manifest.read_text(encoding="utf-8")
        assert 'version = "=1.17.0"' in text and 'features = ["non-fips", "prebuilt-nasm"]' in text, text
        # Run the same kernel's unit suite in the generated library itself.
        out = ok(run("cargo", "test", "--offline", "--manifest-path", manifest))
        assert "2 passed" in out.stdout, out.stdout

        if astra:
            for command in ((astra, "run", path), (mikasa, "vm", "run", path)):
                out = ok(run(*command))
                assert out.stdout.strip() == COMPLETE, out.stdout
            artifact = root / "unsupported.ast"
            out = run(mikasa, "vm", "build", path, "-o", artifact)
            assert out.returncode != 0 and not artifact.exists(), out.stdout
            assert "pqc" in out.stderr and "ordinary source execution" in out.stderr, out.stderr

        print("PQC: generated Rust" + (" and ordinary Astra source" if astra else "") + " verified")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mikasa", type=Path, required=True)
    parser.add_argument("--astra", type=Path)
    args = parser.parse_args()
    test(args.mikasa.resolve(), args.astra.resolve() if args.astra else None)
