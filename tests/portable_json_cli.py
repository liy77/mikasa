"""Run the portable JSON atom cases through real CLI/compiler paths."""
import argparse
import os
from pathlib import Path
import platform
import subprocess
from tempfile import TemporaryDirectory


def run_tests(mikasa, astra, jit_astra, check_wsl):
    repo = Path(__file__).resolve().parents[1]
    source = (repo / "tests/fixtures/portable_json_main.mika").read_text(encoding="utf-8")
    expected = (repo / "tests/fixtures/portable_json.expected").read_text(encoding="utf-8")
    source = source.rstrip()
    assert source.endswith("}")
    # Exercise both the exact accepted size and one byte beyond. No repeat
    # intrinsic, handle or dynamic allocation is needed inside the program.
    source = source[:-1] + '    print_kind("' + (' ' * 4095) + '0")\n'
    source += '    print_kind("' + (' ' * 4096) + '0")\n}\n'
    expected = expected.rstrip() + "\nkind 2\nerror -4\n"
    env = os.environ.copy()
    env["CARGO_NET_OFFLINE"] = "true"

    with TemporaryDirectory(prefix="portable-json-mikasa-") as directory:
        root = Path(directory)

        def run(*args):
            out = subprocess.run(
                [str(arg) for arg in args], cwd=root, env=env,
                capture_output=True, encoding="utf-8", errors="replace", timeout=180,
                check=False,
            )
            assert out.returncode == 0, out.stderr + out.stdout
            return out.stdout

        run(mikasa, "init")
        assert (root / "properties.kson").is_file()
        path = root / "main.mika"
        path.write_text(source, encoding="utf-8")
        (root / "portable_json.mika").write_bytes((repo / "std/portable_json.mika").read_bytes())
        assert run(astra, "run", path) == expected
        generated = root / "output-rust"
        output = run(mikasa, "run", "--backend", "rust", "--release", path, "-o", generated)
        assert (generated / "rust/Cargo.toml").is_file(), output
        assert output.endswith(expected), output

        native = root / ("portable.exe" if os.name == "nt" else "portable.elf")
        target = "windows-x86_64" if os.name == "nt" else "linux-x86_64"
        assert platform.machine().lower() in {"x86_64", "amd64"}, "native case requires x64"
        run(astra, "native", path, "--target", target, "-o", native)
        assert native.read_bytes()[:2] == (b"MZ" if os.name == "nt" else b"\x7fE")
        assert run(native) == expected
        if check_wsl:
            assert os.name == "nt", "--wsl requires Windows with Ubuntu WSL"
            elf = root / "portable.elf"
            run(astra, "native", path, "--target", "linux-x86_64", "-o", elf)
            assert elf.read_bytes()[:4] == b"\x7fELF"
            # Use an absolute Linux path with a neutral working directory.
            # WSL can hold a Windows working-directory handle after exit.
            linux_elf = run("wsl.exe", "-d", "Ubuntu", "--cd", "/", "--", "wslpath", "-u", elf.as_posix()).strip()
            assert run("wsl.exe", "-d", "Ubuntu", "--cd", "/", "--", linux_elf) == expected
        if jit_astra:
            assert run(jit_astra, "jit", path, "--repeat", "2", "--fuel", "10000000") == expected * 2
    print("Portable JSON atoms matched bounds, errors, and values in the selected actual backends")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mikasa", type=Path, required=True)
    parser.add_argument("--astra", type=Path, required=True)
    parser.add_argument("--jit-astra", type=Path)
    parser.add_argument("--wsl", action="store_true")
    args = parser.parse_args()
    run_tests(args.mikasa.resolve(), args.astra.resolve(),
              args.jit_astra.resolve() if args.jit_astra else None, args.wsl)
