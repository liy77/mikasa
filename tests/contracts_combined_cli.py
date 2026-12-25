"""Check that the three contract followups coexist through real CLIs."""

import argparse
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples" / "mikasa"
EXPECTED = ["12", "false", "3", "4"]


def run(exe, folder, *args):
    return subprocess.run(
        [str(exe), *map(str, args)],
        cwd=folder,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=180,
    )


def successful(out):
    assert out.returncode == 0, (out.args, out.stdout, out.stderr)


def rejected(out, diagnostic):
    assert out.returncode != 0, (out.args, out.stdout, out.stderr)
    assert diagnostic in (out.stderr + out.stdout), (out.args, out.stdout, out.stderr)
    assert "12" not in out.stdout.splitlines(), (out.args, out.stdout, out.stderr)


def check_artifact_version(path, version):
    data = path.read_bytes()
    assert data[:8] == b"ASTRABC\x00", path
    assert int.from_bytes(data[8:10], "little") == version, path
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mikasa", type=Path, required=True)
    parser.add_argument("--astra", type=Path, required=True)
    args = parser.parse_args()
    mikasa, astra = (p.resolve(strict=True) for p in (args.mikasa, args.astra))
    example = (EXAMPLES / "contracts-combined.mika").read_text(encoding="utf-8")

    with tempfile.TemporaryDirectory(prefix="mikasa-combined-contracts-") as tmp:
        folder = Path(tmp)
        src = folder / "main.mika"
        src.write_text(example, encoding="utf-8")
        (folder / "properties.kson").write_text(
            'name = "combined_contract_probe"\nversion = "0.1.0"\nedition = 2021\n',
            encoding="utf-8",
        )
        rust = run(mikasa, folder, "--release", "run", "--backend", "rust", src.name)
        successful(rust)
        assert "running via Astra" not in rust.stdout + rust.stderr, rust.stdout
        assert [line for line in rust.stdout.splitlines() if line in EXPECTED] == EXPECTED, rust.stdout
        vm = run(astra, folder, "run", src)
        successful(vm)
        assert vm.stdout.splitlines() == EXPECTED, vm.stdout

        artifact = folder / "combined.ast"
        successful(run(astra, folder, "build", src, "-o", artifact))
        v5 = check_artifact_version(artifact, 5)
        replay = run(astra, folder, "run", artifact)
        successful(replay)
        assert replay.stdout.splitlines() == EXPECTED, replay.stdout
        downgrade = folder / "downgrade.ast"
        downgrade.write_bytes(v5[:8] + b"\x04\x00" + v5[10:])
        rejected(run(astra, folder, "run", downgrade), "metadata requires Astra bytecode format v5")
        legacy = folder / "snapshot.ast"
        successful(run(astra, folder, "build", EXAMPLES / "contracts-old-field.mika", "-o", legacy))
        check_artifact_version(legacy, 4)
        replay = run(astra, folder, "run", legacy)
        successful(replay)
        assert replay.stdout.splitlines() == ["12"], replay.stdout

        src.write_text(
            example.replace("    balance: int\n", "    balance: int,\n    invariant { balance >= 0 }\n", 1)
            .replace("account.balance = account.balance + amount", "account.set_balance(account.balance + amount)"),
            encoding="utf-8",
        )
        for exe in (mikasa, astra):
            rejected(run(exe, folder, "run", *(["--backend", "rust"] if exe == mikasa else []), src.name), "invariant-bearing")

        proof = run(mikasa, folder, "verify", EXAMPLES / "verify_damage.mika", "--function", "damage_at")
        successful(proof)
        assert "3 obligation(s) proved" in proof.stdout and "0 open finding(s)" in proof.stdout, (proof.stdout, proof.stderr)

    print("Combined contract runtime, v4/v5 compatibility, explicit splice refusal, and verifier smoke passed")


if __name__ == "__main__":
    main()
