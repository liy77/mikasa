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

    def parse(self, *argv):
        from unittest import mock
        with mock.patch.object(sys, "argv", ["bench", *argv]):
            return bench.options()

    def test_optional_tools_join_the_same_workloads(self):
        plain = self.parse()
        for wid, spec in bench.WORKLOADS.items():
            self.assertEqual(spec[3], bench.commands(wid, plain))
        args = self.parse("--mikasa-tools", "mikasa-tools", "--grep", "grep",
                          "--build-flags", "mikasa-tools=cargo build --release")
        self.assertEqual({"mikasa_tools": "cargo build --release"}, args.build_flags)
        for wid, spec in bench.WORKLOADS.items():
            commands = bench.commands(wid, args)
            self.assertEqual(spec[3]["mikasa"], commands["mikasa_tools"])
            self.assertEqual(wid == "literal-search", "grep" in commands)
        self.assertEqual(["-F", "WARN"], bench.commands("literal-search", args)["grep"])
        with self.assertRaises(SystemExit):
            self.parse("--build-flags", "unknown=x")

    def test_grep_is_timed_with_a_real_output_file(self):
        self.assertEqual("null", self.parse().sink)
        self.assertEqual("file", self.parse("--grep", "grep").sink)
        with self.assertRaises(SystemExit):
            self.parse("--grep", "grep", "--sink", "null")
        with tempfile.TemporaryDirectory() as tmp:
            sink = Path(tmp) / "sink.bin"
            args = ["-c", "import sys; sys.stdout.buffer.write(b'yes')"]
            for _ in range(2):
                bench.invoke_to_file(sys.executable, args, Path(tmp), os.environ, sink, 10, 3)
            with self.assertRaisesRegex(RuntimeError, "wrote 0 bytes"):
                bench.invoke_to_file(sys.executable, ["-c", "pass"], Path(tmp), os.environ, sink, 10, 3)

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
