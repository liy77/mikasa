# Checks that the release workflow ships mikasa-tools without confusing updaters.
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")


def assets(suffix, ext):
    """Asset names staged for one platform, in the order GitHub lists them."""
    names = []
    for name in re.findall(r'cp "\$TDIR/[^"]+"\s+"\$OUT/([^"]+)"', WORKFLOW):
        if "apple-aarch64" in name and suffix != "macos-arm64":
            continue
        names.append(name.replace("${SUF}", suffix).replace("${EXT}", ext))
    return sorted(names)


class ReleaseAssets(unittest.TestCase):
    def platforms(self):
        found = re.findall(r'suffix: (\S+)\s+exe_ext: "([^"]*)"', WORKFLOW)
        self.assertEqual(4, len(found))
        return found

    def test_mikasa_tools_is_built_alone_and_staged(self):
        self.assertRegex(WORKFLOW, r'cargo build --release --config profile\.release\.codegen-units=1 --target "\$\{\{ matrix\.target \}\}" -p mikasa-tools --bin mikasa-tools\n')
        self.assertIn("`mikasa-tools-*`", WORKFLOW)
        for suffix, ext in self.platforms():
            self.assertIn(f"mikasa-tools-{suffix}{ext}", assets(suffix, ext))

    def test_updaters_still_pick_an_sdk_binary(self):
        # Installed updaters take the first asset that matches the platform.
        for suffix, ext in self.platforms():
            first = assets(suffix, ext)[0]
            self.assertFalse(first.startswith("mikasa-tools"), first)
            self.assertTrue(first.startswith("astra-"), first)


if __name__ == "__main__":
    unittest.main()
