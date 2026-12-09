"""Paint the Crosswinds albedo maps and UVs into the exported GLBs.

Run with Python and Pillow after exporting the meshes from Blender. Running
this directly on a textured export also works. The geometry is left intact.
"""

from io import BytesIO
import json
import math
from pathlib import Path
import random
import struct

from PIL import Image, ImageChops, ImageDraw


ROOT = Path(__file__).resolve().parent
SIZE = 256
MASTER_SIZE = 1024
DETAIL_SIZE = 512

HEROES = {
    "brann": ("#387b96", "#efba76", "#99f3df", "shell"),
    "sable": ("#318672", "#f2cb78", "#d6f49a", "leaf"),
    "ione": ("#7470b3", "#e8afd4", "#c3d3ff", "star"),
}

TERRAIN = {
    "basalt": ("#7c9590", "moss"),
    "wet basalt": ("#43496f", "strata"),
    "basalt strata": ("#73729b", "strata"),
    "slate": ("#8188ae", "stone"),
    "high stone": ("#9ebbb6", "stone"),
    "aqueduct trim": ("#a1c6c5", "stone"),
    "causeway": ("#a68eb8", "stone"),
    "sandstone": ("#d8b4a0", "stone"),
    "dock wood": ("#bc8b7f", "wood"),
    "pale wood": ("#d4a790", "wood"),
    "red cedar": ("#ba7d88", "wood"),
    "bronze": ("#cb9679", "metal"),
    "verdigris": ("#68a69f", "metal"),
    "signal glass": ("#95e4dd", "gem"),
}

BELLRING = {
    "Storm slate": ("#5f718b", "stone"),
    "Pearl slate": ("#899bad", "stone"),
    "Lagoon slate": ("#5c8489", "stone"),
    "Moss inlay": ("#589a88", "gem"),
    "Blue stone": ("#7896b4", "strata"),
    "Black iron": ("#555d70", "metal"),
    "Brushed bronze": ("#c89356", "metal"),
    "Tide glass": ("#89dce1", "gem"),
    "Gale glass": ("#efa475", "gem"),
    "Bell light": ("#ffd48a", "gem"),
}


def rgb(color):
    return tuple(bytes.fromhex(color.removeprefix("#")))


def tint(color, amount):
    return tuple(max(0, min(255, round(channel + amount))) for channel in color)


class Brush:
    """Rasterize strokes in 256-unit design space at the master texture size."""

    def __init__(self, image):
        self.scale = image.width / SIZE
        self.draw = ImageDraw.Draw(image)

    def coordinates(self, points):
        if isinstance(points[0], (tuple, list)):
            return [self.coordinates(point) for point in points]
        return tuple(value * self.scale for value in points)

    def line(self, points, fill, width=1):
        self.draw.line(self.coordinates(points), fill=fill, width=max(1, round(width * self.scale)))

    def arc(self, bounds, start, end, fill, width=1):
        self.draw.arc(
            self.coordinates(bounds), start, end, fill=fill, width=max(1, round(width * self.scale))
        )

    def ellipse(self, bounds, fill=None, outline=None, width=1):
        self.draw.ellipse(
            self.coordinates(bounds),
            fill=fill,
            outline=outline,
            width=max(1, round(width * self.scale)),
        )

    def polygon(self, points, fill):
        self.draw.polygon(self.coordinates(points), fill=fill)

    def rounded_rectangle(self, bounds, radius, fill):
        self.draw.rounded_rectangle(self.coordinates(bounds), radius=radius * self.scale, fill=fill)

    def rectangle(self, bounds, fill):
        self.draw.rectangle(self.coordinates(bounds), fill=fill)

    def point(self, point, fill):
        x, y = point
        self.ellipse((x - 0.4, y - 0.4, x + 0.4, y + 0.4), fill=fill)


def mark(draw, at, radius, color, motif):
    x, y = at
    r = radius
    if motif == "leaf":
        draw.polygon(
            [
                (x, y + r),
                (x - r * 0.65, y),
                (x - r * 0.4, y - r * 0.6),
                (x + r * 0.55, y - r),
                (x + r * 0.63, y - r * 0.05),
            ],
            fill=color,
        )
        draw.line(
            [(x, y + r), (x + r * 0.21, y - r * 0.49)],
            fill=tint(color, -53),
            width=max(1, round(r / 7)),
        )
    elif motif == "shell":
        draw.arc((x - r, y - r, x + r, y + r), 180, 360, fill=color, width=max(1, round(r / 5)))
        draw.arc(
            (x - r * 0.56, y - r * 0.61, x + r * 0.56, y + r * 0.61),
            180,
            360,
            fill=color,
            width=max(1, round(r / 7)),
        )
        draw.ellipse((x - r * 0.15, y, x + r * 0.15, y + r * 0.30), fill=color)
    else:
        draw.polygon(
            [
                (x, y - r),
                (x + r * 0.23, y - r * 0.24),
                (x + r * 0.68, y),
                (x + r * 0.23, y + r * 0.24),
                (x, y + r),
                (x - r * 0.23, y + r * 0.24),
                (x - r * 0.68, y),
                (x - r * 0.23, y - r * 0.24),
            ],
            fill=color,
        )


def hero_texture(hero, surface):
    coat, gold, light = map(rgb, HEROES[hero][:3])
    motif = HEROES[hero][3]
    color = {
        "fabric": coat,
        "seam": tint(coat, -22),
        "trim": gold,
        "steel": tint(coat, -25),
        "leather": rgb("#625066"),
        "shadow": rgb("#24334e"),
        "rune": light,
    }[surface]
    resolution = MASTER_SIZE if surface in ("fabric", "seam", "trim") else DETAIL_SIZE
    image = Image.new("RGB", (resolution, resolution))
    draw = Brush(image)
    for row in range(resolution):
        y = row / resolution
        glow = 16 * math.cos((y - 0.26) * math.tau) + 9 - y * 18
        draw.draw.line((0, row, resolution - 1, row), fill=tint(color, glow))
    if surface in ("fabric", "seam"):
        # Interlaced threads, with a small shadow against each raised strand.
        for y in range(3, SIZE, 3):
            for x in range(3 + (y // 3 % 2) * 2, SIZE, 4):
                draw.line((x, y, x + 1.6, y), fill=tint(color, 22), width=0.44)
                draw.line((x, y + 0.62, x + 1.5, y + 0.62), fill=tint(color, -25), width=0.33)
        for y in range(12, SIZE, 19):
            for x in range(8 + (y // 19 % 2) * 10, SIZE, 21):
                draw.line((x, y, x + 3, y + 2), fill=tint(color, 19), width=2)
        for y in (28, 222):
            draw.line((0, y, SIZE, y), fill=tint(color, -31), width=8)
            for x in range(4, SIZE, 12):
                draw.line((x, y, x + 5, y), fill=tint(gold, -10), width=3)
                draw.line((x + 0.6, y - 0.7, x + 4.4, y - 0.7), fill=tint(gold, 30), width=0.42)
        mark(draw, (128, 119), 37, tint(color, -37), motif)
        mark(draw, (128, 114), 29, gold, motif)
        for x in (56, 200):
            mark(draw, (x, 151), 12, light, "star")
    elif surface in ("trim", "steel", "leather"):
        for y in (25, 225):
            draw.line((0, y, SIZE, y), fill=tint(color, -24), width=10)
            draw.line((0, y - 5, SIZE, y - 5), fill=tint(color, 30), width=3)
        for x in (52, 128, 204):
            mark(draw, (x, 122), 20, tint(color, 34), motif)
    elif surface == "shadow":
        for x in (42, 214):
            draw.ellipse((x - 17, 141, x + 17, 174), fill=tint(coat, 15))
    return image


def eye_texture(hero):
    image = Image.new("RGB", (DETAIL_SIZE, DETAIL_SIZE), "#263750")
    draw = Brush(image)
    for x in (64, 192):
        draw.rounded_rectangle((x - 36, 28, x + 36, 226), radius=28, fill=HEROES[hero][2])
        draw.ellipse((x - 20, 47, x + 5, 106), fill="#fff6e8")
    return image


def terrain_texture(color, style, resolution=DETAIL_SIZE):
    color = rgb(color)
    rng = random.Random(81)
    image = Image.new("RGB", (resolution, resolution), tint(color, -38))
    draw = Brush(image)
    if style == "moss":
        pixels = []
        angles = [sample / resolution * math.tau for sample in range(resolution)]
        for v in angles:
            for u in angles:
                patches = math.sin(u + 1.5 * math.sin(v)) + math.cos(2 * v - u)
                edge = math.sin(3 * u + 2 * v) * math.cos(3 * v - u)
                grass = math.sin(u * 57 + v * 23) * math.cos(v * 31 - u * 41)
                pixels.append(tint(color, 8 * patches + 3 * edge + 2 * grass))
        image.putdata(pixels)
        for i in range(90):
            x, y = rng.randrange(10, 246), rng.randrange(10, 246)
            if i % 7 == 0:
                draw.ellipse((x - 7, y - 3, x + 7, y + 4), fill=(151, 168, 166))
                draw.arc((x - 7, y - 4, x + 7, y + 6), 182, 345, fill=(176, 190, 184), width=2)
            else:
                draw.line((x - 3, y, x, y + 4, x + 1, y - 4), fill=tint(color, -18), width=2)
                if i % 4 == 0:
                    bloom = rng.choice(((229, 175, 194), (228, 213, 161), (178, 174, 214)))
                    for dx, dy in ((0, -3), (-3, 0), (3, 0)):
                        draw.ellipse((x + dx - 2, y + dy - 2, x + dx + 2, y + dy + 2), fill=bloom)
                        draw.line((x + dx, y + dy, x, y), fill=tint(bloom, -20), width=0.4)
                    draw.point((x, y), fill=(246, 221, 157))
    elif style == "stone":
        for row in range(4):
            for col in range(-1, 4):
                x = col * 64 + (row % 2) * 32
                y = row * 64
                shade = tint(color, rng.randint(-12, 9))
                draw.rounded_rectangle((x + 2, y + 2, x + 62, y + 62), 10, fill=shade)
                draw.line((x + 12, y + 5, x + 52, y + 5), fill=tint(shade, 19), width=3)
                draw.line((x + 13, y + 59, x + 51, y + 59), fill=tint(shade, -16), width=3)
    elif style in ("wood", "strata"):
        for row in range(5):
            y = round(row * SIZE / 5)
            height = round((row + 1) * SIZE / 5) - y
            shade = tint(color, rng.randint(-13, 13))
            draw.rectangle((0, y + 2, SIZE, y + height - 2), fill=shade)
            for i in range(4):
                offset = 8 + i * 9
                phase = rng.uniform(0, math.tau)
                points = [
                    (x / 2, y + offset + 4 * math.sin(x / (2 * SIZE) * math.tau + phase))
                    for x in range(2 * SIZE + 1)
                ]
                draw.line(points, fill=tint(shade, -13 + 8 * i), width=2)
                draw.line([(x, y + 2.1) for x, y in points], fill=tint(shade, 9), width=0.38)
            if style == "wood":
                x = 44 + (row % 3) * 77
                draw.ellipse((x - 14, y + 18, x + 14, y + 32), outline=tint(shade, -21), width=2)
    else:
        for row in range(resolution):
            angle = row / resolution * math.tau
            shine = math.sin(angle) * 12 + math.cos(angle * 3) * 5
            draw.draw.line((0, row, resolution - 1, row), fill=tint(color, shine))
        for x, y in ((64, 64), (192, 192), (64, 192), (192, 64)):
            mark(draw, (x, y), 25, tint(color, 32), "star")
    for _ in range(260):
        x, y = rng.uniform(2, 254), rng.uniform(2, 254)
        bump = rng.uniform(0.3, 1.1)
        draw.ellipse((x, y, x + bump * 1.8, y + bump), fill=tint(color, rng.randint(-14, 14)))
    for i in range(34):
        x, y = rng.randrange(7, 248), rng.randrange(7, 248)
        edge = abs((y % 64) - 32)
        size = rng.randrange(1, 4)
        if style == "stone" and edge < 28 and i % 9 == 0:
            moss = (118, 159, 133)
            draw.ellipse((x - 6, y - 3, x + 6, y + 3), fill=moss)
            for dx, dy in ((0, -3), (-3, 0), (3, 0), (0, 3)):
                draw.ellipse((x + dx - 2, y + dy - 2, x + dx + 2, y + dy + 2), fill=(248, 207, 217))
            draw.point((x, y), fill=(244, 190, 110))
        else:
            draw.ellipse((x, y, x + size * 2, y + size), fill=tint(color, rng.randint(-12, 19)))
    return image


def detailed_surface(color, style, resolution):
    image = terrain_texture(color, style, resolution)
    brush = Brush(image)
    rng = random.Random(324)
    base = rgb(color)
    for _ in range(240):
        x, y = rng.uniform(2, 254), rng.uniform(2, 254)
        run = rng.uniform(1, 5)
        if style == "wood":
            brush.line(((x, y), (x + run * 2, y + 0.45)), tint(base, -15), 0.42)
        elif style in ("stone", "strata"):
            shade = tint(base, rng.choice((-26, -18, 13, 21)))
            brush.line(
                ((x, y), (x + run, y + run * 0.2), (x + run * 1.3, y + run * 0.6)), shade, 0.4
            )
        elif style in ("metal", "gem"):
            brush.line(((x, y), (x + run, y + 0.3)), tint(base, 20), 0.3)
    # Two scales of fine grain remain visible as the camera approaches a surface.
    grain = Image.new("L", image.size, 128)
    for grid, strength in ((48, 10), (256, 5)):
        raw = bytes(rng.randrange(128 - strength, 129 + strength) for _ in range(grid * grid))
        layer = Image.frombytes("L", (grid, grid), raw).resize(image.size, Image.Resampling.BICUBIC)
        grain = ImageChops.add(grain, layer, offset=-128)
    return ImageChops.add(image, Image.merge("RGB", (grain, grain, grain)), offset=-128)


def png(image):
    buffer = BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


class Model:
    def __init__(self, path):
        self.path = path
        contents = path.read_bytes()
        length, kind = struct.unpack_from("<I4s", contents, 12)
        assert contents[:4] == b"glTF" and kind == b"JSON"
        self.doc = json.loads(contents[20 : 20 + length])
        self.data = bytearray(contents[28 + length :])
        extras = self.doc["asset"].setdefault("extras", {})
        base = extras.get("sprite_texture_base")
        if base:
            # The baker owns all material textures and UVs in these exports.
            del self.data[base["bytes"] :]
            for key in ("accessors", "bufferViews", "materials"):
                del self.doc[key][base[key] :]
            for key in ("images", "textures", "samplers"):
                self.doc.pop(key)
        else:
            assert "textures" not in self.doc
            extras["sprite_texture_base"] = {
                "bytes": len(self.data),
                **{key: len(self.doc[key]) for key in ("accessors", "bufferViews", "materials")},
            }
        self.base = extras["sprite_texture_base"]
        self.doc["samplers"] = [{"magFilter": 9729, "minFilter": 9987}]

    def view(self, data, target=None):
        self.data.extend(b"\0" * (-len(self.data) % 4))
        view = {"buffer": 0, "byteOffset": len(self.data), "byteLength": len(data)}
        if target is not None:
            view["target"] = target
        self.data.extend(data)
        views = self.doc["bufferViews"]
        views.append(view)
        return len(views) - 1

    def uv(self, points):
        values = b"".join(struct.pack("<2f", *point) for point in points)
        accessors = self.doc["accessors"]
        accessors.append(
            {
                "bufferView": self.view(values, 34962),
                "componentType": 5126,
                "type": "VEC2",
                "count": len(points),
            }
        )
        return len(accessors) - 1

    def points(self, index):
        accessor = self.doc["accessors"][index]
        view = self.doc["bufferViews"][accessor["bufferView"]]
        offset = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
        stride = view.get("byteStride", 12)
        assert accessor["componentType"] == 5126 and accessor["type"] == "VEC3"
        return [
            struct.unpack_from("<3f", self.data, offset + i * stride)
            for i in range(accessor["count"])
        ]

    def texture(self, name, image):
        images = self.doc.setdefault("images", [])
        textures = self.doc.setdefault("textures", [])
        textures.append({"source": len(images), "sampler": 0})
        images.append({"name": name, "bufferView": self.view(png(image)), "mimeType": "image/png"})
        return len(textures) - 1

    def paint(self, material, image, roughness, metallic=0.0):
        index = self.texture(material["name"], image)
        material["pbrMetallicRoughness"] = {
            "baseColorTexture": {"index": index},
            "metallicFactor": metallic,
            "roughnessFactor": roughness,
        }
        return index

    def write(self):
        self.data.extend(b"\0" * (-len(self.data) % 4))
        self.doc["buffers"][0]["byteLength"] = len(self.data)
        description = json.dumps(self.doc, separators=(",", ":")).encode()
        description += b" " * (-len(description) % 4)
        header = struct.pack(
            "<4sIIII",
            b"glTF",
            2,
            28 + len(description) + len(self.data),
            len(description),
            int.from_bytes(b"JSON", "little"),
        )
        self.path.write_bytes(
            header + description + struct.pack("<I4s", len(self.data), b"BIN\0") + self.data
        )


def landscape(name, palette):
    model = Model(ROOT / f"maps/{name}.glb")
    materials = model.doc["materials"]
    for material in materials:
        surface = material["name"]
        color, style = palette[surface]
        resolution = (
            2048
            if surface
            in (
                "basalt",
                "high stone",
                "causeway",
                "dock wood",
                "Storm slate",
                "Pearl slate",
                "Lagoon slate",
            )
            else MASTER_SIZE
        )
        image = detailed_surface(color, style, resolution)
        base = material["pbrMetallicRoughness"]
        rough, metallic = material.setdefault("extras", {}).setdefault(
            "paint_factors", [base.get("roughnessFactor", 0.75), base.get("metallicFactor", 0)]
        )
        model.paint(material, image, rough, metallic)
        if style in ("stone", "wood", "metal", "strata"):
            tone = image.convert("L").resize((512, 512), Image.Resampling.LANCZOS)
            roughness = tone.point(
                lambda value: min(255, max(0, round(255 * rough + (128 - value) * 0.35)))
            )
            metal = Image.new("L", tone.size, round(255 * metallic))
            pbr = material["pbrMetallicRoughness"]
            pbr["metallicRoughnessTexture"] = {
                "index": model.texture(
                    f"{surface} roughness", Image.merge("RGB", (metal, roughness, metal))
                )
            }
            pbr["roughnessFactor"] = 1
            pbr["metallicFactor"] = 1
    for mesh in model.doc["meshes"]:
        for primitive in mesh["primitives"]:
            attributes = primitive["attributes"]
            positions = model.points(attributes["POSITION"])
            normals = model.points(attributes["NORMAL"])
            style = palette[materials[primitive["material"]]["name"]][1]
            scale = {"wood": 3.6, "moss": 8.0}.get(style, 5.6)
            uvs = []
            for (x, y, z), (nx, ny, nz) in zip(positions, normals):
                # World-space projections keep the pattern aligned across map batches.
                if abs(ny) >= max(abs(nx), abs(nz)):
                    u, v = x, z
                elif abs(nx) > abs(nz):
                    u, v = z, -y
                else:
                    u, v = x, -y
                uvs.append((u / scale, v / scale))
            attributes["TEXCOORD_0"] = model.uv(uvs)
    model.write()


def structure_textures(props):
    detailed_surface("#9691b0", "stone", MASTER_SIZE).save(
        props / "carved_stone.png", optimize=True
    )
    detailed_surface("#e3b38b", "metal", MASTER_SIZE).save(props / "rose_brass.png", optimize=True)
    crystal = detailed_surface("#c8dde7", "gem", MASTER_SIZE)
    brush = Brush(crystal)
    for x in range(-48, 256, 48):
        brush.line(((x, 0), (x + 41, 100), (x + 15, 182), (x + 51, 256)), "#f2f8fb", 1.2)
        brush.line(((x + 15, 100), (x + 41, 100), (x + 59, 133)), "#a1bdcb", 0.6)
    crystal.save(props / "structure_crystal.png", optimize=True)


def avatar(hero):
    model = Model(ROOT / f"heroes/{hero}.glb")
    materials = model.doc["materials"]
    for material in materials:
        name = material["name"]
        model.paint(material, hero_texture(hero, name), 0.49 if name == "trim" else 0.76, 0.06)
        if name == "rune":
            material["emissiveFactor"] = [0.28, 0.27, 0.38]
    eye_material = {"name": "eyes", "emissiveFactor": [0.74, 0.83, 0.82]}
    eye_texture_index = model.paint(eye_material, eye_texture(hero), 0.62)
    eye_material["emissiveTexture"] = {"index": eye_texture_index}
    materials.append(eye_material)
    rune = next(i for i, material in enumerate(materials) if material["name"] == "rune")
    for mesh in model.doc["meshes"]:
        mesh["primitives"] = [
            part for part in mesh["primitives"] if not part.get("extras", {}).get("sprite_ornament")
        ]
        for primitive in list(mesh["primitives"]):
            attributes = primitive["attributes"]
            positions = model.points(attributes["POSITION"])
            if primitive["material"] == model.base["materials"]:
                primitive["material"] = rune
            body = mesh["name"] == "Body"
            eyes = body and primitive["material"] == rune
            if eyes:
                # The original rune primitive holds the visor and a back ornament.
                # Put each triangle into its own material without changing its vertices.
                split_visor(model, mesh, primitive, positions)
                continue
            axes = list(zip(*positions))
            bounds = [(min(axis), max(max(axis) - min(axis), 0.001)) for axis in axes]
            uvs = [
                ((x - bounds[0][0]) / bounds[0][1], 1 - (y - bounds[1][0]) / bounds[1][1])
                for x, y, _ in positions
            ]
            if body and materials[primitive["material"]]["name"] == "fabric":
                uvs = [
                    (u, (1 - (y - 0.03) / 0.67) if y <= 0.71 else 0.045)
                    for (u, _), (_, y, _) in zip(uvs, positions)
                ]
            attributes["TEXCOORD_0"] = model.uv(uvs)
    model.write()


def split_visor(model, mesh, primitive, positions):
    # On rebake the original index accessor is still the source of both pieces.
    index = primitive.setdefault("extras", {}).setdefault(
        "sprite_visor_indices", primitive["indices"]
    )
    accessor = model.doc["accessors"][index]
    view = model.doc["bufferViews"][accessor["bufferView"]]
    offset = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    code = {5123: "H", 5125: "I"}[accessor["componentType"]]
    indices = struct.unpack_from(f"<{accessor['count']}{code}", model.data, offset)
    visor, ornament = [], []
    for start in range(0, len(indices), 3):
        triangle = indices[start : start + 3]
        part = visor if all(positions[i][2] < -0.18 for i in triangle) else ornament
        part.extend(triangle)
    assert visor
    xs, ys = [[positions[i][axis] for i in visor] for axis in (0, 1)]
    left, bottom = min(xs), min(ys)
    width, height = max(xs) - left, max(ys) - bottom
    primitive["attributes"]["TEXCOORD_0"] = model.uv(
        [
            (
                min(0.999, max(0.0, (x - left) / width)),
                min(0.999, max(0.0, 1 - (y - bottom) / height)),
            )
            for x, y, _ in positions
        ]
    )
    if ornament:
        # The ornament remains in the original rune material.
        mesh["primitives"].append(
            {
                "attributes": {
                    **primitive["attributes"],
                    "TEXCOORD_0": model.uv([((x + 0.2) / 0.4, y) for x, y, _ in positions]),
                },
                "indices": pack_indices(model, ornament, code, accessor["componentType"]),
                "material": primitive["material"],
                "extras": {"sprite_ornament": True},
            }
        )
    primitive["indices"] = pack_indices(model, visor, code, accessor["componentType"])
    primitive["material"] = model.base["materials"]


def pack_indices(model, indices, code, component):
    accessors = model.doc["accessors"]
    accessors.append(
        {
            "bufferView": model.view(struct.pack(f"<{len(indices)}{code}", *indices), 34963),
            "type": "SCALAR",
            "componentType": component,
            "count": len(indices),
        }
    )
    return len(accessors) - 1


def minion_textures(props):
    # Repeat each emblem around the shell so a role reads from either side of the lane.
    designs = (
        ("warrior", "#4d686e", "metal", "#f5c383", "shell"),
        ("mage", "#6860a6", "gem", "#e2c6ff", "star"),
        ("archer", "#4e785b", "wood", "#f5df9c", "leaf"),
    )
    for kind, base, surface, accent, emblem in designs:
        image = terrain_texture(base, surface)
        draw = Brush(image)
        color, trim = rgb(base), rgb(accent)
        for y in (83, 173):
            draw.rectangle((0, y - 5, 256, y + 5), tint(color, -32))
            draw.line(((0, y - 4), (256, y - 4)), trim, 3)
            draw.line(((0, y + 4), (256, y + 4)), tint(color, 44), 2)
        for x in range(32, 256, 64):
            draw.ellipse((x - 21, 104, x + 21, 152), fill=tint(color, -34), outline=trim, width=3)
            mark(draw, (x, 128), 14, trim, emblem)
            for side in (-1, 1):
                for y in (94, 162):
                    rivet = x + side * 19
                    draw.ellipse((rivet - 3, y - 3, rivet + 3, y + 3), fill=trim)
        image.save(props / f"minion_{kind}.png", optimize=True)


if __name__ == "__main__":
    for hero in HEROES:
        avatar(hero)
    landscape("gale_reach", TERRAIN)
    landscape("the_bellring", BELLRING)
    props = ROOT / "textures"
    props.mkdir(exist_ok=True)
    structure_textures(props)
    terrain_texture("#acc5d2", "gem").save(props / "sprite_shell.png", optimize=True)
    minion_textures(props)
