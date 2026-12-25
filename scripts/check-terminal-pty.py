#!/usr/bin/env python3
"""Linux/macOS real PTY smoke; pass a built Mikasa CLI (no external packages)."""
import os
import pathlib
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
import fcntl


def check(binary, backend, no_color):
    fixture = pathlib.Path(__file__).resolve().parent.parent / "tests/fixtures/terminal_tui_interactive.mika"
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
    original = termios.tcgetattr(slave)
    env = dict(os.environ, TERM="xterm-256color")
    env.pop("NO_COLOR", None)
    env.pop("CLICOLOR", None)
    if no_color:
        env["NO_COLOR"] = "1"
    with tempfile.TemporaryDirectory(prefix="mikasa-tui-pty-") as directory:
        proc = subprocess.Popen(
            [binary, "run", *backend, str(fixture)], cwd=directory,
            stdin=slave, stdout=slave, stderr=slave, env=env,
        )
        capture = bytearray()

        def read_until(marker, timeout=10):
            deadline = time.monotonic() + timeout
            while marker not in capture and time.monotonic() < deadline:
                if select.select([master], [], [], 0.05)[0]:
                    capture.extend(os.read(master, 65536))
                if proc.poll() is not None and not select.select([master], [], [], 0.05)[0]:
                    break
            assert marker in capture, capture.decode(errors="replace")

        def send(data):
            os.write(master, data)
            time.sleep(0.12)

        try:
            read_until(b"RGB picker")
            send(b"\x1b[C")
            send(b"\x1b[B")
            send(b"\x1b[C")
            send(b"\r")
            read_until(b"Choose an item")
            send(b"\x1b[B")
            send(b"\r")
            # Wait for the menu's alternate screen to close, then key input.
            deadline = time.monotonic() + 3
            while capture.count(b"\x1b[?1049l") < 2 and time.monotonic() < deadline:
                if select.select([master], [], [], 0.05)[0]:
                    capture.extend(os.read(master, 65536))
            time.sleep(0.25)
            send(b"\x1b[A")
            read_until(b"true")
            assert proc.wait(timeout=5) == 0
            assert b"17503518" in capture and b"11\r\n21\r\n30" in capture, capture
            assert capture.count(b"\x1b[?1049h") == 2
            assert capture.count(b"\x1b[?1049l") == 2
            assert termios.tcgetattr(slave) == original, "terminal mode not restored"
            if no_color:
                assert b";48;2;" not in capture
            else:
                assert b";48;2;" in capture
            print("passed", backend, "NO_COLOR" if no_color else "RGB")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)
            os.close(slave)


if __name__ == "__main__":
    path = str(pathlib.Path(sys.argv[1]).resolve())
    check(path, ["--backend", "vm"], False)
    check(path, ["--backend", "vm"], True)
    if sys.platform.startswith("linux") and os.uname().machine == "x86_64":
        check(path, ["--services"], False)
