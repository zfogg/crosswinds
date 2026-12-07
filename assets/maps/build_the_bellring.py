"""Build The Bellring's static glTF from its horizontal deck and cover layout."""

import ast
import json
import math
import re
import struct
from pathlib import Path


HERE = Path(__file__).resolve().parent
LAYOUT = (HERE / "the_bellring.ron").read_text(encoding="utf-8")
PALETTE = {
    "Storm slate": ((0.13, 0.17, 0.23), 0.18, 0.76, (0, 0, 0)),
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


def ring(center, radius, width, material, segments=48):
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


def build_geometry():
    deck_source = LAYOUT.split("surfaces: [", 1)[1].split("cover:", 1)[0]
    decks = re.findall(
        r"start: (\([^)]+\)), end: (\([^)]+\)), width: ([\d.]+), thickness: ([\d.]+)",
        deck_source,
    )
    for index, (start, end, width, thickness) in enumerate(decks):
        left, y, z = ast.literal_eval(start)
        right, end_y, end_z = ast.literal_eval(end)
        assert left < right and y == end_y and z == end_z
        x = (left + right) / 2
        width, thickness = float(width), float(thickness)
        # Give overlapping same-height slabs distinct surfaces to avoid flicker.
        top = index * 0.006
        box((x, top - thickness / 2, z), (right - left, thickness, width), "Storm slate")
        box((x, -thickness - 0.23, z), (right - left - 0.7, 0.49, width - 0.7), "Black iron")
        for side in (-1, 1):
            edge = z + side * (width / 2 - 0.13)
            box((x, top + 0.015, edge), (right - left - 0.22, 0.035, 0.14), "Brushed bronze")
            for rib in range(math.ceil(left / 3), math.floor(right / 3)):
                box((rib * 3, -thickness * 0.5, edge), (0.25, thickness * 0.96, 0.30), "Blue stone")

    cover_source = LAYOUT.split("cover: [", 1)[1].split("lanes:", 1)[0]
    for center, size in re.findall(r"center: (\([^)]+\)), size: (\([^)]+\))", cover_source):
        x, y, z = ast.literal_eval(center)
        width, height, depth = ast.literal_eval(size)
        box((x, y, z), (width, height, depth), "Blue stone")
        box((x, 2 * y - 0.15, z), (width + 0.10, 0.16, depth + 0.10), "Brushed bronze")
        box((x, 0.18, z), (width + 0.16, 0.36, depth + 0.16), "Black iron")

    ring((0, 0.024, 0), 4.25, 0.18, "Brushed bronze")
    ring((0, 0.026, 0), 3.42, 0.045, "Bell light")
    for team, material in [(-1, "Tide glass"), (1, "Gale glass")]:
        gate = team * 20.5
        ring((gate, 0.035, 0), 1.65, 0.14, material, 32)
        for z in [-2.2, 2.2]:
            box((gate, 1.14, z), (0.52, 2.28, 0.56), "Black iron")
            box((gate, 2.25, z), (0.62, 0.28, 0.68), material)
            box((gate, 1.05, z), (0.58, 0.22, 0.62), "Brushed bronze")
        box((gate, 2.36, 0), (0.22, 0.20, 4.2), material)
        ring((team * 32, 0.047, 0), 4.2, 0.10, material)
        for z in [-2.8, 2.8]:
            box((team * 10.45, 0.075, -16 + z * 0.76), (0.32, 0.14, 0.32), "Bell light")
    for x in [-18, -14, -10, -6, 6, 10, 14, 18]:
        for z in [-2.9, 2.9]:
            box((x, 0.015, z), (1.35, 0.023, 0.075), "Brushed bronze")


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
