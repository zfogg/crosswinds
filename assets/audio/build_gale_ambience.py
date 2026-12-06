"""Synthesize the stereo Gale Reach wind and surf loop using Python and FFmpeg."""

import array
import math
import random
import subprocess
import sys
import tempfile
import wave
from pathlib import Path


RATE = 24_000
LOOP_SECONDS = 24
OVERLAP_SECONDS = 1


def coast():
    rng = random.Random(218)
    frames = RATE * LOOP_SECONDS
    overlap = RATE * OVERLAP_SECONDS
    surf = fast = slow = left = right = 0.0
    stereo = []
    for i in range(frames + overlap):
        t = i / RATE
        angle = math.tau * t / LOOP_SECONDS
        noise = rng.uniform(-1.0, 1.0)
        slow += 0.0014 * (noise - slow)
        surf += 0.018 * (noise - surf)
        fast += 0.11 * (noise - fast)
        left += 0.048 * (rng.uniform(-1.0, 1.0) - left)
        right += 0.048 * (rng.uniform(-1.0, 1.0) - right)
        swell = 0.52 + 0.24 * math.sin(angle * 4 + 0.8) + 0.16 * math.cos(angle * 7)
        wind = 0.51 + 0.30 * math.sin(angle * 3 - 1.0) + 0.10 * math.cos(angle * 5)
        hollow = 0.037 * math.sin(math.tau * 55 * t + 0.8 * math.sin(angle * 2))
        hollow += 0.019 * math.sin(math.tau * 82.5 * t + 0.7 * math.cos(angle * 3))
        foam = swell * (1.30 * (surf - slow) + 0.27 * (fast - surf))
        body = foam + wind * (2.8 * slow + hollow)
        stereo.append((body + wind * 0.52 * left, body + wind * 0.52 * right))

    # The first second blends from the contiguous end of the stream into the start.
    for i in range(overlap):
        mix = 0.5 - 0.5 * math.cos(math.pi * i / (overlap - 1))
        stereo[i] = tuple(
            end * (1 - mix) + start * mix for end, start in zip(stereo[frames + i], stereo[i])
        )
    return stereo[:frames]


def main():
    output = Path(__file__).with_name("gale-reach-ambience.ogg")
    stereo = coast()
    peak = max(abs(sample) for frame in stereo for sample in frame)
    pcm = array.array(
        "h", (round(0.72 * 32767 * sample / peak) for frame in stereo for sample in frame)
    )
    if pcm.itemsize != 2:
        raise RuntimeError("Expected 16-bit PCM")
    if sys.byteorder != "little":
        pcm.byteswap()
    with tempfile.TemporaryDirectory() as folder:
        wav = Path(folder) / "gale-reach.wav"
        with wave.open(str(wav), "wb") as file:
            file.setparams((2, 2, RATE, 0, "NONE", "not compressed"))
            file.writeframes(pcm.tobytes())
        subprocess.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-y",
                "-i",
                str(wav),
                "-c:a",
                "libvorbis",
                "-q:a",
                "4",
                str(output),
            ],
            check=True,
        )


if __name__ == "__main__":
    main()
