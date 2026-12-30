# Unit tests of the HTTP/2 profiler and comparison runner. These are not measurements.
import importlib
import struct
import sys
import unittest
from pathlib import Path

LINUX = sys.platform.startswith("linux")
if LINUX:
    sys.path.insert(0, str(Path(__file__).parent / "benchmarks" / "http"))
    profile = importlib.import_module("profiler")
    compare = importlib.import_module("compare")


def runs(*values):
    return [{"ns_per_get": v} for v in values]


@unittest.skipUnless(LINUX, "the HTTP runners need Linux")
class Profile(unittest.TestCase):
    def test_groups_frames(self):
        self.assertEqual("syscall", profile.group("<syscall>"))
        self.assertEqual("reqwest", profile.group("<reqwest::async_impl::client::Client>::execute_request"))
        self.assertEqual("h2", profile.group("h2::codec::framed_read::decode_frame"))
        self.assertEqual("hyper-util", profile.group("hyper_util::client::legacy::pool::x"))
        self.assertEqual("other", profile.group("libc.so.6"))
        self.assertEqual("h2", profile.owner(["core::ptr::drop_in_place<h2::proto::Streams>"]))

    def test_shifted_code_and_syscalls(self):
        data = bytearray(0x200)
        struct.pack_into("<Q", data, 0x20, 0x40)
        struct.pack_into("<HH", data, 0x36, 56, 1)
        struct.pack_into("<IIQQQQ", data, 0x40, 1, 5, 0x100, 0x1100, 0x1100, 0x100)
        data[0x120:0x122] = b"\x0f\x05"
        profile.SYMBOLS["fake"] = ([0x1110], [(0x40, "f")], profile.segments(bytes(data)), bytes(data))
        self.assertEqual("f", profile.lookup("fake", 0x110, True))
        self.assertEqual("<syscall>", profile.lookup("fake", 0x122, True))
        self.assertEqual("f", profile.lookup("fake", 0x122, False))
        self.assertEqual("fake", profile.lookup("fake", 0x160, False))

    def test_summary_keeps_the_http_thread(self):
        maps, stacks = profile.parse("M 1000-2000 r-xp 00000000 08:00 1 /bin/x\nS 7 1010 1020\n")
        self.assertEqual([(0x1000, 0x2000, 0, "/bin/x")], maps)
        self.assertEqual([("7", [0x1010, 0x1020])], stacks)
        s = profile.summarize([("1", ["<syscall>", "h2::x"]), ("1", ["h2::x"]), ("2", ["<syscall>"])])
        self.assertEqual(2, s["samples"])
        self.assertEqual({"syscall": 50.0, "h2": 50.0}, s["self_percent"])
        self.assertEqual(100.0, s["inclusive_percent"]["h2"])

    def test_compare_reports_gains_and_losses(self):
        r = compare.summary(runs(100, 100, 200), runs(90, 110, 100))
        self.assertEqual(0.0, r["change_percent"])
        self.assertEqual(-10.0, r["paired_change_percent"])
        self.assertEqual(2, r["rounds_after_faster"])
        self.assertEqual(20.0, compare.summary(runs(100), runs(120))["change_percent"])
        with self.assertRaises(ValueError):
            compare.summary(runs(1), [])


if __name__ == "__main__":
    unittest.main()
