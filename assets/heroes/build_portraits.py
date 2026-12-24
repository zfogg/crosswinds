"""Render hero-select portraits from the shipped hero models with Blender."""

import argparse
from pathlib import Path

import bpy
from mathutils import Vector


HERE = Path(__file__).resolve().parent


def point_at(obj, target):
    obj.rotation_euler = (Vector(target) - obj.location).to_track_quat("-Z", "Y").to_euler()


def light(name, location, color, power, size):
    data = bpy.data.lights.new(name, "AREA")
    data.color, data.energy, data.size = color, power, size
    obj = bpy.data.objects.new(name, data)
    bpy.context.collection.objects.link(obj)
    obj.location = location
    point_at(obj, (0, 0, 0.6))


def render(hero):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(HERE / f"{hero}.glb"))
    scene = bpy.context.scene
    scene.world = bpy.data.worlds.new("Coastal light")
    scene.world.use_nodes = True
    ambient = scene.world.node_tree.nodes.get("Background")
    ambient.inputs["Color"].default_value = (0.31, 0.43, 0.67, 1)
    ambient.inputs["Strength"].default_value = 0.45
    light("Sunset", (-3, 4, 5), (1.0, 0.72, 0.53), 460, 4)
    light("Sky", (3, 2, 2.5), (0.57, 0.78, 1.0), 210, 3)
    light("Sea", (-1, -3, 3.5), (0.81, 0.62, 1.0), 310, 3)
    lens = bpy.data.cameras.new("Portrait")
    lens.type, lens.ortho_scale = "ORTHO", 1.55
    camera = bpy.data.objects.new("Portrait", lens)
    bpy.context.collection.objects.link(camera)
    camera.location = (1.4, 6, 1.57)
    point_at(camera, (0, 0, 0.58))
    scene.camera = camera
    scene.render.engine = "BLENDER_EEVEE"
    scene.render.resolution_x = 360
    scene.render.resolution_y = 256
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.filepath = str(HERE / f"{hero}-portrait.png")
    bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Render Crosswinds hero portraits.")
    parser.add_argument("--hero", choices=("brann", "sable", "ione", "pip"))
    args = parser.parse_args()
    for hero in (args.hero,) if args.hero else ("brann", "sable", "ione", "pip"):
        render(hero)
