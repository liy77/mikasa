#!/usr/bin/env python3
"""Exercise the actual packaged AOT entry point in a disposable directory.

Run only on a build/CI computer. No PATH or registry edits, no real GUI.
The optional Linux renderer fixture checks only IPC/button gating.
"""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def run(package: Path, mode: str, destination: Path, expected: int | tuple[int, ...], renderer: Path | None = None):
    env = os.environ.copy()
    env.update(
        MIKASA_PATH=str(package / "payload"),
        MIKASA_INSTALL_MODE=mode,
        MIKASA_INSTALL_DIR=str(destination),
        MUI_DEV_BIN=str(renderer or package / "missing-renderer"),
    )
    astra = package / "payload/bin" / ("astra.exe" if os.name == "nt" else "astra")
    out = subprocess.run(
        [str(astra), "native-services", str(package / "installer.mika"), "--timeout-seconds", "180"],
        cwd=package, env=env, capture_output=True, timeout=200,
    )
    assert out.returncode in ((expected,) if isinstance(expected,int) else expected), (mode, out.returncode, out.stdout, out.stderr)
    return out


def smoke(package: Path):
    with tempfile.TemporaryDirectory(prefix="mikasa-installer-smoke-") as tmp:
        root = Path(tmp)
        dest = root / "fresh install é"
        run(package, "verify", dest, 0)
        assert not dest.exists()
        run(package, "", dest, 1)  # no renderer: must not install
        assert not dest.exists()
        run(package, "install", Path("relative-destination"), 2)
        if os.name != "nt":
            parent_alias = root / "parent-alias"
            parent_alias.symlink_to(root, target_is_directory=True)
            run(package, "install", parent_alias / "unexpected-install", 2)
            assert not (root / "unexpected-install").exists()
            parent_alias.unlink()
        run(package, "install", dest, 0)
        assert (dest / ".mikasa-install-receipt").is_file()
        for name in ("mikasa", "astra"):
            tool = dest / "bin" / (name + (".exe" if os.name == "nt" else ""))
            subprocess.run([str(tool), "--version"], check=True, timeout=30)
        # Force the installed SDK and its actual copied std source; do not
        # discover another preinstalled Mikasa/Astra or invoke Cargo.
        program = root / "installed-stdlib.mika"
        program.write_text(
            'import { portable_scalar_count } from "./fresh install é/std/portable_data.mika"\n'
            'import { System } from @system\n'
            'func main() { match portable_scalar_count("é🐦") { Ok(n) => { println(n) } Err(_) => { println(-1) } } println(System::platform()) }\n',
            encoding="utf-8",
        )
        frontend = dest / "bin" / ("mikasa.exe" if os.name == "nt" else "mikasa")
        env = os.environ.copy()
        env["MIKASA_PATH"] = str(dest)
        env["PATH"] = str(dest / "bin")
        # Keep Windows runtime's required system directories, not arbitrary
        # PATH entries from a developer machine.
        if os.name == "nt":
            # Windows os.environ normalizes keys to uppercase; its plain
            # dict copy does not perform case-insensitive lookups.
            env["PATH"] += os.pathsep + str(Path(os.environ["SystemRoot"]) / "System32")
        sdk = subprocess.run(
            [str(frontend), "run", "--services", str(program)], cwd=root,
            env=env, capture_output=True, timeout=60,
        )
        assert sdk.returncode == 0, (sdk.stdout, sdk.stderr)
        assert sdk.stdout.decode().replace("\r\n", "\n").strip() == "2\n" + ("windows" if os.name == "nt" else "linux"), sdk.stdout
        run(package, "install", dest, 1)  # no overwrite
        metadata = dest / "Cargo.toml"
        original = metadata.read_bytes()
        metadata.write_bytes(original + b"\n# modified\n")
        run(package, "uninstall", dest, 1)
        assert metadata.read_bytes() == original + b"\n# modified\n"
        metadata.write_bytes(original)
        unexpected = dest / "unexpected.txt"
        unexpected.write_text("must not be removed", encoding="utf-8")
        run(package, "uninstall", dest, 1)
        assert unexpected.read_text(encoding="utf-8") == "must not be removed"
        assert metadata.is_file()
        unexpected.unlink()
        if os.name != "nt":
            # An intermediate directory symlink is not followed even when
            # the target looks exactly like the original installed content.
            orig_std = root / "preserved std"
            (dest / "std").rename(orig_std)
            (dest / "std").symlink_to(orig_std, target_is_directory=True)
            run(package, "uninstall", dest, 1)
            assert orig_std.is_dir() and metadata.is_file()
            (dest / "std").unlink()
            orig_std.rename(dest / "std")
        # A package directory without an install receipt is never uninstalled.
        run(package, "uninstall", package / "payload" / ".", (1,2))
        run(package, "uninstall", dest, 0)
        assert not dest.exists()

        if os.name != "nt":
            # Protocol fixture only. It reads the actual generated MocidaUI
            # view and emits a Cancel event. It is not a renderer or GUI test.
            fake = root / "cancel-renderer"
            fake.write_text(
                '#!/bin/sh\n'
                'grep -q "__MIKASA_UI_EVENT__:1:1" "$1" || exit 19\n'
                'grep -q "__MIKASA_UI_EVENT__:2:1" "$1" || exit 20\n'
                'printf "__MIKASA_UI_EVENT__:2:1\\n"\n'
                'sleep 1\n',
                encoding="utf-8",
            )
            fake.chmod(0o700)
            run(package, "", dest, 0, fake)
            assert not dest.exists()
            wrong = root / "wrong-renderer"
            wrong.write_text(
                '#!/bin/sh\n'
                'printf "__MIKASA_UI_EVENT__:1:9\\n"\n'
                'sleep 1\n',
                encoding="utf-8",
            )
            wrong.chmod(0o700)
            run(package, "", dest, 1, wrong)
            assert not dest.exists()
            confirm = root / "confirm-renderer"
            confirm.write_text(
                '#!/bin/sh\n'
                'if grep -q "__MIKASA_UI_EVENT__:1:1" "$1"; then\n'
                '    printf "__MIKASA_UI_EVENT__:1:1\\n"; exec sleep 3\n'
                'elif grep -q "__MIKASA_UI_EVENT__:2:1" "$1"; then\n'
                '    printf "__MIKASA_UI_EVENT__:2:1\\n"; exec sleep 3\n'
                'else exec sleep 120; fi\n',
                encoding="utf-8",
            )
            confirm.chmod(0o700)
            run(package, "", dest, 0, confirm)
            assert (dest / ".mikasa-install-receipt").is_file()
            run(package, "uninstall", dest, 0)
            assert not dest.exists()
    print("Native AOT installer smoke passed (no real GUI or PATH modifications).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    smoke(parser.parse_args().package.resolve())
