#!/usr/bin/env python3
"""Generate the matching online and offline chimes using FFmpeg's Vorbis encoder."""

import math
import struct
import subprocess
from pathlib import Path

RATE = 48_000
DURATION = 0.44
NOTE_GAP = 0.115
LOW = 587.33  # D5
HIGH = 739.99  # F-sharp 5
OUTPUT = Path(__file__).resolve().parents[1] / "assets" / "audio"


def strike(time, pitch):
    if time < 0:
        return 0.0
    attack = math.sin(math.pi / 2 * min(time / 0.013, 1.0)) ** 2
    phase = math.tau * pitch * time
    return attack * (
        0.72 * math.sin(phase) * math.exp(-time / 0.100)
        + 0.21 * math.sin(2 * phase) * math.exp(-time / 0.062)
        + 0.07 * math.sin(2.76 * phase) * math.exp(-time / 0.032)
    )


def write_chime(name, first, second, gain):
    pcm = bytearray()
    for frame in range(round(RATE * DURATION)):
        time = frame / RATE
        tail = min((DURATION - time) / 0.040, 1.0) ** 2
        sample = 0.72 * strike(time, first) + strike(time - NOTE_GAP, second)
        pcm.extend(struct.pack("<h", round(32767 * gain * tail * sample)))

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
            "-fflags",
            "+bitexact",
            str(OUTPUT / f"friend-{name}.ogg"),
        ],
        input=pcm,
        check=True,
    )


if __name__ == "__main__":
    write_chime("online", LOW, HIGH, 0.50)
    write_chime("offline", HIGH, LOW, 0.42)
