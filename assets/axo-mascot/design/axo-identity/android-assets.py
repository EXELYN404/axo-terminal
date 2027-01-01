#!/usr/bin/env python3
"""Wire the identity artwork into the Android resource tree.

Reads the renders in ./out (see render.mjs) and writes:

  mipmap-*/ic_launcher.png, ic_launcher_round.png      legacy launchers
  mipmap-*/ic_launcher_foreground.png                  adaptive art (62% safe zone)
  mipmap-*/ic_launcher_monochrome.png                  themed icons, Android 13
  mipmap-anydpi-v33/ic_launcher{,_round}.xml           adaptive icon with monochrome
  drawable/ic_launcher_background.xml                  #0A0A0A plus the warm halo
  drawable/axo_splash.xml                              window background lockup
  drawable-nodpi/axo_splash_icon.png                   Android 12+ system splash
  drawable-xxhdpi/axo_splash_lockup.png                full-screen lockup

    python3 design/axo-identity/android-assets.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
DESIGN = ROOT / "design/axo-identity/out"
RES = ROOT / "src-tauri/gen/android/app/src/main/res"

DENSITY = {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}
STAGE = "#0A0A0A"

ADAPTIVE_XML = """<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
  <background android:drawable="@drawable/ic_launcher_background" />
  <foreground android:drawable="@mipmap/ic_launcher_foreground" />
  <monochrome android:drawable="@mipmap/ic_launcher_monochrome" />
</adaptive-icon>
"""

BACKGROUND_XML = """<?xml version="1.0" encoding="utf-8"?>
<layer-list xmlns:android="http://schemas.android.com/apk/res/android">
  <item>
    <shape android:shape="rectangle">
      <solid android:color="#0A0A0A" />
    </shape>
  </item>
  <item>
    <shape android:shape="oval">
      <gradient
          android:type="radial"
          android:centerX="0.5"
          android:centerY="0.47"
          android:gradientRadius="34%p"
          android:startColor="#2EFF9FB3"
          android:centerColor="#0CFF9FB3"
          android:endColor="#00FF9FB3" />
    </shape>
  </item>
</layer-list>
"""

SPLASH_XML = """<?xml version="1.0" encoding="utf-8"?>
<layer-list xmlns:android="http://schemas.android.com/apk/res/android">
  <item>
    <shape android:shape="rectangle">
      <solid android:color="#0A0A0A" />
    </shape>
  </item>
  <item>
    <bitmap android:src="@drawable/axo_splash_lockup" android:gravity="fill" />
  </item>
</layer-list>
"""


def masked(image: Image.Image, shape: str) -> Image.Image:
    width, height = image.size
    mask = Image.new("L", (width * 4, height * 4), 0)
    pen = ImageDraw.Draw(mask)
    if shape == "circle":
        pen.ellipse((0, 0, width * 4 - 1, height * 4 - 1), fill=255)
    else:
        pen.rounded_rectangle(
            (0, 0, width * 4 - 1, height * 4 - 1), radius=int(width * 4 * 0.30), fill=255
        )
    out = image.copy()
    out.putalpha(mask.resize((width, height), Image.LANCZOS))
    return out


def main() -> None:
    full = Image.open(DESIGN / "icon-1024.png").convert("RGBA")
    squircle = masked(full, "squircle")
    circle = masked(full, "circle")
    foreground = Image.open(DESIGN / "adaptive-foreground-432.png").convert("RGBA")
    monochrome = Image.open(DESIGN / "monochrome-432.png").convert("RGBA")

    for name, scale in DENSITY.items():
        folder = RES / f"mipmap-{name}"
        folder.mkdir(parents=True, exist_ok=True)
        legacy = int(48 * scale)
        squircle.resize((legacy, legacy), Image.LANCZOS).save(folder / "ic_launcher.png")
        circle.resize((legacy, legacy), Image.LANCZOS).save(
            folder / "ic_launcher_round.png"
        )
        adaptive = int(108 * scale)
        foreground.resize((adaptive, adaptive), Image.LANCZOS).save(
            folder / "ic_launcher_foreground.png"
        )
        monochrome.resize((adaptive, adaptive), Image.LANCZOS).save(
            folder / "ic_launcher_monochrome.png"
        )

    anydpi = RES / "mipmap-anydpi-v33"
    anydpi.mkdir(parents=True, exist_ok=True)
    for name in ("ic_launcher", "ic_launcher_round"):
        (anydpi / f"{name}.xml").write_text(ADAPTIVE_XML)

    (RES / "drawable/ic_launcher_background.xml").write_text(BACKGROUND_XML)

    splash_icon = RES / "drawable-nodpi/axo_splash_icon.png"
    splash_icon.parent.mkdir(parents=True, exist_ok=True)
    foreground.resize((512, 512), Image.LANCZOS).save(splash_icon)

    # drawable/axo_splash.xml centers a 132dp mark on the window background.
    # Render it per density; a nodpi bitmap would be drawn at its raw pixel
    # size and land at the wrong physical size on every screen but one.
    art = foreground.crop(foreground.getbbox())
    side = int(max(art.size) * 1.06)
    mark = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    mark.paste(art, ((side - art.width) // 2, (side - art.height) // 2))
    for name, scale in DENSITY.items():
        folder = RES / f"drawable-{name}"
        folder.mkdir(parents=True, exist_ok=True)
        size = int(132 * scale)
        mark.resize((size, size), Image.LANCZOS).save(folder / "axo_splash_mark.png")

    print(f"wrote launcher, splash mark and splash icon resources into {RES.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
