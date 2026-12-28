import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> storm: f32;

fn line(distance: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(width, width + max(fwidth(distance), 0.012), abs(distance));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let radius = in.uv.x;
    let angle = in.uv.y * 6.2831853;
    let time = globals.time;
    let p = in.world_position.xz;
    let feather = 1.0 - smoothstep(0.96, 1.0, radius);
    let rim = line(radius - 0.935, 0.014);
    var tint = vec3<f32>(0.025, 0.43, 0.80);
    var light = vec3<f32>(0.16, 1.11, 1.48);
    var pattern = 0.0;
    if storm > 1.5 {
        // Vesper's Dampening Squall: muted twilight bronze-violet anti-heal silence mist.
        tint = vec3<f32>(0.24, 0.14, 0.34);
        light = vec3<f32>(1.18, 0.86, 0.42);
        let ripples = sin(radius * 18.0 - time * 3.6);
        let rings = 1.0 - smoothstep(0.05, 0.28, abs(ripples));
        let hush = 0.5 + 0.5 * cos(angle * 6.0 - time * 1.4 + radius * 4.0);
        pattern = rings * (0.28 + 0.52 * hush) * smoothstep(0.10, 0.35, radius);
    } else if storm > 0.5 {
        tint = vec3<f32>(0.28, 0.10, 0.60);
        light = vec3<f32>(1.30, 0.45, 2.10);
        let twist = sin(radius * 13.0 - time * 5.0) * 0.68
            + sin(radius * 29.0 - time * 11.0) * 0.22;
        let arcs = 1.0 - smoothstep(0.02, 0.22, abs(sin(angle * 3.0 + twist + time * 1.8)));
        let surge = pow(0.5 + 0.5 * sin(time * 12.57 - radius * 3.0), 6.0);
        pattern = arcs * smoothstep(0.14, 0.38, radius) * (0.34 + 0.66 * surge);
    } else {
        let drift = dot(p, vec2<f32>(1.8, -2.2)) + time * 2.0;
        let branches = sin(dot(p, vec2<f32>(4.9, 3.1)) + 0.65 * sin(drift));
        let ice = 1.0 - smoothstep(0.03, 0.20, abs(branches));
        let sweep = pow(0.5 + 0.5 * sin(drift), 3.0);
        pattern = ice * (0.18 + 0.48 * sweep);
    }
    let haze = clamp((distance(view.world_position, in.world_position.xyz) - 34.0) / 83.0, 0.0, 1.0);
    let amount = (0.31 + 0.44 * rim + 0.22 * pattern) * feather * (1.0 - haze);
    let glow = tint + light * (0.50 * rim + 0.58 * pattern);
    let color = vec4<f32>(glow, amount);
    @if(TONEMAP_IN_SHADER) {
    return tone_mapping(color, view.color_grading);
    } @else {
    return color;
    }
}
