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
    duration = (0.42, 0.38, 0.51, 0.78)[ability]
    base = (92.0, 315.0, 410.0)[hero] * (1.0 + ability * 0.16)
    dry = []
    phase = 0.0
    filtered_noise = 0.0
    delay = int(RATE * (0.073 + ability * 0.009))
    for sample in range(int(RATE * duration)):
        t = sample / RATE
        u = t / duration
        attack = min(t / 0.012, 1.0)
        noise = randomizer.random() * 2.0 - 1.0
        filtered_noise += 0.08 * (noise - filtered_noise)
        sweep = 1.0 + (0.65 if hero == 2 else -0.38) * u
        phase += 2.0 * math.pi * base * sweep / RATE
        if hero == 0:
            # A weighted thump and a short metallic ring make Brann's anchor feel heavy.
            body = math.sin(phase) * math.exp(-t * 5.0)
            ring = math.sin(phase * 5.1) * math.exp(-t * 12.0) * 0.28
            texture = filtered_noise * math.exp(-t * 20.0) * 1.2
        elif hero == 1:
            # A string-like snap followed by a breathy directional sweep.
            body = math.sin(phase) * math.exp(-t * 9.0) * 0.65
            ring = math.sin(phase * 2.01) * math.exp(-t * 16.0) * 0.32
            texture = (noise - filtered_noise) * (1.0 - u) * 0.25
        else:
            # Inharmonic partials give Ione's magic a glass and bell character.
            body = math.sin(phase) * math.exp(-t * 5.5) * 0.60
            ring = (math.sin(phase * 2.76) * 0.26 + math.sin(phase * 4.07) * 0.12) * math.exp(
                -t * 9.0
            )
            texture = filtered_noise * math.exp(-t * 18.0) * 0.25
        value = attack * (body + ring + texture) * (1.0 - u) ** 1.4
        if sample >= delay:
            value += dry[sample - delay] * 0.18
        dry.append(value)
    peak = max(max(map(abs, dry)), 0.001)
    gain = min(0.7, 0.82 / peak)
    return b"".join(
        struct.pack("<h", int(max(-1.0, min(1.0, sample * gain)) * 32767)) for sample in dry
    )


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
