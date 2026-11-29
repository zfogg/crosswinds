"""Bake the Gale Reach storm front into a stacked RGB cubemap for Bevy."""

import math
import struct
import zlib
from pathlib import Path


SIZE = 256
# Cube texture layer order is +X, -X, +Y, -Y, +Z, -Z.
FACES = (
    lambda u, v: (1, -v, -u),
    lambda u, v: (-1, -v, u),
    lambda u, v: (u, 1, v),
    lambda u, v: (u, -1, -v),
    lambda u, v: (u, -v, 1),
    lambda u, v: (-u, -v, -1),
)


def mix(a, b, t):
    return a + (b - a) * t


def smooth(low, high, value):
    t = max(0.0, min(1.0, (value - low) / (high - low)))
    return t * t * (3 - 2 * t)


def lattice(x, y, z):
    bits = ((x * 374761393) ^ (y * 668265263) ^ (z * 2246822519)) & 0xFFFFFFFF
    bits = ((bits ^ (bits >> 13)) * 1274126177) & 0xFFFFFFFF
    return (bits ^ (bits >> 16)) / 0xFFFFFFFF


def noise(x, y, z):
    a, b, c = math.floor(x), math.floor(y), math.floor(z)
    u, v, w = (smooth(0, 1, f) for f in (x - a, y - b, z - c))
    rows = [
        mix(lattice(a, b + j, c + k), lattice(a + 1, b + j, c + k), u)
        for k in (0, 1)
        for j in (0, 1)
    ]
    return mix(mix(rows[0], rows[1], v), mix(rows[2], rows[3], v), w)


def sky(x, y, z):
    length = math.sqrt(x * x + y * y + z * z)
    x, y, z = x / length, y / length, z / length
    height = smooth(-0.10, 0.64, y)
    horizon = math.exp(-abs(y) * 6.0)
    low = (0.29, 0.43, 0.49)
    high = (0.12, 0.20, 0.31)
    light = max(0.0, 0.57 * x + 0.76 * z + 0.14 * y) ** 5 * horizon

    # Stretch the noise along the prevailing wind to give the fronts a long shelf.
    along, across = x * 0.86 + z * 0.51, z * 0.86 - x * 0.51
    base = noise(along * 2.2 + 3, y * 7.1 + 8, across * 5.6 - 4)
    detail = noise(along * 5.5 - 7, y * 14.7, across * 11.6 + 7)
    cloud = smooth(0.35, 0.75, base * 0.76 + detail * 0.24) * smooth(-0.09, 0.17, y)
    edge = smooth(0.03, 0.29, cloud) * (1 - smooth(0.31, 0.70, cloud))
    color = []
    for foot, crown, glow, rim, shadow in zip(
        low, high, (0.22, 0.17, 0.10), (0.10, 0.13, 0.15), (0.16, 0.20, 0.23)
    ):
        channel = mix(foot, crown, height) + light * glow + edge * rim - cloud * shadow
        color.append(round(255 * max(0.0, min(1.0, channel))))
    return color


def chunk(kind, data):
    payload = kind + data
    return struct.pack(">I", len(data)) + payload + struct.pack(">I", zlib.crc32(payload))


def build():
    samples = [2 * (i + 0.5) / SIZE - 1 for i in range(SIZE)]
    rows = bytearray()
    for face in FACES:
        for v in samples:
            rows.append(0)  # PNG filter type 0.
            for u in samples:
                rows.extend(sky(*face(u, v)))
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, 6 * SIZE, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(rows, level=9))
    png += chunk(b"IEND", b"")
    Path(__file__).with_name("storm_sky.png").write_bytes(png)


if __name__ == "__main__":
    build()
