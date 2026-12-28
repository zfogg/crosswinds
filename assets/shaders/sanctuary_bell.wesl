import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: f32;

fn line(value: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(width, width + max(fwidth(value), 0.010), abs(value));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let time = globals.time;
    let hostile = style >= 1.5;
    let radius = in.uv.x;
    let angle = in.uv.y * 6.2831853;
    let outer = line(radius - 0.96, 0.014);
    let inner = line(radius - 0.72, 0.008);
    let chime_wave = line(fract(radius - time * 0.42) - 0.5, 0.018) * (1.0 - radius);
    let petals = pow(0.5 + 0.5 * cos(angle * 12.0 + time * 0.9), 8.0);
    let spokes = pow(0.5 + 0.5 * cos(angle * 6.0 - radius * 6.0 + time * 1.1), 10.0);
    let band = smoothstep(0.12, 0.38, radius) * (1.0 - smoothstep(0.84, 0.96, radius));
    let detail = outer + inner * (0.45 + 0.55 * petals) + band * (0.35 * spokes + 0.45 * chime_wave);

    var base_color = vec3<f32>(0.10, 0.48, 0.52);
    var accent_color = vec3<f32>(1.45, 1.12, 0.42);
    if hostile {
        base_color = vec3<f32>(0.52, 0.12, 0.20);
        accent_color = vec3<f32>(1.65, 0.52, 0.24);
    }
    let color = base_color + accent_color * detail;
    let alpha = clamp(0.11 + 0.38 * detail, 0.0, 0.68) * (1.0 - smoothstep(0.975, 1.0, radius));
    let result = vec4<f32>(color, alpha);
    @if(TONEMAP_IN_SHADER) {
        return tone_mapping(result, view.color_grading);
    } @else {
        return result;
    }
}
