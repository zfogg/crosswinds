"""Export the Gale Reach environment from its authoritative RON layout."""

import ast
import math
import random
import re
from pathlib import Path

import bpy
import bmesh
from mathutils import Vector


HERE = Path(__file__).resolve().parent
SOURCE = (HERE / "gale_reach.ron").read_text(encoding="utf-8")
UP = Vector((0, 1, 0))
EAST = Vector((1, 0, 0))
SOUTH = Vector((0, 0, 1))

PALETTE = {
    "basalt": ((0.092, 0.137, 0.16), 0.08, 0.86),
    "wet basalt": ((0.049, 0.086, 0.104), 0.15, 0.68),
    "basalt strata": ((0.163, 0.219, 0.242), 0.08, 0.86),
    "slate": ((0.19, 0.26, 0.31), 0.12, 0.81),
    "high stone": ((0.29, 0.37, 0.43), 0.1, 0.80),
    "aqueduct trim": ((0.39, 0.51, 0.57), 0.12, 0.72),
    "causeway": ((0.33, 0.30, 0.24), 0.04, 0.90),
    "sandstone": ((0.52, 0.43, 0.28), 0.09, 0.86),
    "dock wood": ((0.26, 0.145, 0.087), 0.04, 0.88),
    "pale wood": ((0.38, 0.23, 0.13), 0.05, 0.85),
    "red cedar": ((0.41, 0.17, 0.094), 0.03, 0.89),
    "bronze": ((0.53, 0.30, 0.12), 0.68, 0.42),
    "verdigris": ((0.11, 0.32, 0.30), 0.52, 0.55),
    "signal glass": ((0.19, 0.76, 0.83), 0.18, 0.31),
}

# Split batches into chunks so Bevy can cull distant scenery independently.
batches = {}


def section(name, next_name):
    return SOURCE.split(f"    {name}: [", 1)[1].split(f"    {next_name}:", 1)[0]


def geometry(title, center, vertices, faces):
    chunk = (math.floor(center.x / 26), math.floor(center.z / 26), title)
    points, polygons = batches.setdefault(chunk, ([], []))
    offset = len(points)
    # Blender's glTF exporter converts Z-up to the game's Y-up convention.
    points.extend((point.x, -point.z, point.y) for point in vertices)
    polygons.extend(tuple(index + offset for index in face) for face in faces)


def box(center, size, material, axes=(EAST, UP, SOUTH), *, bevel=0.0):
    center = Vector(center)
    x, y, z = (axis * extent * 0.5 for axis, extent in zip(axes, size))
    if bevel:
        # Keep a broad flat tread while cutting a highlight into the exposed lip.
        east, up, south = axes
        corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)]
        points = [
            center + height + sx * (x - east * inset) + sz * (z - south * inset)
            for height, inset in [(-y, 0.0), (y - up * bevel, 0.0), (y, bevel)]
            for sx, sz in corners
        ]
        faces = [(0, 1, 2, 3), (8, 11, 10, 9)]
        for row in (0, 4):
            for side in range(4):
                edge = (side + 1) % 4
                faces.append((row + side, row + side + 4, row + edge + 4, row + edge))
        geometry(material, center, points, faces)
        return
    points = [
        center - x - y - z,
        center + x - y - z,
        center + x + y - z,
        center - x + y - z,
        center - x - y + z,
        center + x - y + z,
        center + x + y + z,
        center - x + y + z,
    ]
    geometry(
        material,
        center,
        points,
        [
            (0, 3, 2, 1),
            (4, 5, 6, 7),
            (0, 1, 5, 4),
            (3, 7, 6, 2),
            (0, 4, 7, 3),
            (1, 2, 6, 5),
        ],
    )


def beam(start, end, width, depth, material):
    direction = (end - start).normalized()
    guide = EAST if abs(direction.dot(UP)) > 0.9 else UP
    side = guide.cross(direction).normalized()
    box(
        (start + end) * 0.5,
        (width, depth, (end - start).length),
        material,
        (side, direction.cross(side), direction),
    )


def lathe(center, profile, material, sides=96):
    points = []
    for height, radius in profile:
        for side in range(sides):
            angle = math.tau * side / sides
            points.append(
                center + Vector((radius * math.cos(angle), height, radius * math.sin(angle)))
            )
    faces = []
    for ring in range(len(profile) - 1):
        for side in range(sides):
            next_side = (side + 1) % sides
            faces.append(
                (
                    ring * sides + side,
                    (ring + 1) * sides + side,
                    (ring + 1) * sides + next_side,
                    ring * sides + next_side,
                )
            )
    geometry(material, center, points, faces)


def deck(start, end, width, thickness, palette, decorate, lift):
    forward = (end - start).normalized()
    across = UP.cross(forward).normalized()
    normal = forward.cross(across)
    axes = (across, normal, forward)
    length = (end - start).length
    top = (start + end) * 0.5 + UP * lift
    surface, trim = palette
    box(
        top - normal * (thickness * 0.5),
        (width, thickness, length),
        surface,
        axes,
        bevel=min(0.065, thickness * 0.2),
    )
    if not decorate:
        return
    # Shallow relief and contraction joints follow the deck's actual slope.
    accent = "verdigris" if surface == "high stone" else "bronze"
    for side in (-1, 1):
        box(
            top + across * (width * 0.44 * side) + normal * 0.008,
            (0.12, 0.016, length * 0.94),
            accent,
            axes,
        )
    count = max(2, int(length / (0.82 if surface == "dock wood" else 1.65)))
    span = length * 0.83
    for index in range(count):
        at = (index + 0.5) * span / count - span * 0.5
        for side in (-1, 1):
            center = top + forward * at + across * (width * side * 0.18) + normal * 0.009
            tint = trim if (index + (side == 1)) % 4 != 0 else surface
            box(center, (width * 0.32, 0.018, span / count - 0.046), tint, axes, bevel=0.008)


def cliff_spur(start, end, width, thickness, index):
    """Hang basalt below isolated headlands, leaving the elevated crossings clear."""
    forward = (end - start).normalized()
    across = UP.cross(forward).normalized()
    top = start.lerp(end, 0.5) - forward.cross(across) * (thickness - 0.08)
    span = min((end - start).length * 0.34, width * 0.70)
    depth = 15.0 + index % 4 * 2.0
    points = []
    sides = 40
    profile = [
        (0.0, 1.0, 0.0),
        (-0.7, 1.03, 0.012),
        (-1.9, 1.07, 0.03),
        (-2.8, 1.02, 0.055),
        (-4.0, 1.13, 0.08),
        (-5.4, 1.02, 0.04),
        (-6.2, 1.00, 0.015),
        (-depth * 0.54, 0.97, -0.04),
        (-depth * 0.61, 0.88, -0.07),
        (-depth * 0.72, 0.74, -0.13),
        (-depth * 0.84, 0.49, -0.06),
        (-depth, 0.26, 0.03),
    ]
    for ring, (height, scale, shift) in enumerate(profile):
        for side in range(sides):
            angle = math.tau * side / sides
            scale_variation = 1.0 + 0.07 * math.sin(angle * 7 + index + ring * 0.34)
            point = top + UP * height + across * (width * (shift + scale * 0.39 * math.cos(angle)))
            points.append(point + forward * (span * scale * scale_variation * math.sin(angle)))
    for ring in range(len(profile) - 1):
        for side in range(sides):
            a = ring * sides + side
            b = ring * sides + (side + 1) % sides
            if ring in (1, 4) and (side // 5 + index) % 3 != 0:
                material = "basalt strata"
            elif ring >= len(profile) - 3:
                material = "wet basalt"
            else:
                material = "basalt"
            quad = [points[i] for i in (a, b, b + sides, a + sides)]
            geometry(material, top, quad, [(0, 1, 2, 3)])


def pave_headland(start, end, width, lift):
    top = start.lerp(end, 0.5) + UP * (lift + 0.01)
    forward = (end - start).normalized()
    across = UP.cross(forward).normalized()
    axes = (across, UP, forward)
    length = (end - start).length
    for side in (-1, 1):
        for fraction in (0.19, 0.31, 0.43):
            path = top + across * (side * fraction * width)
            box(path, (0.09, 0.018, length * 0.92), "slate", axes)
            for row in range(-3, 4):
                joint = path + forward * (row * length / 8)
                box(joint, (0.85, 0.018, 0.07), "slate", axes)


def cover(center, size):
    width, height, depth = size
    box(center, size, "slate")
    for side in (-1, 1):
        for y in (-0.42, 0.43):
            box(
                center + UP * (height * y) + SOUTH * (side * (depth * 0.5 - 0.01)),
                (width * 0.96, 0.16, 0.03),
                "bronze",
            )
        for col in (-0.28, 0.28):
            box(
                center + EAST * (col * width) + SOUTH * (side * depth * 0.5),
                (0.13, height * 0.69, 0.04),
                "high stone",
            )
        box(
            center + UP * (height * 0.19) + SOUTH * (side * depth * 0.5),
            (0.34, 0.13, 0.045),
            "verdigris",
        )


def basalt_outcrop(center, size, profile):
    """Export the same convex rock profile that Avian uses for collision."""
    mirror = -1 if center.x > 0 else 1
    rock = bmesh.new()
    for x, y, z in profile:
        rock.verts.new(center + Vector((x * size[0] * mirror, y * size[1], z * size[2] * mirror)))
    bmesh.ops.convex_hull(rock, input=list(rock.verts))
    bmesh.ops.recalc_face_normals(rock, faces=list(rock.faces))
    for face in rock.faces:
        points = [vertex.co for vertex in face.verts]
        if face.normal.y >= 0.65:
            material = "slate" if abs(face.normal.x) < 0.38 else "basalt strata"
        elif face.calc_center_median().y < -2.0:
            material = "wet basalt"
        else:
            material = "basalt"
        geometry(material, center, points, [tuple(range(len(points)))])
    rock.free()


def aqueduct_pier(center, size, rng):
    width, height, depth = size
    base = center - UP * (height * 0.5)
    box(center, size, "basalt")
    for row in range(7):
        level = (row + 0.5) * height / 7
        joints = [-0.49, -0.13, 0.25, 0.49] if row % 2 else [-0.49, -0.30, 0.07, 0.49]
        for face in (-1, 1):
            for column, (a, b) in enumerate(zip(joints, joints[1:])):
                material = "aqueduct trim" if (column + row) % 4 == 0 else "high stone"
                point = base + UP * level + EAST * (width * (a + b) * 0.5)
                point += SOUTH * (face * (depth * 0.5 - 0.012))
                box(point, ((b - a) * width - 0.055, height / 7 - 0.047, 0.038), material)
    top = base + UP * height
    box(top - UP * 0.05, (width, 0.16, depth), "aqueduct trim")
    # The ruined sides expose the bronze water trough.
    box(top + UP * 0.13, (width * 0.78, 0.14, depth * 0.43), "bronze")
    for side in (-1, 1):
        rise = rng.uniform(0.64, 1.33)
        foot = top + EAST * (width * side * 0.29)
        tip = foot + UP * rise
        beam(foot, tip, 0.37, depth * 0.73, "slate")
        box(tip, (0.48, 0.13, depth * 0.78), "aqueduct trim")
        box(tip + UP * 0.09, (0.20, 0.11, 0.22), "signal glass")


def aqueduct_screen(center, size):
    width, height, depth = size
    box(center, size, "basalt")
    for side in (-1, 1):
        wall = center + EAST * (side * (width * 0.5 - 0.012))
        for row in range(6):
            offset = UP * (height * ((row + 0.5) / 6 - 0.5))
            for column in range(3):
                z = (column - 1) * depth / 3
                material = "slate" if (row + column) % 3 == 0 else "high stone"
                box(
                    wall + offset + SOUTH * z,
                    (0.045, height / 6 - 0.045, depth / 3 - 0.055),
                    material,
                )
        box(wall + UP * (height * 0.44), (0.075, 0.12, depth * 0.98), "aqueduct trim")
    top = center + UP * (height * 0.5 - 0.09)
    for end in (-1, 1):
        box(top + SOUTH * (end * depth * 0.34), (width * 0.92, 0.18, depth * 0.24), "aqueduct trim")


def warehouse(center, size):
    width, height, depth = size
    base = center - UP * (height * 0.5)
    box(center - UP * 0.09, (width, height - 0.18, depth), "dock wood")
    for face in (-1, 1):
        wall = base + SOUTH * (face * (depth * 0.5 - 0.014))
        for board in range(12):
            y = height * (board + 0.5) / 12
            material = "red cedar" if board % 3 else "pale wood"
            box(wall + UP * y, (width * 0.97, height / 12 - 0.027, 0.051), material)
        for post in (-0.45, -0.25, 0.25, 0.45):
            box(
                wall + UP * (height * 0.5) + EAST * (post * width),
                (0.15, height * 0.93, 0.095),
                "dock wood",
            )
        for door in (-1, 1):
            middle = wall + EAST * (door * width * 0.12)
            box(middle + UP * (height * 0.39), (width * 0.21, height * 0.72, 0.078), "dock wood")
            beam(
                middle + UP * 0.19 - EAST * (width * door * 0.10),
                middle + UP * (height * 0.70) + EAST * (width * door * 0.10),
                0.089,
                0.092,
                "verdigris",
            )
            box(
                middle + UP * (height * 0.43) - EAST * (door * width * 0.07),
                (0.10, 0.17, 0.11),
                "bronze",
            )
        box(wall + UP * (height * 0.84), (width * 0.66, 0.09, 0.10), "bronze")
    for face in (-1, 1):
        wall = base + EAST * (face * (width * 0.5 - 0.013))
        for board in range(12):
            y = height * (board + 0.5) / 12
            material = "red cedar" if board % 3 else "pale wood"
            box(wall + UP * y, (0.05, height / 12 - 0.027, depth * 0.97), material)
        for post in (-0.43, 0.43):
            box(
                wall + UP * (height * 0.5) + SOUTH * (post * depth),
                (0.08, height * 0.93, 0.15),
                "dock wood",
            )
        shutter = wall + UP * (height * 0.67)
        box(shutter, (0.07, 0.64, depth * 0.48), "slate")
        for bar in (-0.18, 0.0, 0.18):
            box(shutter + SOUTH * (bar * depth), (0.10, 0.66, 0.073), "bronze")
    roof = base + UP * height
    box(roof - UP * 0.12, (width, 0.16, depth), "verdigris")
    for rib in range(1, 7):
        at = (rib / 7 - 0.5) * width
        box(roof - UP * 0.032 + EAST * at, (0.08, 0.064, depth * 0.96), "bronze")
    for side in (-1, 1):
        eave = roof - UP * 0.20 + SOUTH * (side * (depth * 0.5 - 0.035))
        box(eave, (width, 0.14, 0.07), "bronze")


def mooring_post(center, size):
    width, height, depth = size
    box(center - UP * 0.12, (width, height - 0.24, depth), "dock wood")
    for fraction in (-0.42, 0.02, 0.13, 0.37, 0.46):
        stripe = center + UP * (fraction * height)
        box(stripe, (width, 0.10, depth + 0.018), "bronze" if fraction > 0.3 else "pale wood")
    box(center + UP * (height * 0.44), (width * 0.65, height * 0.11, depth * 0.65), "signal glass")


def dock_piles(start, end, width, thickness):
    along = (end - start).normalized()
    across = UP.cross(along)
    span = (end - start).length
    for fraction in (0.10, 0.29, 0.50, 0.71, 0.90):
        across_deck = start + along * (fraction * span)
        for side in (-1, 1):
            top = across_deck + across * (side * (width * 0.5 - 0.55)) - UP * (thickness - 0.1)
            foot = top - UP * 2.8
            beam(foot, top, 0.55, 0.66, "dock wood")
            box(top - UP * 0.32, (0.66, 0.16, 0.76), "bronze")


def cargo_stack(center, size):
    width, height, depth = size
    box(center, size, "dock wood")
    for face in (-1, 1):
        front = center + SOUTH * (face * depth * 0.5)
        for level in (-0.31, 0.0, 0.31):
            box(front + UP * (height * level), (width * 0.95, height * 0.28, 0.035), "pale wood")
        for brace in (-0.37, 0.37):
            box(front + EAST * (width * brace), (0.10, height, 0.05), "bronze")
        box(front + UP * 0.08, (width * 0.22, 0.11, 0.065), "verdigris")


def bell_court(foot_a, foot_b):
    axis = (foot_b - foot_a).normalized()
    midpoint = (foot_a + foot_b) * 0.5
    span = (foot_b - foot_a).length * 0.5
    normal = axis.cross(UP).normalized()
    for side in (-1, 1):
        foot = midpoint + axis * span * side
        box(foot + UP * 0.14, (1.06, 0.28, 1.02), "bronze")
    rise = 2.75
    count = 17
    step = math.pi / count
    for i in range(count):
        a, b = i * step + 0.013, (i + 1) * step - 0.013
        points = []
        for side in (-1, 1):
            for angle, rad in ((a, 0.0), (b, 0.0), (b, 0.38), (a, 0.38)):
                points.append(
                    midpoint
                    + axis * (math.cos(angle) * (span + rad))
                    + UP * (math.sin(angle) * (rise + rad))
                    + normal * (0.41 * side)
                )
        geometry(
            "sandstone" if i % 4 == 0 else "high stone",
            midpoint,
            points,
            [
                (0, 1, 2, 3),
                (4, 7, 6, 5),
                (0, 4, 5, 1),
                (1, 5, 6, 2),
                (2, 6, 7, 3),
                (3, 7, 4, 0),
            ],
        )
    crown = midpoint + UP * rise
    bell = crown - UP * 1.32
    profile = [
        (0.0, 0.82),
        (0.0, 0.94),
        (0.12, 0.94),
        (0.2, 0.79),
        (0.5, 0.62),
        (1.0, 0.46),
        (1.18, 0.28),
        (1.24, 0.10),
        (1.18, 0.06),
        (1.08, 0.22),
        (0.55, 0.44),
        (0.15, 0.70),
        (0.0, 0.82),
    ]
    lathe(bell, profile, "bronze")
    lathe(bell, [(0.15, 0.88), (0.24, 0.82)], "verdigris")
    beam(bell + UP * 1.18, crown + UP * 0.22, 0.12, 0.12, "verdigris")
    compass_rose(Vector((midpoint.x, 0.085, midpoint.z)))


def court_buttress(center, size):
    width, height, depth = size
    box(center - UP * 0.06, (width, height - 0.12, depth), "causeway")
    for side in (-1, 1):
        face = center + EAST * (side * (width * 0.5 - 0.018))
        for row in range(5):
            y = height * ((row + 0.5) / 5 - 0.5)
            for stone in (-1, 0, 1):
                at = face + UP * y + SOUTH * (stone * depth / 3)
                material = "sandstone" if (row + stone) % 4 == 0 else "high stone"
                box(at, (0.055, height / 5 - 0.045, depth / 3 - 0.065), material)
        band = face + UP * (height * 0.29)
        box(band, (0.065, 0.10, depth * 0.90), "bronze")
    cap = center + UP * (height * 0.5 - 0.061)
    for span in (-0.32, 0.0, 0.32):
        stone = cap + SOUTH * (span * depth)
        box(stone, (width * (0.95 - abs(span) * 0.16), 0.12, depth * 0.29), "sandstone")


def dock_crane(center, size):
    top = center + UP * (size[1] * 0.5)
    direction = EAST if center.x > 0 else -EAST
    mast = top + UP * 3.2
    peak = mast + direction * 3.3
    beam(top, mast, 0.39, 0.39, "verdigris")
    beam(mast, peak, 0.35, 0.31, "dock wood")
    beam(top + UP * 1.55, mast + direction * 1.75, 0.17, 0.18, "bronze")
    beam(peak, peak - UP * 0.59, 0.045, 0.045, "bronze")
    box(peak - UP * 0.63, (0.24, 0.19, 0.23), "signal glass")


def compass_rose(center):
    lathe(center, [(0.004, 2.44), (0.004, 2.35)], "bronze")
    lathe(center, [(0.004, 1.59), (0.004, 1.53)], "verdigris")
    for direction in range(8):
        angle = direction * math.pi / 4
        forward = Vector((math.cos(angle), 0.0, math.sin(angle)))
        side = UP.cross(forward)
        tip = center + forward * (2.24 if direction % 2 == 0 else 1.42)
        geometry(
            "bronze" if direction % 2 == 0 else "slate",
            center,
            [
                center + side * 0.26,
                tip,
                center - side * 0.26,
                center - forward * 0.68,
            ],
            [(0, 3, 2, 1)],
        )


def caldera_pit(center, pit_radius, leash_radius, lantern_position):
    """Build the 26m open-sky stepped basalt caldera bowl for Tempest Eye."""
    # Stepped outer rim curb rings framing the open-sky caldera bowl.
    rim_rings = [
        (0.06, pit_radius - 0.55),
        (0.28, pit_radius - 0.15),
        (0.42, pit_radius + 0.35),
        (0.0, pit_radius + 0.70),
    ]
    lathe(center, rim_rings, "basalt", sides=48)
    lathe(center, [(0.02, leash_radius + 0.14), (0.02, leash_radius - 0.14)], "verdigris", sides=64)
    lathe(center, [(0.028, leash_radius + 0.05), (0.028, leash_radius - 0.05)], "bronze", sides=64)
    # Diegetic signal-glass storm lantern bollard at the pit entrance.
    spawn_lantern(lantern_position, tall=True)


def camp_amphitheater(center, leash_radius, lantern_position):
    """Inlaid bronze/verdigris leash ring and diegetic signal-glass respawn bollard."""
    lathe(
        center, [(0.018, leash_radius + 0.12), (0.018, leash_radius - 0.12)], "verdigris", sides=48
    )
    lathe(
        center, [(0.024, leash_radius + 0.045), (0.024, leash_radius - 0.045)], "bronze", sides=48
    )
    spawn_lantern(lantern_position, tall=False)


def spawn_lantern(base, *, tall=False):
    height = 2.6 if tall else 1.85
    box(base + UP * 0.16, (0.72, 0.32, 0.72), "slate")
    box(base + UP * (height * 0.5 + 0.16), (0.34, height, 0.34), "bronze")
    box(base + UP * (height + 0.24), (0.50, 0.12, 0.50), "verdigris")
    box(base + UP * (height + 0.52), (0.36, 0.44, 0.36), "signal glass")
    box(base + UP * (height + 0.80), (0.54, 0.10, 0.54), "bronze")


def wind_lift_vent(origin, radius):
    """Recessed bronze/verdigris storm turbine grate for a +4m vertical WindLift vent."""
    lathe(
        origin,
        [(0.04, radius + 0.25), (0.14, radius + 0.06), (0.02, radius - 0.18)],
        "bronze",
        sides=32,
    )
    lathe(origin, [(0.025, radius - 0.18), (0.025, radius * 0.42)], "verdigris", sides=32)
    lathe(origin, [(0.032, radius * 0.42), (0.032, 0.12)], "signal glass", sides=24)
    for spoke in range(6):
        angle = spoke * math.pi / 3
        axis = Vector((math.cos(angle), 0.0, math.sin(angle)))
        beam(
            origin + UP * 0.05 - axis * (radius * 0.85),
            origin + UP * 0.05 + axis * (radius * 0.85),
            0.12,
            0.06,
            "bronze",
        )


def build():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    rng = random.Random(18490)
    paths = {
        "High Road": ("high stone", "slate"),
        "Aqueduct side ramps": ("slate", "aqueduct trim"),
        "Stormway": ("causeway", "sandstone"),
        "Low Docks": ("dock wood", "pale wood"),
        "Mooring yards": ("dock wood", "pale wood"),
        "Tempest Eye sunken caldera (26m diameter, y=-2m) and approaches.": (
            "wet basalt",
            "basalt strata",
        ),
        "Symmetric Overlook Balconies (y=+4m) and WindLift launch pads.": ("high stone", "slate"),
        "Upper jungle coves: Gale Wisp Choir (y=+2m) and Basalt Crags (y=+3m).": (
            "high stone",
            "basalt strata",
        ),
        "Lower jungle coves: Reef Brute & Barnacle Skitterers (y=-2m) and WindLift ridges (y=+2m).": (
            "wet basalt",
            "slate",
        ),
        "Deep headland coves: Ironclad Hermit (y=0m).": ("causeway", "slate"),
        "Contested center crossing coves: Slipstream Striders (y=+1m).": ("causeway", "sandstone"),
    }
    # Order overlapping surfaces at junctions to keep coplanar faces from flickering.
    lifts = {
        "High Road": 0.017,
        "Aqueduct side ramps": 0.033,
        "Stormway": 0.053,
        "Low Docks": 0.002,
        "Mooring yards": 0.056,
        "Tempest Eye sunken caldera (26m diameter, y=-2m) and approaches.": 0.006,
        "Symmetric Overlook Balconies (y=+4m) and WindLift launch pads.": 0.024,
        "Upper jungle coves: Gale Wisp Choir (y=+2m) and Basalt Crags (y=+3m).": 0.014,
        "Lower jungle coves: Reef Brute & Barnacle Skitterers (y=-2m) and WindLift ridges (y=+2m).": 0.008,
        "Deep headland coves: Ironclad Hermit (y=0m).": 0.012,
        "Contested center crossing coves: Slipstream Striders (y=+1m).": 0.015,
    }
    label = ""
    count = 0
    for line in section("surfaces", "cover").splitlines():
        if "//" in line:
            label = line.split("//", 1)[1].strip()
            count = 0
        match = re.search(
            r"start: (\([^)]+\)), end: (\([^)]+\)), width: ([\d.]+), thickness: ([\d.]+)", line
        )
        if match:
            a, b, width, thickness = match.groups()
            start, end = Vector(ast.literal_eval(a)), Vector(ast.literal_eval(b))
            style = paths.get(label, ("basalt", "slate"))
            decorate = label in paths and count < (8 if label == "Aqueduct side ramps" else 12)
            lift = lifts.get(label, 0.0)
            if label in paths and not decorate:
                lift += 0.022
            if label.startswith("Twin headlands"):
                lift = 0.102
                pave_headland(start, end, float(width), lift)
                compass_rose(start.lerp(end, 0.72) + UP * (lift + 0.01))
            deck(start, end, float(width), float(thickness), style, decorate, lift)
            if label == "Mooring yards":
                dock_piles(start, end, float(width), float(thickness))
            outer_lane_cliff = label in {"High Road", "Low Docks"} and count in {1, 2, 3, 8, 9, 10}
            side_ramp_cliff = label == "Aqueduct side ramps" and count in {1, 2, 3, 4}
            if label.startswith("Twin headlands") or outer_lane_cliff:
                # Longer islands need several rock buttresses beneath the deck.
                for bay, (lo, hi) in enumerate(((0.02, 0.35), (0.31, 0.69), (0.65, 0.98))):
                    cliff_spur(
                        start.lerp(end, lo),
                        start.lerp(end, hi),
                        float(width),
                        float(thickness),
                        count + bay,
                    )
            elif side_ramp_cliff:
                cliff_spur(start, end, float(width), float(thickness), count)
            count += 1

    cover_pattern = r"center: (\([^)]+\)), size: (\([^)]+\))"
    cover_label = ""
    bell_pedestals = []
    crane_posts = []
    for line in section("cover", "pushables").splitlines():
        if "//" in line:
            cover_label = line.split("//", 1)[1].strip()
        match = re.search(cover_pattern, line)
        if not match:
            continue
        center = Vector(ast.literal_eval(match.group(1)))
        size = ast.literal_eval(match.group(2))
        if cover_label == "Aqueduct piers":
            aqueduct_pier(center, size, rng)
        elif cover_label == "Dock warehouses":
            warehouse(center, size)
        elif cover_label == "Mooring posts":
            mooring_post(center, size)
            if len(crane_posts) < 2:
                crane_posts.append((center, size))
        elif cover_label == "Cargo stacks":
            cargo_stack(center, size)
        elif cover_label == "Aqueduct screens":
            aqueduct_screen(center, size)
        elif cover_label.startswith("Ruined Stormway buttresses") or cover_label.startswith(
            "The alcoves"
        ):
            court_buttress(center, size)
        else:
            cover(center, size)
            if cover_label == "Bell court pedestals":
                bell_pedestals.append((center, size))
    if len(bell_pedestals) == 2:
        bell_court(*(center + UP * (size[1] * 0.5) for center, size in bell_pedestals))
    for center, size in crane_posts:
        dock_crane(center, size)

    # Generate Tempest Eye caldera, camp amphitheater rings/lanterns, and WindLift vents.
    if "    wind_lifts: [" in SOURCE:
        lift_pattern = r"origin: (\([^)]+\)),\s*landing: \([^)]+\),\s*radius: ([\d.]+)"
        for origin_str, radius_str in re.findall(lift_pattern, section("wind_lifts", "camps")):
            wind_lift_vent(Vector(ast.literal_eval(origin_str)), float(radius_str))
    if "    camps: [" in SOURCE:
        camp_block = section("camps", "bushes")
        camp_pattern = re.compile(
            r'name:\s*"([^"]+)",\s*position:\s*(\([^)]+\)),\s*pit_radius:\s*([\d.]+),\s*'
            r"leash_radius:\s*([\d.]+),\s*lantern_position:\s*(\([^)]+\))",
            re.DOTALL,
        )
        for name, pos_str, pit_r, leash_r, lantern_str in camp_pattern.findall(camp_block):
            pos = Vector(ast.literal_eval(pos_str))
            lantern = Vector(ast.literal_eval(lantern_str))
            if name == "Tempest Eye":
                caldera_pit(pos, float(pit_r), float(leash_r), lantern)
            else:
                camp_amphitheater(pos, float(leash_r), lantern)

    outcrops = SOURCE.split("    outcrops:", 1)[1].split("    lanes:", 1)[0]
    profile_rows = re.search(r"profile:\s*(\[[^\]]+\])", outcrops)[1]
    profile = ast.literal_eval(profile_rows)
    for center, size in re.findall(cover_pattern, outcrops):
        basalt_outcrop(Vector(ast.literal_eval(center)), ast.literal_eval(size), profile)

    materials = {}
    for name, (color, metal, roughness) in PALETTE.items():
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        material.diffuse_color = (*color, 1.0)
        shader = material.node_tree.nodes.get("Principled BSDF")
        shader.inputs["Base Color"].default_value = (*color, 1)
        shader.inputs["Metallic"].default_value = metal
        shader.inputs["Roughness"].default_value = roughness
        if name == "signal glass":
            shader.inputs["Emission Color"].default_value = (*color, 1)
            shader.inputs["Emission Strength"].default_value = 2.3
        materials[name] = material
    for (x, z, title), (vertices, faces) in sorted(batches.items()):
        name = f"{title} {x:+d} {z:+d}"
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(vertices, [], faces)
        mesh.update()
        mesh.materials.append(materials[title])
        bpy.context.scene.collection.objects.link(bpy.data.objects.new(name, mesh))
    bpy.context.scene.name = "Gale Reach"
    bpy.ops.export_scene.gltf(
        filepath=str(HERE / "gale_reach.glb"),
        export_format="GLB",
        export_cameras=False,
        export_lights=False,
    )


if __name__ == "__main__":
    build()
