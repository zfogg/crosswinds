"""Build the circular Bellring platform and its stonework from the shared layout."""

import json
import math
import re
import struct
from pathlib import Path


HERE = Path(__file__).resolve().parent
LAYOUT = (HERE / "the_bellring.ron").read_text(encoding="utf-8")
PALETTE = {
    "Storm slate": ((0.064, 0.105, 0.164), 0.22, 0.86, (0, 0, 0)),
    "Pearl slate": ((0.115, 0.177, 0.234), 0.17, 0.86, (0, 0, 0)),
    "Lagoon slate": ((0.074, 0.152, 0.192), 0.22, 0.88, (0, 0, 0)),
    "Moss inlay": ((0.05, 0.33, 0.27), 0.24, 0.61, (0.014, 0.11, 0.08)),
    "Blue stone": ((0.22, 0.31, 0.42), 0.12, 0.81, (0, 0, 0)),
    "Black iron": ((0.045, 0.061, 0.085), 0.62, 0.53, (0, 0, 0)),
    "Brushed bronze": ((0.48, 0.29, 0.12), 0.65, 0.44, (0, 0, 0)),
    "Tide glass": ((0.10, 0.70, 0.83), 0.30, 0.45, (0.06, 0.52, 0.66)),
    "Gale glass": ((0.99, 0.38, 0.20), 0.26, 0.44, (0.68, 0.18, 0.07)),
    "Bell light": ((0.94, 0.65, 0.29), 0.41, 0.39, (0.52, 0.28, 0.07)),
}
geometry = {}


def quads(material, points, faces):
    vertices = geometry.setdefault(material, [])
    for a, b, c, d in faces:
        origin = points[a]
        ab = [right - left for left, right in zip(origin, points[b])]
        ac = [right - left for left, right in zip(origin, points[c])]
        x, y, z = ab
        u, v, w = ac
        normal = (y * w - z * v, z * u - x * w, x * v - y * u)
        length = math.hypot(*normal)
        normal = tuple(value / length for value in normal)
        vertices.extend((*points[i], *normal) for i in (a, b, c, a, c, d))


def box(center, size, material):
    x, y, z = center
    a, b, c = (length * 0.5 for length in size)
    quads(
        material,
        [
            (x - a, y - b, z - c),
            (x + a, y - b, z - c),
            (x + a, y - b, z + c),
            (x - a, y - b, z + c),
            (x - a, y + b, z - c),
            (x + a, y + b, z - c),
            (x + a, y + b, z + c),
            (x - a, y + b, z + c),
        ],
        [(0, 1, 2, 3), (4, 7, 6, 5), (0, 4, 5, 1), (3, 2, 6, 7), (0, 3, 7, 4), (1, 5, 6, 2)],
    )


def ring(center, radius, width, material, segments=96):
    x, y, z = center
    for segment in range(segments):
        start = segment * math.tau / segments
        end = (segment + 1) * math.tau / segments
        points = [
            (x + math.cos(angle) * distance, y, z + math.sin(angle) * distance)
            for angle, distance in (
                (start, radius),
                (end, radius),
                (end, radius - width),
                (start, radius - width),
            )
        ]
        quads(material, points, [(0, 3, 2, 1)])


def polar(radius, angle, height):
    return (radius * math.cos(angle), height, radius * math.sin(angle))


def circular_deck(radius, depth):
    segments = 192
    bands = [9, 18, 29, 41, 51, radius]
    palette = ["Storm slate", "Pearl slate", "Lagoon slate"]
    for sector in range(segments):
        a = math.tau * sector / segments
        b = math.tau * (sector + 1) / segments
        for band, outer in enumerate(bands):
            inner = bands[band - 1] if band else 0
            stone = palette[(sector // (2 if band else 8) + band * 2 + sector // 7) % 3]
            points = [
                polar(outer, a, 0),
                polar(outer, b, 0),
                polar(inner, b, 0),
                polar(inner, a, 0),
            ]
            if inner:
                quads(stone, points, [(0, 3, 2, 1)])
            else:
                geometry.setdefault(stone, []).extend((*points[i], 0, 1, 0) for i in (0, 3, 1))
        # One continuous upper rim, with a narrower underside and buttresses below the walkable surface.
        quads(
            "Blue stone",
            [
                polar(radius, a, 0),
                polar(radius, b, 0),
                polar(radius - 1.4, b, -depth),
                polar(radius - 1.4, a, -depth),
            ],
            [(0, 1, 2, 3)],
        )
        if sector % 4 == 0:
            offset = (b - a) * 2
            quads(
                "Black iron",
                [
                    polar(radius - 1.35, a, -depth),
                    polar(radius - 1.35, a + offset, -depth),
                    polar(radius - 5.5, a + offset, -depth - 1.8),
                    polar(radius - 5.5, a, -depth - 1.8),
                ],
                [(0, 1, 2, 3)],
            )
        # Broken joints and beveled ashlar sit on the continuous floor. Only
        # the insets vary in height, so the fighting surface stays level.
        for band, (inner, outer) in enumerate(zip([9, 18, 29, 41, 51], bands[1:])):
            if (sector + band * 2) % 3:
                continue
            end = a + (b - a) * 2.96
            start = a + (b - a) * 0.04
            for row in range(3):
                span = (outer - inner) / 3
                lo = inner + row * span + 0.11
                hi = lo + span - 0.19
                stone = palette[(sector // 3 + row + band * 2) % len(palette)]
                slab = [(hi, start), (hi, end), (lo, end), (lo, start)]
                inset = [
                    (hi - 0.037, start + 0.037 / hi),
                    (hi - 0.037, end - 0.037 / hi),
                    (lo + 0.037, end - 0.037 / lo),
                    (lo + 0.037, start + 0.037 / lo),
                ]
                quads(
                    stone,
                    [polar(r, angle, 0.002) for r, angle in slab]
                    + [polar(r, angle, 0.019) for r, angle in inset],
                    [(4, 7, 6, 5), (0, 3, 7, 4), (3, 2, 6, 7), (2, 1, 5, 6), (1, 0, 4, 5)],
                )
        for low, high, inner, outer, trim in [
            (-0.70, -0.18, radius - 0.21, radius - 0.04, "Black iron"),
            (-0.24, -0.12, radius - 0.15, radius - 0.035, "Brushed bronze"),
            (-depth + 0.16, -depth + 0.47, radius - 1.29, radius - 1.07, "Pearl slate"),
        ]:
            quads(
                trim,
                [
                    polar(outer, a, high),
                    polar(outer, b, high),
                    polar(inner, b, low),
                    polar(inner, a, low),
                ],
                [(0, 1, 2, 3)],
            )
    for distance in [18, 29, 41, 51, radius - 0.55]:
        ring((0, 0.024, 0), distance, 0.13 if distance < 51 else 0.33, "Brushed bronze", segments)
    ring((0, 0.023, 0), radius - 1.0, 0.09, "Moss inlay", segments)
    for index in range(24):
        bearing = math.tau * index / 24
        x, _, z = polar(49.2, bearing, 0)
        ring((x, 0.025, z), 0.65, 0.15, "Moss inlay", 36)


def rosette():
    for radius, width, material in [
        (4.55, 0.22, "Bell light"),
        (5.1, 0.08, "Brushed bronze"),
        (7.5, 0.13, "Moss inlay"),
    ]:
        ring((0, 0.027, 0), radius, width, material)
    for index in range(12):
        a = math.tau * index / 12
        points = [
            polar(r, a + offset, 0.031)
            for r, offset in [(5.7, 0), (6.7, -0.09), (8.5, 0), (6.7, 0.09)]
        ]
        quads("Brushed bronze", points, [(0, 3, 2, 1)])


def build_geometry():
    tuning = {
        name: float(value)
        for name, value in re.findall(r"(floor_radius|floor_depth): ([\d.]+)", LAYOUT)
    }
    circular_deck(tuning["floor_radius"], tuning["floor_depth"])
    rosette()
    for team, material in [(-1, "Tide glass"), (1, "Gale glass")]:
        gate = team * 34
        ring((gate, 0.035, 0), 1.85, 0.18, material, 40)
        ring((team * 48, 0.048, 0), 5.5, 0.12, material, 48)
        ring((team * 48, 0.050, 0), 6.1, 0.09, "Brushed bronze", 48)
        for z in [-2.6, 2.6]:
            box((gate, 1.35, z), (0.76, 2.70, 0.83), "Black iron")
            box((gate, 2.6, z), (0.87, 0.53, 0.94), material)
            box((gate, 1.17, z), (0.84, 0.20, 0.92), "Brushed bronze")
        box((gate, 2.91, 0), (0.30, 0.26, 5.35), material)


def export_glb(path):
    materials = [
        dict(
            name=name,
            pbrMetallicRoughness=dict(
                baseColorFactor=(*rgb, 1),
                metallicFactor=metal,
                roughnessFactor=rough,
            ),
            emissiveFactor=emissive,
        )
        for name, (rgb, metal, rough, emissive) in PALETTE.items()
    ]
    binary = bytearray()
    views = []
    accessors = []
    primitives = []
    for material, vertices in geometry.items():
        count = len(vertices)
        attributes = {}
        for name, offset in [("POSITION", 0), ("NORMAL", 3)]:
            samples = [vertex[offset : offset + 3] for vertex in vertices]
            data = b"".join(struct.pack("<3f", *sample) for sample in samples)
            view = len(views)
            views.append(dict(buffer=0, byteOffset=len(binary), byteLength=len(data), target=34962))
            binary.extend(data)
            accessor = dict(bufferView=view, componentType=5126, count=count, type="VEC3")
            if offset == 0:
                axes = list(zip(*samples))
                accessor.update(min=[min(axis) for axis in axes], max=[max(axis) for axis in axes])
            attributes[name] = len(accessors)
            accessors.append(accessor)
        primitives.append(dict(attributes=attributes, material=list(PALETTE).index(material)))
    gltf = dict(
        asset=dict(version="2.0", generator="Crosswinds Bellring builder"),
        scene=0,
        scenes=[dict(nodes=[0])],
        nodes=[dict(mesh=0, name="The Bellring")],
        meshes=[dict(primitives=primitives)],
        materials=materials,
        accessors=accessors,
        bufferViews=views,
        buffers=[dict(byteLength=len(binary))],
    )
    document = json.dumps(gltf, separators=(",", ":")).encode()
    document += b" " * (-len(document) % 4)
    chunks = (
        struct.pack("<I4s", len(document), b"JSON")
        + document
        + struct.pack("<I4s", len(binary), b"BIN\0")
        + binary
    )
    path.write_bytes(struct.pack("<4sII", b"glTF", 2, len(chunks) + 12) + chunks)


if __name__ == "__main__":
    build_geometry()
    export_glb(HERE / "the_bellring.glb")
