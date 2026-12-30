# Unit tests of the AOT coverage grouping. These are not coverage results.
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "aot_coverage", Path(__file__).parent / "benchmarks" / "aot_coverage.py")
cov = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cov)


class Coverage(unittest.TestCase):
    def test_selects_only_programs_with_main(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "examples" / "sub").mkdir(parents=True)
            (root / "examples" / "a.mika").write_text("func main() {}\n")
            (root / "examples" / "sub" / "b.mika").write_text("async func main() {}\n")
            (root / "examples" / "lib.mika").write_text("// func main()\nfunc mainly() {}\n")
            self.assertEqual(["examples/a.mika", "examples/sub/b.mika"], cov.examples(root))

    def test_groups_ignore_locations(self):
        def failed(name, text):
            return {"example": name, "ok": False, "error": cov.diagnostic(text, name)}

        report = cov.summarize([
            {"example": "examples/ok.mika", "ok": True},
            failed("examples/a.mika", "mikasa: examples/a.mika: needs @ 10..20: opaque"),
            failed("examples/b.mika", "\x1b[31mmikasa: examples\\b.mika: needs @ 300..400: opaque\x1b[0m"),
            failed("examples/c.mika", 'mikasa: Rust native adapter not prepared for this target: C:\\x\\a.rs; run `mikasa rust bind "C:\\x\\a.rs" --trust`'),
            failed("examples/d.mika", 'mikasa: Rust native adapter not prepared for this target: /y/b.rs; run `mikasa rust bind "/y/b.rs" --trust`'),
        ])
        self.assertEqual((5, 1, 4), (report["total"], report["ok"], report["rejected"]))
        self.assertEqual([2, 2], [len(g["examples"]) for g in report["groups"]])

    def test_empty_output(self):
        self.assertEqual("(no output)", cov.diagnostic("", "examples/a.mika"))


if __name__ == "__main__":
    unittest.main()
