#!/usr/bin/env python3
"""Render the real `axo tui` screen to a PNG.

The TUI only exists inside a terminal, so a screenshot has to come from the
program itself: this runs the binary in a pseudo-terminal, replays its output
into a terminal emulator (`pyte`), then draws the emulator's cell grid with
Pillow. Colours, the plush banner and the composer all come from the real
process, not from a mock-up.

    pip install pyte pillow
    python3 scripts/dev/tui-png.py ./target/release/axo out.png
    python3 scripts/dev/tui-png.py ./target/release/axo out.png --send "halo" --wait 30
"""

import argparse
import fcntl
import os
import pty
import select
import struct
import sys
import termios
import time

import pyte
from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
FONT_BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"

# Material-ish terminal colours, the same shape pyte reports.
PALETTE = {
    "default": ("#e6ded8", "#140a10"),
    "black": ("#3b2a33", "#140a10"),
    "red": ("#f2617a", "#140a10"),
    "green": ("#8bd450", "#140a10"),
    "brown": ("#e0b155", "#140a10"),
    "blue": ("#7aa6f0", "#140a10"),
    "magenta": ("#f0a0d0", "#140a10"),
    "cyan": ("#7fd6c8", "#140a10"),
    "white": ("#f4eee9", "#140a10"),
}


def cell_colors(cell) -> tuple[str, str]:
    fg = cell.fg if cell.fg not in (None, "default") else "default"
    bg = cell.bg if cell.bg not in (None, "default") else "default"
    fgc = PALETTE.get(fg, PALETTE["default"])[0]
    bgc = PALETTE.get(bg, (None, PALETTE["default"][1]))[1] if bg == "default" else PALETTE.get(bg, ("#e6ded8", "#140a10"))[0]
    if cell.reverse:
        fgc, bgc = bgc, fgc
    return fgc, bgc


def run(binary: str, send: str | None, cols: int, rows: int, settle: float, wait: float) -> pyte.Screen:
    screen = pyte.Screen(cols, rows)
    stream = pyte.ByteStream(screen)
    child, fd = pty.fork()
    if child == 0:
        os.environ["TERM"] = "xterm-256color"
        os.environ.setdefault("COLUMNS", str(cols))
        os.environ.setdefault("LINES", str(rows))
        os.execv(binary, [binary, "tui"])

    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    def pump(seconds: float) -> None:
        deadline = time.time() + seconds
        while time.time() < deadline:
            ready, _, _ = select.select([fd], [], [], 0.1)
            if not ready:
                continue
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                return
            if not chunk:
                return
            stream.feed(chunk)

    pump(settle)
    if send:
        os.write(fd, send.encode() + b"\r")
        pump(wait)
    try:
        os.kill(child, 9)
    except ProcessLookupError:
        pass
    return screen


def draw(screen: pyte.Screen, cols: int, rows: int, scale: int) -> Image.Image:
    base = ImageFont.truetype(FONT, 16 * scale)
    bold = ImageFont.truetype(FONT_BOLD, 16 * scale)
    cw = base.getlength("M")
    # Row height must equal the block glyph's height, otherwise the plush
    # banner tiles with dark seams between rows.
    bbox = base.getbbox("█")
    ch = bbox[3] - bbox[1]
    top = -bbox[1]
    pad = 18 * scale
    image = Image.new("RGB", (int(cw * cols + pad * 2), ch * rows + pad * 2), "#140a10")
    pen = ImageDraw.Draw(image)
    for y in range(rows):
        for x in range(cols):
            cell = screen.buffer[y][x]
            fg, bg = cell_colors(cell)
            if bg != PALETTE["default"][1]:
                pen.rectangle(
                    [pad + x * cw, pad + y * ch, pad + (x + 1) * cw, pad + (y + 1) * ch],
                    fill=bg,
                )
            if not cell.data.strip():
                continue
            pen.text(
                (pad + x * cw, pad + y * ch + top),
                cell.data,
                font=bold if cell.bold else base,
                fill=fg,
            )
    return image


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("out")
    parser.add_argument("--send", default=None)
    parser.add_argument("--cols", type=int, default=110)
    parser.add_argument("--rows", type=int, default=34)
    parser.add_argument("--settle", type=float, default=2.0)
    parser.add_argument("--wait", type=float, default=5.0)
    parser.add_argument("--scale", type=int, default=1)
    args = parser.parse_args()

    screen = run(args.binary, args.send, args.cols, args.rows, args.settle, args.wait)
    draw(screen, args.cols, args.rows, args.scale).save(args.out)
    print(f"wrote {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
