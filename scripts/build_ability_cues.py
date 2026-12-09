import math
import random
import shutil
import struct
import subprocess
import tempfile
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RATE = 48000
NAMES = [
    "brann-charge",
    "brann-guard",
    "brann-sweep",
    "brann-shockwave",
    "sable-shot",
    "sable-step",
    "sable-snare",
    "sable-volley",
    "ione-orb",
    "ione-slow",
    "ione-shield",
    "ione-storm",
]


def synthesize(index: int) -> bytes:
    randomizer = random.Random(2032 + index)
    hero, ability = divmod(index, 4)
    duration = (0.30, 0.24, 0.38, 0.62)[ability]
    base = (110.0, 355.0, 455.0)[hero] * (1.0 + ability * 0.13)
    samples = []
    phase = 0.0
    for sample in range(int(RATE * duration)):
        t = sample / RATE
        u = t / duration
        envelope = min(t / 0.018, 1.0) * (1.0 - u) ** 2
        sweep = 1.0 + (0.65 if hero == 2 else -0.38) * u
        phase += 2.0 * math.pi * base * sweep / RATE
        body = math.sin(phase) + 0.35 * math.sin(phase * 2.01)
        shimmer = math.sin(phase * (3.3 + ability * 0.21)) * (0.20 if hero == 2 else 0.08)
        impact = (randomizer.random() * 2.0 - 1.0) * math.exp(-t * (25.0 if hero == 0 else 45.0))
        value = max(-1.0, min(1.0, 0.35 * envelope * (body + shimmer + 0.8 * impact)))
        samples.append(struct.pack("<h", int(value * 32767)))
    return b"".join(samples)


def main() -> None:
    encoder = shutil.which("ffmpeg")
    if not encoder:
        raise SystemExit("ffmpeg is required to encode the ability cues")
    destination = ROOT / "assets" / "audio"
    with tempfile.TemporaryDirectory() as temp:
        for index, name in enumerate(NAMES):
            wav = Path(temp) / (name + ".wav")
            with wave.open(str(wav), "wb") as output:
                output.setnchannels(1)
                output.setsampwidth(2)
                output.setframerate(RATE)
                output.writeframes(synthesize(index))
            subprocess.run(
                [
                    encoder,
                    "-v",
                    "error",
                    "-y",
                    "-i",
                    str(wav),
                    "-c:a",
                    "libvorbis",
                    "-q:a",
                    "5",
                    str(destination / (name + ".ogg")),
                ],
                check=True,
            )


if __name__ == "__main__":
    main()
