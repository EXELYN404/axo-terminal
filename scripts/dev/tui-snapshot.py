#!/usr/bin/env python3
"""Render the TUI headlessly and print the resulting screen.

The TUI cannot be eyeballed in CI, so this runs `axo tui` in a pseudo-terminal,
feeds the output into a terminal emulator (`pyte`), and prints the screen as
text. Use it to check the Axo banner, the transcript layout, or a full turn
against `scripts/dev/mock-llm.py`.

    pip install pyte
    python3 scripts/dev/tui-snapshot.py ./target/release/axo
    python3 scripts/dev/tui-snapshot.py ./target/release/axo --send "halo"

Exit code 1 when `--expect` text is missing from the screen.
"""

import argparse
import fcntl
import os
import pty
import select
import struct
import sys
import tempfile
import termios
import time


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", help="path to the axo binary")
    parser.add_argument("--send", default=None, help="line to type into the composer")
    parser.add_argument("--cols", type=int, default=100)
    parser.add_argument("--rows", type=int, default=32)
    parser.add_argument("--settle", type=float, default=1.5, help="seconds before typing")
    parser.add_argument("--wait", type=float, default=6.0, help="seconds after typing")
    parser.add_argument(
        "--expect",
        action="append",
        default=[],
        help="text that must appear on screen (repeatable)",
    )
    args = parser.parse_args()

    try:
        import pyte
    except ImportError:
        print("butuh pyte: pip install pyte", file=sys.stderr)
        return 2

    home = tempfile.mkdtemp(prefix="axo-tui-")
    pid, fd = pty.fork()
    if pid == 0:
        os.environ.update(
            {
                "AXO_HOME": home,
                "AXO_API_KEY": os.environ.get("AXO_API_KEY", "demo"),
                "AXO_BASE_URL": os.environ.get("AXO_BASE_URL", "http://127.0.0.1:8971/v1"),
                "TERM": "xterm-256color",
            }
        )
        os.execv(args.binary, [args.binary, "tui"])

    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", args.rows, args.cols, 0, 0))
    screen = pyte.Screen(args.cols, args.rows)
    stream = pyte.Stream(screen)

    def pump(seconds: float) -> None:
        deadline = time.time() + seconds
        while time.time() < deadline:
            readable, _, _ = select.select([fd], [], [], 0.2)
            if not readable:
                continue
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                return
            if not chunk:
                return
            stream.feed(chunk.decode("utf-8", "replace"))

    pump(args.settle)
    if args.send:
        os.write(fd, args.send.encode() + b"\r")
        pump(args.wait)

    lines = screen.display
    border = "+" + "-" * args.cols + "+"
    print(border)
    for line in lines:
        print("|" + line + "|")
    print(border)

    os.write(fd, b"\x03")
    time.sleep(0.2)
    try:
        os.close(fd)
    except OSError:
        pass

    if args.expect:
        text = "\n".join(lines)
        missing = [needle for needle in args.expect if needle not in text]
        if missing:
            print(f"GAGAL: teks {missing!r} tidak ada di layar", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
