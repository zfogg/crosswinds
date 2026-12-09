import bevy_pbr::render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex};
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_world};
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::view_transformations::position_world_to_clip;

struct SeaLook {
    crossing_start: vec4<f32>,
    crossing_end: vec4<f32>,
    anchor: vec4<f32>,
    look: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> sea_look: SeaLook;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var wave_field: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var floor_height: texture_2d<f32>;

fn floor_at(p: vec2<f32>) -> f32 {
    if sea_look.look.x > 0.5 {
        return select(10000.0, 0.0, length(p) <= sea_look.crossing_start.w);
    }
    let size = textureDimensions(floor_height);
    let index = vec2<i32>(floor(p + vec2<f32>(size) * 0.5));
    if any(index < vec2<i32>(0)) || any(index >= vec2<i32>(size)) {
        return 10000.0;
    }
    return textureLoad(floor_height, index, 0).x;
}

fn wave_at(p: vec2<f32>) -> vec4<f32> {
    let resolution = vec2<i32>(textureDimensions(wave_field));
    let texel = fract(p / 128.0) * vec2<f32>(resolution);
    let cell = vec2<i32>(floor(texel));
    let blend = fract(texel);
    let mask = resolution - vec2<i32>(1);
    let a = textureLoad(wave_field, cell & mask, 0, 0);
    let b = textureLoad(wave_field, (cell + vec2<i32>(1, 0)) & mask, 0, 0);
    let c = textureLoad(wave_field, (cell + vec2<i32>(0, 1)) & mask, 0, 0);
    let d = textureLoad(wave_field, (cell + vec2<i32>(1)) & mask, 0, 0);
    return mix(mix(a, b, blend.x), mix(c, d, blend.x), blend.y);
}

// A surge travels along the crossing, then spills outward on either side.
fn crossing_at(p: vec2<f32>) -> vec3<f32> {
    if sea_look.look.y <= 0.001 {
        return vec3(0.0);
    }
    let start = sea_look.crossing_start.xz;
    let direction = sea_look.crossing_end.xz - start;
    let u = dot(p - start, direction) / dot(direction, direction);
    let bank = distance(p, start + direction * clamp(u, 0.0, 1.0));
    let tide = sea_look.look.y;
    let age = sea_look.look.z;
    let front = smoothstep(-0.14, 0.03, age * 0.72 - u);
    let edge = 1.0 - smoothstep(17.0, 42.0, bank);
    let anchor_distance = distance(p, sea_look.anchor.xz);
    let anchor_wake = (1.0 - smoothstep(8.0, 38.0, anchor_distance)) * 0.82;
    let current = tide * max(front * edge, anchor_wake);
    let pulse = sin(bank * 0.35 - globals.time * 4.0 + u * 9.0);
    let ring = sin(anchor_distance * 0.62 - globals.time * 4.5);
    return vec3(current, mix(pulse, ring, anchor_wake), bank);
}

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let raw = decompress_vertex(input, input.instance_index);
    let world_from_local = get_world_from_local(input.instance_index);
    var world = mesh_position_local_to_world(world_from_local, vec4(raw.position, 1.0));
    let distance_to_eye = distance(view.world_position.xz, world.xz);
    if distance_to_eye < 115.0 {
        let detail = 1.0 - smoothstep(60.0, 115.0, distance_to_eye);
        let wave = wave_at(world.xz);
        let surge = crossing_at(world.xz);
        let rise = wave.x * mix(0.83, 0.45, sea_look.look.x) + surge.x * surge.y * 0.74;
        world.y += detail * clamp(rise, -1.55, 1.34);
        world.y = min(world.y, floor_at(world.xz) - 0.08);
    }
    var out: VertexOutput;
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.world_normal = vec3(0.0, 1.0, 0.0);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = input.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var sea = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xz;
    let time = globals.time;
    let pixel_span = length(fwidth(p));
    // A triangle can still straddle the mask between its displaced vertices.
    if in.world_position.y >= floor_at(p) - 0.04 {
        discard;
    }
    let far = smoothstep(2.0, 12.0, pixel_span);
    let arena = sea_look.look.x;
    let toward_eye = normalize(view.world_position - in.world_position.xyz);
    let reflection = pow(1.0 - clamp(toward_eye.y, 0.0, 1.0), 3.0);
    let deep = mix(vec3(0.026, 0.095, 0.161), vec3(0.022, 0.24, 0.23), arena);
    let glint = pow(max(0.0, dot(normalize(toward_eye.xz + vec2(0.0001)), vec2(0.79, 0.61))), 6.0);
    let storm_sky = mix(vec3(0.16, 0.24, 0.39), vec3(0.37, 0.21, 0.17), glint);
    let broad = sin(dot(p, vec2(0.029, 0.046)) - time * 0.25);
    let horizon = mix(deep * (1.02 + 0.10 * broad), storm_sky, reflection * 0.49);
    var color = horizon;
    var roughness = 0.68;
    if far < 1.0 {
        let wave = wave_at(p);
        let surge = crossing_at(p);
        let detail = 1.0 - far;
        let small = wave_at(p * 2.31 + vec2(time * 0.12, -time * 0.07));
        let fine = wave_at(p * 5.17 + vec2(-time * 0.09, time * 0.11));
        let small_filter = 1.0 - smoothstep(0.15, 0.85, pixel_span);
        let fine_filter = 1.0 - smoothstep(0.04, 0.32, pixel_span);
        let slope = (wave.zw * 0.70 + small.zw * 0.20 * small_filter
            + fine.zw * 0.09 * fine_filter) * mix(1.0, 0.70, arena);
        sea.N = normalize(vec3(-slope.x * detail, 1.0, -slope.y * detail));
        let streak = sin(dot(p, vec2(1.13, 0.27)) + time * 0.92 + wave.x * 2.0)
            * sin(dot(p, vec2(-0.38, 0.78)) - time * 0.51);
        let crest = smoothstep(1.15, 1.75, wave.x + streak * 0.18) * (0.12 + 0.22 * max(0.0, streak));
        let wall_distance = abs(length(p) - sea_look.crossing_start.w);
        let wash = arena * (1.0 - smoothstep(0.4, 4.4, wall_distance))
            * smoothstep(-0.45, 0.90, sin(wall_distance * 1.9 - time * 1.7) + streak * 0.68);
        let surge_foam = surge.x * smoothstep(0.38, 0.92, surge.y + streak * 0.48);
        let foam = clamp(crest * mix(1.0, 0.53, arena) + wash * 0.8 + surge_foam, 0.0, 0.92);
        let flare = mix(vec3(0.08, 0.72, 0.53), vec3(1.0, 0.32, 0.08), sea_look.look.w);
        let foam_tint = mix(vec3(0.68, 0.84, 0.91), flare, surge.x);
        let surface = mix(deep * (1.05 + 0.38 * wave.x), storm_sky, reflection * 0.45);
        color = mix(horizon, mix(surface + flare * surge.x * 0.18, foam_tint, foam), detail);
        sea.material.emissive += vec4(flare * surge_foam * detail * 0.33, 0.0);
        roughness = mix(roughness, mix(0.32, 0.70, foam), detail);
    }
    sea.material.base_color = vec4(color, 1.0);
    sea.material.perceptual_roughness = roughness;
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(sea, apply_pbr_lighting(sea));
    return out;
}
