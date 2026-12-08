"""Synthesize the two-strike warning for the north crossing."""

import math
import struct
import subprocess
from pathlib import Path


RATE = 48000
PARTIALS = [
    (0.50, 0.20, 0.55),
    (1.00, 0.38, 0.83),
    (1.20, 0.15, 0.40),
    (1.50, 0.13, 0.46),
    (2.03, 0.11, 0.31),
    (2.68, 0.08, 0.15),
    (3.91, 0.06, 0.09),
]


def strike(t, pitch):
    if t < 0.0:
        return 0.0
    onset = min(t / 0.006, 1.0)
    return onset * sum(
        gain * math.sin(math.tau * pitch * ratio * t) * math.exp(-t / decay)
        for ratio, gain, decay in PARTIALS
    )


if __name__ == "__main__":
    audio = bytearray()
    for frame in range(RATE * 2):
        t = frame / RATE
        tail = min(1.0, (2.0 - t) / 0.20)
        volume = (strike(t, 370.0) + 0.78 * strike(t - 0.41, 440.0)) * tail
        audio.extend(struct.pack("<h", int(15500 * volume)))
    output = Path(__file__).with_name("bellring-chime.ogg")
    subprocess.run(
        [
            "ffmpeg",
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "s16le",
            "-ar",
            str(RATE),
            "-ac",
            "1",
            "-i",
            "pipe:0",
            "-c:a",
            "libvorbis",
            "-q:a",
            "5",
            str(output),
        ],
        input=audio,
        check=True,
    )
