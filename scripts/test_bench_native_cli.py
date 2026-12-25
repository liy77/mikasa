# Unit tests of benchmark accounting and byte verification. These are not performance results.
import hashlib
import os
from pathlib import Path
import sys
import tempfile
import unittest

import bench_native_cli as bench


class BenchmarkHarness(unittest.TestCase):
    def test_fixtures_independently(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bench.fixture(root, 8)
            import json
            events = [json.loads(line) for line in (root / "events.jsonl").read_text(encoding="utf-8").splitlines()]
            messages = b"".join((e["message"] + "\n").encode() for e in events)
            warnings = b"".join((e["message"] + "\n").encode() for e in events if e["level"] == "WARN")
            fields = b"".join(line.split(b",")[1] + b"\n" for line in (root / "fields.txt").read_bytes().splitlines())
            self.assertEqual(messages, (root / "messages.txt").read_bytes())
            self.assertEqual(warnings, (root / "warnings.txt").read_bytes())
            self.assertEqual(fields, (root / "second.txt").read_bytes())
            self.assertEqual(8, len(events))
            self.assertEqual(hashlib.sha256(warnings).hexdigest(), bench.digest(root / "warnings.txt"))

    def test_nearest_rank(self):
        self.assertEqual(19, bench.finite_p95(list(range(1, 21))))
        self.assertEqual(2, bench.finite_p95([2, 1]))

    def test_sdk_manifest_checks_both_executables_and_revision(self):
        import json
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            front = bin_dir / "mikasa"
            core = bin_dir / ("mikasa-core-" + hashlib.sha256(b"core").hexdigest())
            front.write_bytes(b"front")
            core.write_bytes(b"core")
            manifest = {"revision": "test-revision", "target": "test-target", "core": core.name,
                        "core_sha256": bench.digest(core), "files": {front.name: bench.digest(front)}}
            path = root / "sdk.json"
            path.write_text(json.dumps(manifest), encoding="utf-8")
            result = bench.verify_sdk_manifest(path, front, "test-revision")
            self.assertEqual(result["core_sha256"], bench.digest(core))
            with self.assertRaisesRegex(ValueError, "revision"):
                bench.verify_sdk_manifest(path, front, "other")
            core.write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "hash"):
                bench.verify_sdk_manifest(path, front, "test-revision")
    def test_wrong_output_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            payload = b"yes\n"
            args = ["-c", "import sys; sys.stdout.buffer.write(b'yes\\n')"]
            self.assertEqual(hashlib.sha256(payload).hexdigest(), bench.verify(sys.executable, args, Path(tmp), os.environ, 10, hashlib.sha256(payload).hexdigest(), len(payload)))
            with self.assertRaisesRegex(RuntimeError, "output mismatch"):
                bench.verify(sys.executable, args, Path(tmp), os.environ, 10, "wrong", len(payload))
            with self.assertRaisesRegex(RuntimeError, "exit 1"):
                bench.verify(sys.executable, ["-c", "raise SystemExit(1)"], Path(tmp), os.environ, 10, "wrong", 0)


if __name__ == "__main__":
    unittest.main()
