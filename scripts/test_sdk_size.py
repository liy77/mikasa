# Unit tests of the SDK size harness. These are not measurements.
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("sdk_size", ROOT / "scripts" / "benchmarks" / "sdk_size.py")
size = importlib.util.module_from_spec(spec)
spec.loader.exec_module(size)


def manifest(path):
    return tomllib.loads((ROOT / path).read_text(encoding="utf-8"))


class SdkSize(unittest.TestCase):
    def test_identity(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, "bin")
            path.write_bytes(b"abc")
            self.assertEqual({"bytes": 3, "sha256": hashlib.sha256(b"abc").hexdigest()}, size.identity(path))

    def test_commands(self):
        self.assertEqual("cargo build --locked --release -p astra-vm --bin astra",
                         " ".join(size.command(*size.plan("astra:release"))))
        argv = size.command(*size.plan("mikasa:strip+cgu1+fatlto+abort:only-db"))
        self.assertTrue(size.describe("astra", "strip", "default").endswith(" && strip"))
        self.assertEqual(size.command("astra", "release", "default"), size.command("astra", "strip", "default"))
        for flag in ("profile.release.codegen-units=1",
                     'profile.release.lto="fat"', 'profile.release.panic="abort"', "--no-default-features"):
            self.assertIn(flag, argv)
        self.assertEqual(["--features", "db"], argv[-2:])
        self.assertNotIn("--features", size.command("astra", "strip", "none"))

    def test_plan(self):
        for spec in size.default_plan():
            size.plan(spec)
        for bad in ("astra:huge", "other:strip", "mikasa-tools:strip:none"):
            with self.assertRaises(ValueError):
                size.plan(bad)

    def test_small_profile_keeps_unwinding(self):
        profiles = manifest("Cargo.toml")["profile"]
        self.assertEqual({"inherits": "release", "strip": "symbols"}, profiles["compact-sdk"])
        self.assertEqual({"inherits": "compact-sdk", "codegen-units": 1}, profiles["compact-sdk-cgu1"])
        self.assertEqual("1", size.PROFILES["strip+cgu1"]["codegen-units"])

    def test_default_builds_stay_complete(self):
        for path in ("Cargo.toml", "crates/astra-vm/Cargo.toml"):
            features = manifest(path)["features"]
            self.assertEqual({"jit", "services"}, set(features["default"]))
            self.assertEqual(set(size.SERVICES), set(features["services"]))
        vm = manifest("crates/astra-vm/Cargo.toml")
        for dep in ("wgpu", "resvg", "image", "lopdf", "rusqlite", "postgres", "quinn", "wasmtime"):
            self.assertTrue(vm["dependencies"][dep]["optional"], dep)
            self.assertTrue(any(f"dep:{dep}" in members for members in vm["features"].values()), dep)
        for path in ("crates/mikasa-http/Cargo.toml", "crates/mikasa-ai/Cargo.toml"):
            self.assertEqual(["quic"], manifest(path)["features"]["default"])
        self.assertEqual(["services"], manifest("crates/mikasa-managed/Cargo.toml")["features"]["default"])


if __name__ == "__main__":
    unittest.main()
