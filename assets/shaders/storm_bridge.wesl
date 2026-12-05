import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

struct Bridge {
    start_width: vec4<f32>,
    axis_length: vec4<f32>,
    status: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> bridge: Bridge;

fn line(distance: f32, half_width: f32) -> f32 {
    let feather = max(fwidth(distance), 0.007);
    return 1.0 - smoothstep(half_width, half_width + feather, abs(distance));
}

fn filament(along: f32, across: f32, time: f32) -> f32 {
    let bend = 0.17 * sin(along * 5.4 - time * 11.0)
        + 0.13 * sin(along * 12.3 + time * 8.0);
    let forks = 0.45 + 0.55 * sin(along * 3.0 - time * 9.0);
    return line(across - bend, 0.022)
        + 0.38 * forks * line(across - bend * 2.1 - 0.24, 0.018);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let axis = bridge.axis_length.xyz;
    let orientation = vec3<f32>(-axis.z, 0.0, axis.x);
    let offset = in.world_position.xyz - bridge.start_width.xyz;
    let along = dot(offset, axis);
    let across = dot(offset, orientation);
    let width = bridge.start_width.w;
    let length = bridge.axis_length.w;
    let near_end = min(along, length - along);
    let time = globals.time;
    let top = smoothstep(0.25, 0.85, in.world_normal.y);

    let edge = line(abs(across) - width * 0.44, 0.066);
    let seam = line((fract(along / 1.45 + 0.5) - 0.5) * 1.45, 0.018);
    let spine = line(across, 0.025);
    let panel = step(0.48, fract(along / 1.45)) * 0.024;
    let gate = (1.0 - smoothstep(0.0, 5.0, near_end))
        * (0.55 + 0.45 * sin(time * 4.4));
    let front = fract((near_end - time * 7.0) / 10.0);
    let surge = pow(1.0 - front, 6.0);
    let arc = filament(along, across, time) * (0.14 + surge * 0.9);
    let outer_arc = filament(along + 4.2, abs(across) - width * 0.33, time + 0.31)
        * (0.12 + surge * 0.9);
    let safe = vec3<f32>(0.10, 0.84, 1.0);
    let warning = vec3<f32>(1.0, 0.40, 0.10);
    let flash = 0.35 + 0.65 * pow(0.5 + 0.5 * sin(time * 12.0), 3.0);
    let warning_mix = max(bridge.status.x, bridge.status.y);
    let ion = mix(safe, warning, warning_mix);

    let deck = vec3<f32>(0.024, 0.085, 0.115) + panel * ion;
    let lines = edge * (0.74 + surge * 1.30) + 0.46 * seam + 0.28 * spine;
    let light = top * (lines + arc + outer_arc + gate * 0.28);
    let side = (1.0 - top) * (0.16 + gate * 0.32 + surge * 0.38);
    let signal = mix(1.0, 0.52 + 0.65 * flash, bridge.status.x);
    let lit = deck * mix(0.73, 1.0, top) + ion * (light + side) * signal;
    let depth = distance(view.world_position, in.world_position.xyz);
    let fog = clamp((depth - 34.0) / 83.0, 0.0, 1.0);
    let color = vec4<f32>(mix(lit, vec3<f32>(0.0196, 0.0509, 0.0783), fog), 1.0);
    @if(TONEMAP_IN_SHADER) {
    return tone_mapping(color, view.color_grading);
    } @else {
    return color;
    }
}
