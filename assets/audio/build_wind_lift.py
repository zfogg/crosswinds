"""Synthesize the rising harmonic updraft chime for Gale Reach WindLift vents."""

import math
import random
import struct
import subprocess
from pathlib import Path


RATE = 48000
DURATION = 1.15
# Ascending pentatonic triad partials (D5, F#5, A5, D6) over a soft rising whoosh.
CHIME_NOTES = [
    (0.00, 587.33, 0.34, 0.42),
    (0.08, 739.99, 0.30, 0.40),
    (0.16, 880.00, 0.28, 0.42),
    (0.25, 1174.66, 0.22, 0.48),
]


def wind_lift_sample(t: float, noise: float) -> float:
    rise = math.sin(math.pi * min(1.0, t / 0.90)) ** 1.4
    sweep_freq = 220.0 + 480.0 * min(1.0, t / 0.85)
    whoosh = 0.24 * rise * (0.55 * noise + 0.45 * math.sin(math.tau * sweep_freq * t))
    chime = 0.0
    for onset, pitch, gain, decay in CHIME_NOTES:
        dt = t - onset
        if dt < 0.0:
            continue
        env = min(dt / 0.008, 1.0) * math.exp(-dt / decay)
        chime += (
            gain
            * env
            * (
                0.78 * math.sin(math.tau * pitch * dt)
                + 0.22 * math.sin(math.tau * pitch * 2.01 * dt)
            )
        )
    tail = min(1.0, (DURATION - t) / 0.16)
    return max(-1.0, min(1.0, (whoosh + chime) * tail))


if __name__ == "__main__":
    rng = random.Random(4646)
    smooth = 0.0
    audio = bytearray()
    total = int(RATE * DURATION)
    for frame in range(total):
        t = frame / RATE
        smooth = smooth * 0.86 + rng.uniform(-1.0, 1.0) * 0.14
        sample = wind_lift_sample(t, smooth)
        audio.extend(struct.pack("<h", int(16500 * sample)))
    output = Path(__file__).with_name("wind-lift.ogg")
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
