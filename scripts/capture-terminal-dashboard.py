#!/usr/bin/env python3
"""Capture the dashboard's real ANSI output in a private Linux PTY.

Run a compiled terminal_dashboard executable, not a renderer substitute.
An Enter key is sent only after that process puts its own PTY into raw mode.
The optional Chromium screenshot renders the exact recorded SGR styles/text.
"""
from argparse import ArgumentParser, REMAINDER
from html import escape
from pathlib import Path
import errno
import fcntl
import os
import pty
import re
import select
import struct
import subprocess
import tempfile
import termios
import time

ROWS, COLS = 24, 76
BG, FG = '#111a29', '#d7e2f1'
WIDTH, HEIGHT = 850, 660
ANSI_COLORS = ('#101010', '#c33636', '#4db74d', '#c4a73a', '#5276c4', '#a65dbb', '#53b8ba', '#d5d9e0',
               '#77808c', '#f87171', '#86efac', '#fde68a', '#93c5fd', '#d8b4fe', '#a5f3fc', '#ffffff')
SGR = re.compile(r'\x1b\[([0-9;]*)m')


def capture(command):
    master, slave = pty.openpty()
    child = None
    before = termios.tcgetattr(slave)
    sent = False
    data = bytearray()
    try:
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', ROWS, COLS, 0, 0))
        env = dict(os.environ, TERM='xterm-256color', COLORTERM='truecolor')
        for var in ('NO_COLOR', 'CLICOLOR', 'CLICOLOR_FORCE', 'TERM_PROGRAM'):
            env.pop(var, None)
        child = subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave, env=env)
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            ready, _, _ = select.select([master], [], [], .05)
            if ready:
                try:
                    chunk = os.read(master, 65536)
                except OSError as error:
                    if error.errno != errno.EIO:
                        raise
                    chunk = b''
                data.extend(chunk)
                if len(data) > 131072:
                    raise RuntimeError('PTY output exceeds capture limit')
            if not sent and b'close preview' in data and not (termios.tcgetattr(slave)[3] & termios.ICANON):
                os.write(master, b'\r')
                sent = True
            if child.poll() is not None and not ready:
                break
        if child.wait(timeout=1) != 0:
            raise RuntimeError('Dashboard did not exit successfully: ' + data.decode('utf8', 'replace'))
        if not sent or termios.tcgetattr(slave) != before:
            raise RuntimeError('Dashboard did not receive Enter or restore the private PTY')
        if b'Session complete.' not in data or b'75%' not in data or b'\x1b[0;1;38;2;235;242;255;48;2;34;55;87m' not in data:
            raise RuntimeError('Expected real dashboard text, input result and RGB SGR not present')
        return bytes(data)
    finally:
        if child is not None and child.poll() is None:
            child.kill()
            child.wait()
        os.close(master)
        os.close(slave)


def palette(n):
    if 0 <= n < 16:
        return ANSI_COLORS[n]
    if 16 <= n < 232:
        levels = (0, 95, 135, 175, 215, 255)
        n -= 16
        return '#%02x%02x%02x' % (levels[n // 36], levels[(n // 6) % 6], levels[n % 6])
    if 232 <= n <= 255:
        v = 8 + 10 * (n - 232)
        return '#%02x%02x%02x' % (v, v, v)
    raise ValueError('Invalid palette color')


def styled_html(raw):
    data = raw.decode('utf8').replace('\r\n', '\n')
    plain = SGR.sub('', data)
    if any(ord(c) < 32 and c != '\n' for c in plain):
        raise ValueError('Unexpected controls: the capture is not a simple SGR dashboard')
    rows = plain.splitlines()
    if len(rows) > ROWS or any(len(row) > COLS for row in rows):
        raise ValueError('Captured dashboard exceeds its private PTY dimensions')
    fg, bg, bold, dim, italic, under, reverse, strike = FG, BG, False, False, False, False, False, False
    output, cursor = [], 0

    def piece(text):
        foreground, background = (bg, fg) if reverse else (fg, bg)
        style = f'color:{foreground};background-color:{background};font-weight:{700 if bold else 400};opacity:{.65 if dim else 1};font-style:{"italic" if italic else "normal"};'
        deco = ' '.join(x for x, active in (('underline', under), ('line-through', strike)) if active)
        if deco:
            style += 'text-decoration:' + deco
        return f'<span style="{style}">{escape(text)}</span>'

    for match in SGR.finditer(data):
        if match.start() > cursor:
            output.append(piece(data[cursor:match.start()]))
        codes = [int(x or '0') for x in match[1].split(';')]
        i = 0
        while i < len(codes):
            code = codes[i]
            i += 1
            if code == 0:
                fg, bg, bold, dim, italic, under, reverse, strike = FG, BG, False, False, False, False, False, False
            elif code == 1:
                bold = True
            elif code == 2:
                dim = True
            elif code == 3:
                italic = True
            elif code == 4:
                under = True
            elif code == 7:
                reverse = True
            elif code == 9:
                strike = True
            elif code in (38, 48):
                if i < len(codes) and codes[i] == 2 and i + 3 < len(codes):
                    rgb = codes[i+1:i+4]
                    if any(c < 0 or c > 255 for c in rgb):
                        raise ValueError('Invalid RGB color')
                    color = '#%02x%02x%02x' % tuple(rgb)
                    i += 4
                elif i < len(codes) and codes[i] == 5 and i + 1 < len(codes):
                    color = palette(codes[i+1])
                    i += 2
                else:
                    raise ValueError('Unsupported SGR color')
                if code == 38:
                    fg = color
                else:
                    bg = color
            else:
                raise ValueError(f'Unexpected SGR code {code}')
        cursor = match.end()
    output.append(piece(data[cursor:]))
    return ''.join(output)


def render(raw):
    # The chrome identifies the capture; all text inside <pre> is from the PTY.
    return f'''<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Terminal dashboard PTY capture</title>
<style>
*{{box-sizing:border-box}}html,body{{margin:0;width:{WIDTH}px;height:{HEIGHT}px;background:#0a101b;overflow:hidden}}
.terminal{{width:818px;margin:16px auto;border:1px solid #34445b;border-radius:13px;overflow:hidden;background:{BG};box-shadow:0 14px 28px #0007}}
.titlebar{{height:41px;display:flex;align-items:center;justify-content:space-between;padding:0 20px;background:#1d293c;border-bottom:1px solid #34445b;color:#cbd8ec;font-family:system-ui,sans-serif;font-size:13px;letter-spacing:.2px}}
.titlebar strong{{font-weight:650}}.titlebar small{{color:#9db1cb;font:12px/1 monospace}}
pre{{margin:0;height:{ROWS * 23 + 32}px;padding:16px 24px;white-space:pre;font:400 16px/23px "DejaVu Sans Mono","Cascadia Mono",monospace;color:{FG};overflow:hidden}}
</style></head><body><main class="terminal"><header class="titlebar"><strong>&gt;_&nbsp; terminal_dashboard.mika</strong><small>Linux PTY · {COLS} × {ROWS}</small></header><pre>{styled_html(raw)}</pre></main></body></html>'''


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--browser', type=Path, help='Optional installed Chromium executable for the exact ANSI PNG')
    parser.add_argument('command', nargs=REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command and args.command[0] == '--' else args.command
    if not command:
        parser.error('pass the compiled program after --')
    args.out.mkdir(parents=True, exist_ok=True)
    raw = capture(command)
    (args.out / 'terminal-dashboard.ansi').write_bytes(raw)
    html = (args.out / 'terminal-dashboard.html').resolve()
    html.write_text(render(raw), encoding='utf8')
    if args.browser:
        png = (args.out / 'terminal-dashboard.png').resolve()
        with tempfile.TemporaryDirectory(prefix='mikasa-dashboard-browser-') as profile:
            subprocess.run([str(args.browser.resolve()), '--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check', '--disable-background-networking', '--user-data-dir=' + profile, '--force-device-scale-factor=1', f'--window-size={WIDTH},{HEIGHT}', '--screenshot=' + str(png), html.as_uri()], check=True, timeout=30, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    print(f'Captured {len(raw)} exact ANSI bytes from {COLS}×{ROWS} PTY; Enter handled, terminal state restored.')


if __name__ == '__main__':
    main()
