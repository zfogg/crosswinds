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
    "kestral-belay",
    "kestral-crosscut",
    "kestral-vault",
    "kestral-mooring",
    "vesper-bolt",
    "vesper-squall",
    "vesper-repulse",
    "vesper-bell",
    "vesper-chime",
]


def synthesize(index: int) -> bytes:
    randomizer = random.Random(2032 + index)
    if index >= 16:
        vesper_cue = index - 16
        duration = (0.44, 0.56, 0.48, 0.92, 0.36)[vesper_cue]
        base = (520.0, 290.0, 220.0, 196.0, 660.0)[vesper_cue]
        dry = []
        phase = 0.0
        filtered_noise = 0.0
        delay = int(RATE * (0.068 + vesper_cue * 0.008))
        for sample in range(int(RATE * duration)):
            t = sample / RATE
            u = t / duration
            attack = min(t / 0.008, 1.0)
            noise = randomizer.random() * 2.0 - 1.0
            filtered_noise += 0.07 * (noise - filtered_noise)
            sweep = (
                1.0 + (0.08 if vesper_cue in (0, 4) else (-0.18 if vesper_cue == 1 else 0.14)) * u
            )
            phase += 2.0 * math.pi * base * sweep / RATE
            # Cast-bronze sea-bell inharmonic partials (1.0, 2.0, 2.4, 3.0, 4.2) + coastal air.
            if vesper_cue == 0:
                # Tolling Bolt: crisp brass bell strike with bright rising chime tail.
                body = math.sin(phase) * math.exp(-t * 6.5) * 0.62
                ring = (
                    math.sin(phase * 2.0) * 0.34
                    + math.sin(phase * 2.42) * 0.24
                    + math.sin(phase * 3.98) * 0.14
                ) * math.exp(-t * 9.0)
                texture = (noise - filtered_noise) * math.exp(-t * 14.0) * 0.22
            elif vesper_cue == 1:
                # Dampening Squall: muted bronze hum dropping into hushed wind mist.
                body = math.sin(phase) * math.exp(-t * 4.8) * 0.58
                ring = (math.sin(phase * 1.49) * 0.28 + math.sin(phase * 2.38) * 0.16) * math.exp(
                    -t * 7.5
                )
                texture = filtered_noise * math.sin(math.pi * u) * 0.62
            elif vesper_cue == 2:
                # Gale Repulse: resonant bell shockwave + sweeping outward gale gust.
                body = (
                    math.sin(phase * 0.85) * math.exp(-t * 5.2) * 0.72
                    + math.sin(phase * 1.98) * math.exp(-t * 8.5) * 0.28
                )
                ring = math.sin(phase * 2.95) * math.exp(-t * 11.0) * 0.22
                texture = (noise - filtered_noise * 0.4) * math.exp(-t * 5.0) * 0.58
            elif vesper_cue == 3:
                # Eye of the Bell: deep harbor bell toll with shimmering harmonic halo.
                body = (
                    math.sin(phase) * math.exp(-t * 2.6) * 0.72
                    + math.sin(phase * 0.5) * math.exp(-t * 2.1) * 0.38
                )
                ring = (
                    math.sin(phase * 2.0) * 0.30
                    + math.sin(phase * 2.41) * 0.24
                    + math.sin(phase * 3.01) * 0.18
                    + math.sin(phase * 4.18) * 0.12
                ) * math.exp(-t * 4.0)
                texture = filtered_noise * math.exp(-t * 8.0) * 0.28
            else:
                # Resonant Chime passive: delicate shimmering triad chime.
                body = (
                    math.sin(phase) * 0.50
                    + math.sin(phase * 1.25) * 0.32
                    + math.sin(phase * 1.50) * 0.24
                ) * math.exp(-t * 7.5)
                ring = math.sin(phase * 3.0) * math.exp(-t * 11.0) * 0.20
                texture = 0.0
            value = attack * (body + ring + texture) * (1.0 - u) ** 1.2
            if sample >= delay:
                value += dry[sample - delay] * 0.22
            dry.append(value)
        peak = max(max(map(abs, dry)), 0.001)
        gain = min(0.7, 0.82 / peak)
        return b"".join(
            struct.pack("<h", int(max(-1.0, min(1.0, sample * gain)) * 32767)) for sample in dry
        )
    hero, ability = divmod(index, 4)
    duration = (0.42, 0.38, 0.51, 0.78)[ability]
    base = (92.0, 315.0, 410.0, 245.0)[hero] * (1.0 + ability * 0.16)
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
        sweep = 1.0 + (0.65 if hero == 2 else (0.48 if hero == 3 else -0.38)) * u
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
        elif hero == 2:
            # Inharmonic partials give Ione's magic a glass and bell character.
            body = math.sin(phase) * math.exp(-t * 5.5) * 0.60
            ring = (math.sin(phase * 2.76) * 0.26 + math.sin(phase * 4.07) * 0.12) * math.exp(
                -t * 9.0
            )
            texture = filtered_noise * math.exp(-t * 18.0) * 0.25
        else:
            # Crisp rigging-line snap, scimitar steel sheen, and deck-capstan resonance for Kestral.
            if ability == 0:
                # Belay Line: taut rope whip + cleat latch + rising wind shear.
                body = math.sin(phase * 1.35) * math.exp(-t * 8.5) * 0.55
                ring = math.sin(phase * 3.4) * math.exp(-t * 15.0) * 0.35
                texture = (noise - filtered_noise) * math.exp(-t * 6.5) * 0.48
            elif ability == 1:
                # Cross-Cut: twin scimitar crescent slash with sharp metallic overtone.
                body = math.sin(phase * 1.8) * math.exp(-t * 10.5) * 0.45
                ring = (math.sin(phase * 4.2) * 0.34 + math.sin(phase * 6.1) * 0.18) * math.exp(
                    -t * 13.0
                )
                texture = (noise - filtered_noise) * math.exp(-t * 9.5) * 0.55
            elif ability == 2:
                # Leeward Vault: airy sail snap and swift gale whoosh.
                body = math.sin(phase * 0.9) * math.exp(-t * 7.5) * 0.40
                ring = math.sin(phase * 2.25) * math.exp(-t * 11.0) * 0.22
                texture = (noise - filtered_noise * 0.6) * math.sin(math.pi * u) * 0.70
            else:
                # Tempest Mooring: heavy capstan drop + resonant taut mooring cable chord.
                body = (
                    math.sin(phase * 0.45) * math.exp(-t * 4.2) * 0.78
                    + math.sin(phase * 0.90) * math.exp(-t * 5.8) * 0.30
                )
                ring = (math.sin(phase * 2.5) * 0.28 + math.sin(phase * 3.75) * 0.16) * math.exp(
                    -t * 6.5
                )
                texture = filtered_noise * math.exp(-t * 14.0) * 0.65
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
    import sys

    prefix = sys.argv[1] if len(sys.argv) > 1 else ""
    encoder = shutil.which("ffmpeg")
    if not encoder:
        raise SystemExit("ffmpeg is required to encode the ability cues")
    destination = ROOT / "assets" / "audio"
    with tempfile.TemporaryDirectory() as temp:
        for index, name in enumerate(NAMES):
            if prefix and not name.startswith(prefix):
                continue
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
