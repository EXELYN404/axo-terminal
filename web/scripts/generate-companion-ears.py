#!/usr/bin/env python3
"""Give the plush companion its cat ears (src/assets/companion/plush.png).

The ears are painted into the same rendered fur as the body, using a patch of
the head's own texture at its native grain, so there is no overlay, no outline
and no change of fabric where they join. The body is scaled down a touch so the
ears have room above the crown inside the circular avatar crop; the face stays
where the CSS face expects it.

    python3 scripts/generate-companion-ears.py --source <earless.png> --out <ears.png>

The output carries an `axo-ears` PNG text chunk, and the script refuses to run
on an image that already has one.
"""

from __future__ import annotations

import argparse
import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from PIL.PngImagePlugin import PngInfo

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "src/assets/companion/plush.png"
MARKER = "axo-ears"

# The body is scaled about the face so the ears get room above the crown while
# the CSS face (left 18px, top 14px in the 68px box) keeps lining up.
BODY_SCALE = 0.97
BODY_PIVOT = (102.0, 100.0)

# Ear geometry in the 204px frame: a rounded triangle per side, leaning out.
EAR_OUTER = (56.0, 48.0)
EAR_TIP = (74.0, 6.0)
EAR_INNER = (104.0, 42.0)
# Clean fur, above the CSS face, used as the ear's fabric.
FUR_PATCH = (62, 18, 142, 60)
CREAM = (232, 222, 208)


def premultiplied_resize(img: Image.Image, size: tuple[int, int]) -> Image.Image:
    """Resize RGBA without dragging black from the transparent pixels into the edge."""
    a = np.asarray(img, dtype=np.float32) / 255.0
    pm = a.copy()
    pm[..., :3] *= a[..., 3:4]
    resized = Image.fromarray(np.clip(pm * 255, 0, 255).astype(np.uint8), "RGBA").resize(size, Image.LANCZOS)
    b = np.asarray(resized, dtype=np.float32) / 255.0
    alpha = b[..., 3:4]
    rgb = np.where(alpha > 1e-4, b[..., :3] / np.maximum(alpha, 1e-4), 0.0)
    return Image.fromarray((np.clip(np.concatenate([rgb, alpha], axis=2), 0, 1) * 255).round().astype(np.uint8), "RGBA")


def shrink_body(body: Image.Image) -> Image.Image:
    """Scale the plush about the face, keeping the frame size."""
    s = BODY_SCALE
    cx, cy = BODY_PIVOT
    w, h = body.size
    scaled = premultiplied_resize(body, (round(w * s), round(h * s)))
    canvas = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    canvas.paste(scaled, (round(cx - cx * s), round(cy - cy * s)))
    # Transparent pixels still carry colour when the browser scales the image,
    # so give them the cream the plush sits on instead of black.
    arr = np.asarray(canvas).copy()
    arr[arr[:, :, 3] == 0, :3] = CREAM
    return Image.fromarray(arr, "RGBA")


def fur_fill(body: Image.Image, tilt_deg: float) -> Image.Image:
    """The head's own fur, mirror-tiled at native grain and turned with the ear."""
    cream = Image.new("RGBA", body.size, (*CREAM, 255))
    flat = Image.alpha_composite(cream, body).convert("RGB")
    patch = flat.crop(FUR_PATCH)
    w, h = patch.size
    cols = math.ceil(320 / w) + 1
    rows = math.ceil(320 / h) + 1
    tile = Image.new("RGB", (w * cols, h * rows))
    for i in range(cols):
        for j in range(rows):
            part = patch if (i + j) % 2 == 0 else patch.transpose(Image.FLIP_LEFT_RIGHT)
            tile.paste(part, (i * w, j * h))
    tile = tile.rotate(tilt_deg, resample=Image.BICUBIC, expand=False, fillcolor=CREAM)
    left = (tile.width - 204) // 2
    top = (tile.height - 204) // 2
    return tile.crop((left, top, left + 204, top + 204))


def bezier(p0, p1, p2, steps=16):
    pts = []
    for i in range(steps + 1):
        t = i / steps
        x = (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0]
        y = (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1]
        pts.append((x, y))
    return pts


def ear_shape(outer, tip, inner, scale=4):
    """A plush cat ear: a near-vertical outer edge and a sloping inner edge.

    The base runs deep inside the head, so only the two visible edges are ever
    seen and the join is covered by the head's own fur.
    """
    bulge = 0.12 * math.dist(outer, tip)
    c_out = ((outer[0] + tip[0]) / 2 - bulge, (outer[1] + tip[1]) / 2)
    c_in = ((inner[0] + tip[0]) / 2, (inner[1] + tip[1]) / 2 + bulge)
    pts = bezier(outer, c_out, tip) + bezier(tip, c_in, inner)[1:]
    mask = Image.new("L", (204 * scale, 204 * scale), 0)
    ImageDraw.Draw(mask).polygon([(x * scale, y * scale) for x, y in pts], fill=255)
    # Round the tip: a plush ear is soft, not a spike.
    mask = mask.filter(ImageFilter.MinFilter(11)).filter(ImageFilter.MaxFilter(11))
    return mask.filter(ImageFilter.GaussianBlur(1.6 * scale)).resize((204, 204), Image.LANCZOS)


def ragged(alpha: np.ndarray, rng: np.random.Generator) -> np.ndarray:
    """Match the 1-3px fur fringe the head has, so the ear edge is not a cut line."""
    soft = np.asarray(
        Image.fromarray((alpha * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(0.9)), dtype=np.float32
    ) / 255.0
    edge = ((soft > 0.02) & (soft < 0.98)).astype(np.float32)
    edge = np.asarray(
        Image.fromarray((edge * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(0.6)), dtype=np.float32
    ) / 255.0
    grain = rng.normal(0.0, 1.0, size=alpha.shape).astype(np.float32)
    grain = np.asarray(
        Image.fromarray(np.clip((grain * 0.25 + 0.5) * 255, 0, 255).astype(np.uint8)).filter(
            ImageFilter.GaussianBlur(1.1)
        ),
        dtype=np.float32,
    ) / 255.0
    grain = np.clip((grain - 0.5) * 1.1 + 0.8, 0.66, 1.0)
    solid = np.clip((soft - 0.32) / 0.4, 0.0, 1.0)
    return np.clip(solid * (1.0 - edge) + solid * edge * grain, 0.0, 1.0)


def build_ear(
    body: Image.Image, outer: tuple[float, float], tip: tuple[float, float], inner: tuple[float, float], rng: np.random.Generator
) -> tuple[Image.Image, Image.Image]:
    base = ((outer[0] + inner[0]) / 2, (outer[1] + inner[1]) / 2)
    mirrored = base[0] > 102
    alpha = np.asarray(ear_shape(outer, tip, inner), dtype=np.float32) / 255.0
    alpha = ragged(alpha, rng)

    dx, dy = tip[0] - base[0], tip[1] - base[1]
    tilt = math.degrees(math.atan2(dx, -dy))
    fill = np.asarray(fur_fill(body, tilt), dtype=np.float32)

    yy, xx = np.mgrid[0:204, 0:204].astype(np.float32)
    along = np.clip(((xx - base[0]) * dx + (yy - base[1]) * dy) / (dx * dx + dy * dy), 0, 1)
    fill = fill + (5.0 * along)[..., None]

    inner = Image.new("L", (204, 204), 0)
    ImageDraw.Draw(inner).polygon(
        [(base[0], base[1]), (tip[0], tip[1]), (base[0] + (16 if mirrored else -16), base[1])], fill=255
    )
    inner = np.asarray(inner.filter(ImageFilter.GaussianBlur(8)), dtype=np.float32) / 255.0 * 0.09
    blush = np.array([229, 205, 186], dtype=np.float32)
    fill = fill * (1 - inner[..., None]) + blush * inner[..., None]

    # Inside the head the ear must dissolve into the fur instead of stopping at
    # a tonal edge; outside it stays solid, so the silhouette still reads.
    head = np.asarray(body, dtype=np.float32)[..., 3] / 255.0
    fade = np.clip((along - 0.30) / 0.35, 0.0, 1.0)
    fade = fade * fade * (3 - 2 * fade)
    alpha = alpha * (1.0 - head * (1.0 - fade))

    rgb = Image.fromarray(np.clip(fill, 0, 255).astype(np.uint8)).convert("RGBA")
    return rgb, Image.fromarray((np.clip(alpha, 0, 1) * 255).astype(np.uint8))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", default=str(SOURCE))
    parser.add_argument("--out", default=str(SOURCE))
    parser.add_argument("--preview", default="")
    args = parser.parse_args()

    source = Image.open(args.source).convert("RGBA")
    if MARKER in source.info:
        raise SystemExit(f"{args.source} already has cat ears; pass the earless original with --source")

    rng = np.random.default_rng(7)
    body = shrink_body(source)
    out = body
    for mirrored in (False, True):
        flip = (lambda p: (204 - p[0], p[1])) if mirrored else (lambda p: p)
        rgb, alpha = build_ear(body, flip(EAR_OUTER), flip(EAR_TIP), flip(EAR_INNER), rng)
        layer = rgb.copy()
        layer.putalpha(alpha)
        out = Image.alpha_composite(out, layer)
    # Transparent pixels still carry colour when the browser scales the image,
    # so give them the cream the plush sits on instead of black.
    arr = np.asarray(out).copy()
    arr[arr[:, :, 3] == 0, :3] = CREAM
    out = Image.fromarray(arr, "RGBA")

    info = PngInfo()
    info.add_text(MARKER, "1")
    out.save(args.out, pnginfo=info)
    print(f"wrote {args.out}")
    if args.preview:
        canvas = Image.new("RGBA", (816, 816), (255, 255, 255, 255))
        canvas.alpha_composite(out.resize((816, 816), Image.LANCZOS))
        canvas.save(args.preview)
        print(f"preview {args.preview}")


if __name__ == "__main__":
    main()
