#!/usr/bin/env python3
"""Render the Android launcher icons from the Axo artwork.

The mascot ships as one PNG (white page, soft pink fur). This script knocks the
page out, then writes every density the launcher and the adaptive icon need, so
the icon never drifts from `assets/axo-mascot.png`.

    python3 scripts/dev/make-launcher-icons.py
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "assets" / "axo-mascot.png"
RES = ROOT / "android-app" / "app" / "src" / "main" / "res"

BACKGROUND = (255, 246, 248, 255)  # cream, matches the mascot's face
DENSITIES = {"mdpi": 1.0, "hdpi": 1.5, "xhdpi": 2.0, "xxhdpi": 3.0, "xxxhdpi": 4.0}


def cut_out(image: Image.Image) -> Image.Image:
    """Flood the flat white page away from the corners, then soften the edge."""
    work = image.convert("RGBA").copy()
    width, height = work.size
    for seed in [(0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1)]:
        ImageDraw.floodfill(work, seed, (255, 255, 255, 0), thresh=42)
    work.putalpha(work.split()[3].filter(ImageFilter.GaussianBlur(0.6)))
    return work


def rounded_mask(size: int, radius_ratio: float) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(mask)
    draw.rounded_rectangle((0, 0, size - 1, size - 1), radius=int(size * radius_ratio), fill=255)
    return mask


def circle_mask(size: int) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).ellipse((0, 0, size - 1, size - 1), fill=255)
    return mask


def scaled(art: Image.Image, box: int, fill: float) -> Image.Image:
    """Fit the artwork inside `box` at `fill` of the box, centred."""
    target = max(1, int(box * fill))
    ratio = target / max(art.size)
    resized = art.resize(
        (max(1, round(art.width * ratio)), max(1, round(art.height * ratio))),
        Image.LANCZOS,
    )
    canvas = Image.new("RGBA", (box, box), (0, 0, 0, 0))
    canvas.alpha_composite(resized, ((box - resized.width) // 2, (box - resized.height) // 2))
    return canvas


def main() -> None:
    art = cut_out(Image.open(SOURCE))

    for name, scale in DENSITIES.items():
        folder = RES / f"mipmap-{name}"
        folder.mkdir(parents=True, exist_ok=True)

        legacy = 48 * scale
        size = int(legacy)
        plate = Image.new("RGBA", (size, size), BACKGROUND)
        plate.alpha_composite(scaled(art, size, 0.86))
        square = plate.copy()
        square.putalpha(rounded_mask(size, 0.22))
        square.save(folder / "ic_launcher.png")

        round_plate = plate.copy()
        round_plate.putalpha(circle_mask(size))
        round_plate.save(folder / "ic_launcher_round.png")

        # Adaptive foreground: 108dp canvas, artwork inside the 66dp safe zone.
        adaptive = int(108 * scale)
        scaled(art, adaptive, 0.60).save(folder / "ic_launcher_foreground.png")

    anydpi = RES / "mipmap-anydpi-v26"
    anydpi.mkdir(parents=True, exist_ok=True)
    for name in ("ic_launcher.xml", "ic_launcher_round.xml"):
        (anydpi / name).write_text(
            '<?xml version="1.0" encoding="utf-8"?>\n'
            '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
            '    <background android:drawable="@color/ic_launcher_background" />\n'
            '    <foreground android:drawable="@mipmap/ic_launcher_foreground" />\n'
            "</adaptive-icon>\n",
            encoding="utf-8",
        )

    values = RES / "values" / "colors.xml"
    values.write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<resources>\n"
        '    <color name="ic_launcher_background">#FFF6F8</color>\n'
        "</resources>\n",
        encoding="utf-8",
    )
    print("launcher icons written to", RES)


if __name__ == "__main__":
    main()
