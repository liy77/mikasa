"""Regression tests for the read benchmark's blocking child wait."""
import signal
import subprocess
import sys
import tempfile
import unittest

from runner import run


@unittest.skipUnless(sys.platform.startswith("linux"), "Linux runner")
class BlockingWaitTests(unittest.TestCase):
    def test_captures_exact_bytes_and_restores_signal_handler(self):
        previous = signal.getsignal(signal.SIGALRM)
        with tempfile.TemporaryDirectory() as cwd:
            result = run([sys.executable, "-c", "import sys; sys.stdout.buffer.write(b'a\\x00b')"], cwd)
        self.assertEqual(result.stdout, b"a\x00b")
        self.assertEqual(result.stderr, b"")
        self.assertEqual(signal.getsignal(signal.SIGALRM), previous)
        self.assertEqual(signal.getitimer(signal.ITIMER_REAL), (0.0, 0.0))

    def test_deadline_raises_and_timer_is_disarmed(self):
        with tempfile.TemporaryDirectory() as cwd:
            with self.assertRaises(subprocess.TimeoutExpired):
                run([sys.executable, "-c", "import time; time.sleep(5)"], cwd, timeout=0.05)
        self.assertEqual(signal.getitimer(signal.ITIMER_REAL), (0.0, 0.0))


if __name__ == "__main__":
    unittest.main()
