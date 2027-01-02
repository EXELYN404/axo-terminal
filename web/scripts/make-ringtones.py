#!/usr/bin/env python3
"""Generate Axo's original ringtones.

Every tone is synthesised here from sine partials, so the repository ships no
third-party audio: no Apple samples, no attribution needed. Run this script to
regenerate `public/ringtones/*.wav` after changing a pattern.

    python3 scripts/make-ringtones.py
"""

from __future__ import annotations

import math
import os
import random
import struct
import wave

RATE = 16_000
OUT = os.path.join(os.path.dirname(__file__), "..", "public", "ringtones")


def silence(seconds: float) -> list[float]:
    return [0.0] * int(seconds * RATE)


def strike(
    buf: list[float],
    start: float,
    freq: float,
    decay: float,
    partials: tuple[tuple[float, float, float], ...],
    amp: float = 0.5,
    attack: float = 0.004,
) -> None:
    """Add one struck note. `partials` are (ratio, level, decay scale) triples."""
    offset = int(start * RATE)
    length = min(int(decay * 4 * RATE), len(buf) - offset)
    for index in range(length):
        t = index / RATE
        envelope = min(1.0, t / attack) * math.exp(-t / decay)
        if envelope < 1e-4:
            continue
        sample = 0.0
        for ratio, level, scale in partials:
            sample += level * math.sin(2 * math.pi * freq * ratio * t) * math.exp(
                -t / (decay * scale)
            )
        buf[offset + index] += amp * envelope * sample


def space(buf: list[float]) -> list[float]:
    """Two quiet taps of feedback delay so the notes sit in a small room."""
    out = list(buf)
    for delay_ms, gain in ((97.0, 0.24), (173.0, 0.15)):
        delay = int(RATE * delay_ms / 1000)
        for index in range(delay, len(out)):
            out[index] += out[index - delay] * gain
    return out


def master(buf: list[float], peak: float = 0.86) -> bytes:
    fade_in = int(0.005 * RATE)
    fade_out = int(0.08 * RATE)
    for index in range(fade_in):
        buf[index] *= index / fade_in
    for index in range(fade_out):
        buf[-1 - index] *= index / fade_out
    top = max(abs(sample) for sample in buf) or 1.0
    scale = peak / top
    return b"".join(
        struct.pack("<h", int(max(-1.0, min(1.0, sample * scale)) * 32767))
        for sample in buf
    )


def write(name: str, buf: list[float]) -> None:
    os.makedirs(OUT, exist_ok=True)
    path = os.path.join(OUT, f"{name}.wav")
    with wave.open(path, "wb") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(RATE)
        handle.writeframes(master(buf))
    print(f"{path} {os.path.getsize(path) // 1024} KB {len(buf) / RATE:.2f}s")


MARIMBA = ((1.0, 1.0, 1.0), (3.93, 0.34, 0.42), (9.6, 0.12, 0.2))
BELL = ((1.0, 1.0, 1.0), (2.0, 0.4, 0.6), (2.76, 0.26, 0.45), (5.4, 0.1, 0.3))
GLASS = ((1.0, 1.0, 1.0), (2.01, 0.32, 0.5), (4.2, 0.14, 0.3), (6.8, 0.06, 0.2))


def marimba() -> list[float]:
    """A rising marimba figure in G# major, the shape people expect from a phone."""
    buf = silence(5.4)
    notes = [415.3, 554.4, 659.3, 830.6, 659.3, 554.4]
    step = 0.145
    for repeat in range(2):
        for index, freq in enumerate(notes):
            strike(buf, 0.06 + repeat * 1.05 + index * step, freq, 0.30, MARIMBA, 0.5)
    for index, freq in enumerate((415.3, 554.4, 659.3, 830.6)):
        strike(buf, 2.18 + index * 0.5, freq, 0.9, MARIMBA, 0.34)
    return space(buf)


def opening() -> list[float]:
    """Bell arpeggio that opens upward and lands on a held chord."""
    buf = silence(5.4)
    notes = [523.25, 659.25, 783.99, 987.77, 1046.5]
    for repeat in range(2):
        for index, freq in enumerate(notes):
            strike(buf, 0.05 + repeat * 1.35 + index * 0.17, freq, 0.75, BELL, 0.42)
    for index, freq in enumerate((1046.5, 1318.5, 1567.98)):
        strike(buf, 2.8 + index * 0.02, freq, 1.5, BELL, 0.28)
    return space(buf)


def radar() -> list[float]:
    """Three soft sonar pings over a low pad."""
    buf = silence(5.0)
    for index in range(3):
        strike(buf, 0.1 + index * 1.25, 1180.0, 0.42, GLASS, 0.4)
        strike(buf, 0.1 + index * 1.25, 590.0, 0.6, MARIMBA, 0.18)
    for index in range(len(buf)):
        t = index / RATE
        buf[index] += 0.05 * math.sin(2 * math.pi * 98.0 * t) * min(1.0, t / 0.6)
    return space(buf)


def crystal() -> list[float]:
    """Sparse glass chime, bright and short, for a quiet room."""
    buf = silence(5.0)
    random.seed(7)
    notes = [1174.66, 1760.0, 1479.98, 2349.32, 1760.0, 1174.66]
    for index, freq in enumerate(notes):
        strike(buf, 0.08 + index * 0.42, freq, 0.55, GLASS, 0.4)
        strike(buf, 0.08 + index * 0.42 + 0.02, freq * 1.5, 0.35, GLASS, 0.12)
    for _ in range(6):
        strike(
            buf,
            random.uniform(2.4, 3.4),
            random.uniform(1800.0, 3200.0),
            0.3,
            GLASS,
            0.09,
        )
    return space(buf)


if __name__ == "__main__":
    write("marimba", marimba())
    write("opening", opening())
    write("radar", radar())
    write("crystal", crystal())
