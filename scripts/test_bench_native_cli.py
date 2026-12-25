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
