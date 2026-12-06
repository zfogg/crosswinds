"""Paint the Gale Reach dawn into a stacked RGB cubemap for Bevy."""

import math
import struct
import zlib
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path


SIZE = 1024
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
    horizon = (0.89, 0.75, 0.84)
    zenith = (0.31, 0.46, 0.69)
    nadir = (0.49, 0.65, 0.76)
    height = smooth(0.0, 0.82, abs(y))
    color = [mix(a, b, height) for a, b in zip(horizon, zenith if y > 0 else nadir)]
    sunrise = max(0.0, 0.62 * x + 0.76 * z + 0.19 * y)
    warm = 0.72 * sunrise**7 * math.exp(-abs(y - 0.15) * 3.7)
    color = [mix(a, b, warm) for a, b in zip(color, (1, 0.77, 0.60))]

    # Directional noise keeps the cloud banks continuous across cube seams.
    along, across = x * 0.86 + z * 0.51, z * 0.86 - x * 0.51
    base = noise(along * 2.7 + 3, y * 9.1 + 8, across * 5.7 - 4)
    detail = noise(along * 7.4 - 7, y * 18.7, across * 11.6 + 7)
    wisps = noise(along * 19.6 + 2, y * 37.2 - 2, across * 28.0 + 14)
    density = base * 0.81 + detail * 0.16 + wisps * 0.03
    puffs = smooth(0.47, 0.66, density) * smooth(-0.08, 0.14, y)
    silk = smooth(0.39, 0.52, density) * (1 - smooth(0.52, 0.62, density))
    for index, (shade, light) in enumerate(zip((0.70, 0.62, 0.79), (1.0, 0.91, 0.88))):
        color[index] = mix(color[index], shade, silk * 0.24)
        color[index] = mix(color[index], light, puffs * 0.90)

    if y > 0.18:
        for mx, my, mz, radius in LIGHTS:
            alignment = x * mx + y * my + z * mz
            if alignment > 1 - radius * 2.8:
                pin = smooth(1 - radius * 2.8, 1 - radius * 0.40, alignment)
                color = [
                    mix(a, b, pin * (1 - puffs * 0.75)) for a, b in zip(color, (1, 0.96, 0.83))
                ]
    return [round(255 * max(0.0, min(1.0, channel))) for channel in color]


def lights():
    """Small dawn stars scattered in broken arcs rather than a uniform grid."""
    for index in range(46):
        heading = index * 2.399963 + 0.23
        y = 0.20 + 0.63 * lattice(index, 15, 9)
        ring = math.sqrt(1 - y * y)
        yield (
            math.cos(heading) * ring,
            y,
            math.sin(heading) * ring,
            (0.000018 + 0.000033 * lattice(index, 4, 71)),
        )


LIGHTS = tuple(lights())


def chunk(kind, data):
    payload = kind + data
    return struct.pack(">I", len(data)) + payload + struct.pack(">I", zlib.crc32(payload))


def paint_face(index):
    samples = [2 * (i + 0.5) / SIZE - 1 for i in range(SIZE)]
    rows = bytearray()
    face = FACES[index]
    for v in samples:
        rows.append(0)  # PNG filter type 0.
        for u in samples:
            rows.extend(sky(*face(u, v)))
    return rows


def build():
    with ProcessPoolExecutor(max_workers=len(FACES)) as pool:
        rows = b"".join(pool.map(paint_face, range(len(FACES))))
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, 6 * SIZE, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(rows, level=9))
    png += chunk(b"IEND", b"")
    Path(__file__).with_name("storm_sky.png").write_bytes(png)


if __name__ == "__main__":
    build()
