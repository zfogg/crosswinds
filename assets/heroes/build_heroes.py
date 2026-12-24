"""Build the three articulated hero models with Blender's Python module."""

import argparse
import math
import re
from pathlib import Path

import bpy
import bmesh
from mathutils import Vector


HERE = Path(__file__).resolve().parent
UP = Vector((0, 1, 0))
X = Vector((1, 0, 0))
Z = Vector((0, 0, 1))
CURVE_SIDES = 32
STEPS_PER_RING = 4

STYLE = {
    "Brann": ((0.037, 0.145, 0.17), (0.56, 0.29, 0.077), (0.19, 0.83, 0.73)),
    "Sable": ((0.035, 0.18, 0.15), (0.36, 0.47, 0.18), (0.47, 0.90, 0.40)),
    "Ione": ((0.119, 0.055, 0.26), (0.57, 0.44, 0.77), (0.42, 0.47, 1.0)),
    "Pip": ((0.45, 0.13, 0.24), (0.90, 0.55, 0.18), (0.30, 0.86, 0.75)),
}


def blender(point):
    return (point[0], -point[2], point[1])


def curved_profile(rings):
    """Round the profile through its control rings without overshooting their radii."""
    slopes = [
        tuple((end[axis] - start[axis]) / (end[0] - start[0]) for axis in (1, 2))
        for start, end in zip(rings, rings[1:])
    ]
    tangents = [slopes[0]]
    for before, after in zip(slopes, slopes[1:]):
        tangents.append(
            tuple(2 * a * b / (a + b) if a * b > 0 else 0.0 for a, b in zip(before, after))
        )
    tangents.append(slopes[-1])

    for ring, (start, end) in enumerate(zip(rings, rings[1:])):
        height = end[0] - start[0]
        for step in range(STEPS_PER_RING):
            t = step / STEPS_PER_RING
            blend = t * t * (3 - 2 * t)
            radii = tuple(
                (1 - blend) * a + blend * b + height * t * (1 - t) * ((1 - t) * da - t * db)
                for a, b, da, db in zip(start[1:], end[1:], tangents[ring], tangents[ring + 1])
            )
            yield (start[0] + height * t, *radii)
    yield rings[-1]


class Part:
    def __init__(self, name, pivot):
        self.name = name
        self.pivot = pivot
        self.vertices = []
        self.faces = []
        self.surfaces = []
        self.smooth_faces = []

    def surface(self, points, faces, material, *, smooth_faces=0, bevel=0.0):
        if bevel:
            mesh = bmesh.new()
            for point in points:
                mesh.verts.new(point)
            mesh.verts.ensure_lookup_table()
            for face in faces:
                mesh.faces.new([mesh.verts[i] for i in face])
            bmesh.ops.bevel(
                mesh,
                geom=list(mesh.edges),
                offset=bevel,
                segments=3,
                affect="EDGES",
                clamp_overlap=True,
            )
            bmesh.ops.recalc_face_normals(mesh, faces=list(mesh.faces))
            mesh.verts.index_update()
            points = [vertex.co.copy() for vertex in mesh.verts]
            faces = [tuple(vertex.index for vertex in face.verts) for face in mesh.faces]
            mesh.free()
        offset = len(self.vertices)
        self.vertices.extend(map(blender, points))
        self.faces.extend(tuple(i + offset for i in face) for face in faces)
        self.surfaces.extend([material] * len(faces))
        self.smooth_faces.extend([True] * smooth_faces + [False] * (len(faces) - smooth_faces))

    def loft(self, center, rings, material, *, sides=CURVE_SIDES, twist=0.0, faceted=False):
        """Connect elliptical cross-sections in the game's Y-up coordinates."""
        if not faceted and len(rings) > 2:
            rings = list(curved_profile(rings))
        cx, cy, cz = center
        points = [
            (cx + x * math.cos(angle), cy + height, cz + z * math.sin(angle))
            for height, x, z in rings
            for angle in (i * math.tau / sides + twist for i in range(sides))
        ]
        faces = []
        for ring in range(len(rings) - 1):
            base = ring * sides
            for i in range(sides):
                other = (i + 1) % sides
                faces.append((base + i, base + sides + i, base + sides + other, base + other))
        top = (len(rings) - 1) * sides
        self.surface(
            points,
            [*faces, tuple(range(sides)), tuple(reversed(range(top, top + sides)))],
            material,
            smooth_faces=0 if faceted else len(faces),
        )

    def box(self, center, size, material, axes=(X, UP, Z)):
        center = Vector(center)
        x, y, z = [axis * extent * 0.5 for axis, extent in zip(axes, size)]
        self.surface(
            [
                center - x - y - z,
                center + x - y - z,
                center + x + y - z,
                center - x + y - z,
                center - x - y + z,
                center + x - y + z,
                center + x + y + z,
                center - x + y + z,
            ],
            [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (3, 7, 6, 2), (0, 4, 7, 3), (1, 2, 6, 5)],
            material,
            bevel=min(size) * 0.18,
        )

    def rod(self, a, b, width, material, depth=None):
        start, end = Vector(a), Vector(b)
        forward = (end - start).normalized()
        guide = UP if abs(forward.dot(UP)) < 0.9 else X
        side = guide.cross(forward).normalized()
        self.box(
            (start + end) * 0.5,
            (width, depth or width, (end - start).length),
            material,
            (side, forward.cross(side), forward),
        )

    def build(self, materials):
        mesh = bpy.data.meshes.new(self.name)
        mesh.from_pydata(self.vertices, [], self.faces)
        slots = {}
        for name in dict.fromkeys(self.surfaces):
            slots[name] = len(mesh.materials)
            mesh.materials.append(materials[name])
        for polygon, name, smooth in zip(
            mesh.polygons, self.surfaces, self.smooth_faces, strict=True
        ):
            polygon.material_index = slots[name]
            polygon.use_smooth = smooth
        mesh.update()
        obj = bpy.data.objects.new(self.name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        obj.location = blender(self.pivot)


def make_materials(hero):
    coat, trim, glow = STYLE[hero]
    palette = {
        "fabric": (coat, 0.05, 0.78),
        "seam": (tuple(c * 0.52 for c in coat), 0.05, 0.82),
        "trim": (trim, 0.62, 0.39),
        "rune": (glow, 0.12, 0.28),
        "steel": ((0.125, 0.19, 0.23), 0.71, 0.47),
        "leather": ((0.056, 0.032, 0.026), 0.05, 0.84),
        "shadow": ((0.013, 0.02, 0.024), 0.1, 0.65),
    }
    materials = {}
    for name, (color, metal, roughness) in palette.items():
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        material.diffuse_color = (*color, 1)
        shader = material.node_tree.nodes.get("Principled BSDF")
        shader.inputs["Base Color"].default_value = (*color, 1)
        shader.inputs["Metallic"].default_value = metal
        shader.inputs["Roughness"].default_value = roughness
        if name == "rune":
            shader.inputs["Emission Color"].default_value = (*color, 1)
            shader.inputs["Emission Strength"].default_value = 1.8
        materials[name] = material
    return materials


def torso(hero, width, head, depth):
    body = Part("Body", (0, 0, 0))
    w, d = width * 0.5, depth * 0.5
    body.loft(
        (0, 0, 0),
        [(-0.2, w * 0.72, d * 0.66), (-0.07, w * 0.8, d), (0.1, w * 0.8, d * 0.76)],
        "leather",
    )
    body.loft(
        (0, 0, 0),
        [
            (0.03, w * 0.72, d * 0.67),
            (0.31, w, d),
            (0.53, w * 0.87, d * 0.83),
            (0.70, w * 0.31, d * 0.56),
        ],
        "fabric",
    )
    body.loft((0, 0, 0), [(-0.005, w * 0.76, d * 0.82), (0.063, w * 0.8, d * 0.81)], "trim")
    body.box((0, 0.028, -d * 0.84), (0.12, 0.078, 0.044), "steel")
    head_scale = 1.25 if hero == "Pip" else 1.0
    body.loft(
        (0, head, 0),
        [
            (-0.2, 0.114 * head_scale, 0.105 * head_scale),
            (-0.12, 0.174 * head_scale, 0.155 * head_scale),
            (0.015, 0.194 * head_scale, 0.19 * head_scale),
            (0.14, 0.165 * head_scale, 0.149 * head_scale),
            (0.218, 0.07 * head_scale, 0.06 * head_scale),
        ],
        "steel" if hero == "Brann" else "seam",
        twist=math.pi / 12,
    )
    if hero == "Pip":
        body.box((0, head - 0.005, -0.232), (0.28, 0.135, 0.03), "shadow")
        for side in (-1, 1):
            body.box((side * 0.073, head + 0.006, -0.252), (0.052, 0.073, 0.018), "rune")
            body.box((side * 0.073, head - 0.005, -0.265), (0.018, 0.029, 0.01), "shadow")
    else:
        body.box((0, head + 0.008, -0.183), (0.25, 0.093, 0.036), "shadow")
        body.box((0, head + 0.014, -0.203), (0.147, 0.026, 0.018), "rune")
    if hero == "Brann":
        for seam in (-0.117, 0.117):
            body.rod(
                (seam, head - 0.14, -0.17), (seam * 0.65, head + 0.14, -0.145), 0.045, "trim", 0.027
            )
        for y, scale in [(0.21, 0.95), (0.32, 1.0), (0.45, 0.9)]:
            body.loft((0, y, 0), [(-0.066, w * scale, d * 0.91), (0.032, w * scale, d)], "steel")
        for side in (-1, 1):
            body.rod(
                (side * 0.083, 0.14, d * 0.91), (side * 0.25, 0.55, d * 0.79), 0.086, "trim", 0.026
            )
        body.loft(
            (0.0, 0.37, d * 0.96),
            [(-0.16, 0.14, 0.049), (-0.11, 0.17, 0.062), (0.11, 0.17, 0.062), (0.16, 0.14, 0.049)],
            "steel",
        )
        body.box((0.0, 0.37, d + 0.063), (0.054, 0.26, 0.012), "rune")
    elif hero == "Sable":
        body.loft(
            (0, head, 0.02),
            [(0.06, 0.19, 0.17), (0.15, 0.168, 0.163), (0.225, 0.078, 0.108)],
            "fabric",
        )
        body.rod((-w * 0.69, 0.15, d * 0.85), (w * 0.63, 0.55, d * 0.80), 0.08, "leather", 0.028)
        body.rod((0.16, 0.16, d * 0.75), (0.02, 0.60, d * 0.99), 0.133, "leather")
        for n in range(3):
            x = n * 0.037 - 0.017
            body.rod((x + 0.053, 0.39, d * 1.23), (x, 0.78, d * 1.33), 0.016, "trim")
            body.box((x, 0.75, d * 1.33), (0.053, 0.122, 0.021), "fabric")
    elif hero == "Pip":
        # A soft courier cap, two little fins, and a folded screen on her pack.
        body.loft(
            (0, head, 0.015),
            [(0.04, 0.25, 0.225), (0.14, 0.23, 0.21), (0.225, 0.12, 0.13), (0.25, 0.04, 0.05)],
            "fabric",
        )
        body.loft(
            (0.0, head + 0.24, 0.03),
            [(-0.025, 0.03, 0.03), (0.03, 0.07, 0.07), (0.085, 0.025, 0.025)],
            "rune",
        )
        for side in (-1, 1):
            a = (side * 0.18, head + 0.10, 0.03)
            b = (side * 0.40, head + 0.28, 0.06)
            c = (side * 0.30, head - 0.02, 0.08)
            body.surface(
                [
                    a,
                    b,
                    c,
                    (a[0], a[1], a[2] + 0.04),
                    (b[0], b[1], b[2] + 0.04),
                    (c[0], c[1], c[2] + 0.04),
                ],
                [(0, 1, 2), (5, 4, 3), (0, 3, 4, 1), (1, 4, 5, 2), (2, 5, 3, 0)],
                "trim",
                bevel=0.012,
            )
        body.rod((-w * 0.75, 0.16, -d * 0.84), (w * 0.68, 0.55, -d * 0.84), 0.055, "leather")
        body.box((w * 0.92, 0.10, -0.03), (0.18, 0.20, 0.12), "leather")
        body.box((w * 0.92, 0.13, -0.10), (0.14, 0.055, 0.02), "trim")
        body.box((0.0, 0.33, d + 0.10), (0.40, 0.45, 0.16), "leather")
        body.box((0.0, 0.38, d + 0.20), (0.42, 0.32, 0.07), "trim")
        for x in (-0.13, 0.0, 0.13):
            body.box((x, 0.38, d + 0.245), (0.105, 0.28, 0.025), "fabric")
        body.box((0.0, 0.38, d + 0.26), (0.07, 0.07, 0.02), "rune")
    else:
        body.loft(
            (0, head, 0.012),
            [(0.105, 0.184, 0.157), (0.134, 0.19, 0.162), (0.168, 0.168, 0.145)],
            "trim",
        )
        for side in (-1, 1):
            body.rod((side * 0.08, 0.60, 0.05), (side * 0.24, 0.81, 0.105), 0.089, "trim", 0.031)
        body.loft(
            (0.0, 0.39, d * 0.9),
            [(-0.148, 0.019, 0.019), (0, 0.098, 0.05), (0.141, 0.018, 0.025)],
            "rune",
            sides=6,
            faceted=True,
        )
    return body


def leg(side, width):
    part = Part(f"Leg.{side}", (side * width * 0.21, -0.12, 0.0))
    t = width * 0.15
    part.loft(
        (0, 0, 0),
        [(-0.66, t * 0.74, t * 0.76), (-0.44, t, t), (-0.19, t * 1.03, t * 0.91), (0.055, t, t)],
        "leather",
    )
    part.loft(
        (0, 0, -0.068),
        [
            (-0.82, t * 0.98, 0.157),
            (-0.78, t, 0.162),
            (-0.67, t * 0.8, 0.117),
            (-0.61, t * 0.74, 0.089),
        ],
        "steel",
    )
    part.loft(
        (0, 0, -0.037),
        [(-0.56, t * 0.74, t), (-0.49, t, t), (-0.31, t * 0.98, t * 0.94), (-0.25, t * 0.73, t)],
        "trim",
    )
    return part


def arm(hero, side, width):
    part = Part(f"Arm.{side}", (side * (width * 0.45 + 0.075), 0.56, 0.0))
    plate = 0.195 if hero == "Brann" else 0.12
    part.loft(
        (0, 0, 0),
        [
            (-0.13, plate * 0.75, 0.109),
            (-0.055, plate, 0.165),
            (0.054, plate, 0.147),
            (0.126, plate * 0.55, 0.09),
        ],
        "trim",
    )
    part.loft(
        (side * 0.065, -0.27, -0.02),
        [(-0.26, 0.071, 0.082), (-0.12, 0.098, 0.106), (0.09, 0.095, 0.108), (0.245, 0.06, 0.075)],
        "fabric",
    )
    part.loft(
        (side * 0.09, -0.48, -0.03),
        [(-0.1, 0.066, 0.08), (-0.046, 0.095, 0.105), (0.071, 0.089, 0.1), (0.12, 0.081, 0.084)],
        "steel",
    )
    if side == 1:
        weapon(part, hero)
    return part


def weapon(part, hero):
    x, z = 0.145, -0.086
    if hero == "Brann":
        part.rod((x, -0.88, z), (x, 0.42, z), 0.105, "steel")
        part.rod((x, -0.59, z), (x, -0.28, z), 0.125, "leather")
        part.rod((x - 0.27, 0.24, z), (x + 0.27, 0.24, z), 0.103, "trim")
        for side in (-1, 1):
            elbow = (x + side * 0.31, -1.00, z)
            tip = (x + side * 0.56, -0.64, z)
            part.rod((x, -0.81, z), elbow, 0.193, "steel", 0.13)
            part.rod(elbow, tip, 0.166, "steel", 0.13)
            part.rod(tip, (x + side * 0.66, -0.60, z), 0.132, "trim")
            part.rod(
                (x + side * 0.36, -0.91, z - 0.075),
                (x + side * 0.52, -0.69, z - 0.075),
                0.024,
                "rune",
            )
    elif hero == "Sable":
        points = [
            (x, -1.02, z + 0.12),
            (x, -0.87, z - 0.11),
            (x, -0.69, z - 0.216),
            (x, -0.49, z - 0.25),
            (x, -0.23, z - 0.21),
            (x, -0.018, z - 0.08),
            (x, 0.10, z + 0.12),
        ]
        for i, (a, b) in enumerate(zip(points, points[1:])):
            part.rod(a, b, 0.049 if i in (0, 5) else 0.074, "trim", 0.048)
        part.rod(points[0], points[-1], 0.013, "rune")
        part.loft(
            (x, -0.49, z - 0.25),
            [(-0.102, 0.032, 0.044), (0, 0.082, 0.076), (0.097, 0.025, 0.03)],
            "steel",
        )
    elif hero == "Pip":
        # A compact forked sling with a glowing parcel in its pouch.
        part.rod((x, -0.55, z), (x, -0.12, z), 0.085, "leather")
        for side in (-1, 1):
            tip = (x + side * 0.20, 0.08, z)
            part.rod((x, -0.18, z), tip, 0.055, "trim")
            part.rod(tip, (x, -0.03, z - 0.025), 0.018, "leather")
        part.box((x, -0.03, z - 0.03), (0.12, 0.10, 0.075), "rune")
    else:
        part.rod((x, -1.32, z), (x, 0.82, z), 0.066, "steel")
        for y in (-1.19, -0.65, -0.28, 0.52, 0.69):
            part.loft((x, y, z), [(-0.037, 0.049, 0.049), (0.037, 0.049, 0.049)], "trim")
        part.loft(
            (x, 0.92, z),
            [(-0.21, 0.018, 0.018), (0.014, 0.127, 0.103), (0.244, 0.012, 0.011)],
            "rune",
            sides=7,
            faceted=True,
        )
        for side in (-1, 1):
            elbow = (x + side * 0.21, 0.89, z)
            part.rod((x, 0.59, z), elbow, 0.052, "trim")
            part.rod(elbow, (x + side * 0.082, 1.16, z), 0.039, "trim")


def mantle(hero, side, width, depth):
    part = Part(f"Mantle.{side}", (side * width * 0.22, 0.58, depth * 0.46))
    length = 1.20 if hero == "Ione" else 0.72
    seam = side * 0.085
    front = [
        (seam - 0.095, 0, 0),
        (seam + 0.095, 0, 0),
        (seam + 0.116, -length * 0.70, 0.12),
        (seam + 0.035, -length, 0.21),
        (seam - 0.095, -length * 0.86, 0.16),
    ]
    back = [(x, y, z + 0.034) for x, y, z in front]
    faces = [(0, 1, 2, 3, 4), (9, 8, 7, 6, 5)]
    faces.extend((i, i + 5, (i + 1) % 5 + 5, (i + 1) % 5) for i in range(5))
    part.surface(front + back, faces, "fabric", bevel=0.008)
    part.rod((seam, -0.07, 0.043), (seam, -length * 0.68, 0.16), 0.027, "trim", 0.014)
    part.rod(
        (seam, -length * 0.68, 0.16),
        (seam + 0.035, -length * 0.96, 0.239),
        0.021,
        "rune" if hero == "Ione" else "trim",
        0.012,
    )
    return part


def export(hero, width, head, depth):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    materials = make_materials(hero)
    parts = [torso(hero, width, head, depth)]
    for side in (-1, 1):
        parts.extend((leg(side, width), arm(hero, side, width)))
        if hero != "Brann":
            parts.append(mantle(hero, side, width, depth))
    for part in parts:
        part.build(materials)
    if hero == "Pip":
        # Keep her feet at the same contact height while making her visibly smaller.
        for obj in bpy.context.scene.objects:
            if obj.type == "MESH":
                for vertex in obj.data.vertices:
                    vertex.co.z *= 0.82
                obj.location.z = (obj.location.z + 0.94) * 0.82 - 0.94
    bpy.context.scene.name = hero
    bpy.ops.export_scene.gltf(
        filepath=str(HERE / f"{hero.lower()}.glb"),
        export_format="GLB",
        export_cameras=False,
        export_lights=False,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Build articulated Crosswinds hero models.")
    parser.add_argument("--hero", choices=STYLE, help="Build only this hero.")
    parser.add_argument(
        "--dimensions",
        nargs=3,
        type=float,
        metavar=("WIDTH", "HEAD_Y", "DEPTH"),
        help="Override dimensions when building a single hero.",
    )
    args = parser.parse_args()
    if args.dimensions:
        if not args.hero or any(value <= 0 for value in args.dimensions):
            parser.error("--dimensions requires --hero and three positive values")
        export(args.hero, *args.dimensions)
        raise SystemExit(0)
    roster = (HERE / "roster.ron").read_text(encoding="utf-8")
    specs = re.findall(
        r'id: (\w+),\s*name: "[^"]+",\s*silhouette: \(width: ([\d.]+), helmet_y: ([\d.]+), depth: ([\d.]+)\)',
        roster,
    )
    assert {name for name, *_ in specs} <= STYLE.keys()
    if args.hero and not any(name == args.hero for name, *_ in specs):
        parser.error("hero has no roster dimensions; provide --dimensions")
    for name, *dimensions in specs:
        if not args.hero or name == args.hero:
            export(name, *map(float, dimensions))
