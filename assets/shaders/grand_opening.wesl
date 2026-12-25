import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: f32;

fn line(value: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(width, width + max(fwidth(value), 0.008), abs(value));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let time = globals.time;
    let hostile = style >= 2.0;
    var color: vec3<f32>;
    var alpha: f32;
    if style == 1.0 || style >= 3.0 {
        let turn = in.uv.x;
        let height = in.uv.y;
        let ribbons = pow(0.5 + 0.5 * cos(turn * 75.398 + height * 5.0 - time * 2.1), 8.0);
        let edge = line(height - 0.05, 0.025) + 0.6 * line(height - 0.93, 0.02);
        let feather = smoothstep(0.0, 0.08, height) * (1.0 - smoothstep(0.65, 1.0, height));
        color = mix(vec3<f32>(0.10, 0.82, 0.63), vec3<f32>(1.7, 1.25, 0.46), clamp(ribbons * 0.7 + edge * 0.35, 0.0, 1.0));
        if hostile {
            color = mix(vec3<f32>(0.95, 0.06, 0.08), vec3<f32>(1.9, 0.36, 0.14), clamp(ribbons * 0.7 + edge * 0.35, 0.0, 1.0));
        }
        alpha = clamp(0.08 * feather + 0.24 * ribbons * feather + 0.38 * edge, 0.0, 0.65);
    } else {
        let radius = in.uv.x;
        let angle = in.uv.y * 6.2831853;
        let outer = line(radius - 0.965, 0.012);
        let inner = line(radius - 0.83, 0.006);
        let dashes = pow(0.5 + 0.5 * cos(angle * 16.0 - time * 0.65), 8.0);
        let spokes = pow(0.5 + 0.5 * cos(angle * 8.0 + sin(radius * 7.0 - time) * 0.35), 12.0);
        let swirl = pow(0.5 + 0.5 * cos(angle * 3.0 + radius * 10.0 - time * 0.8), 9.0);
        let pattern = smoothstep(0.16, 0.45, radius) * (1.0 - smoothstep(0.82, 0.96, radius));
        let detail = pattern * (0.35 * spokes + 0.35 * swirl) + outer + inner * dashes;
        color = vec3<f32>(0.10, 0.65, 0.48) + vec3<f32>(0.9, 0.85, 0.30) * detail;
        if hostile {
            color = vec3<f32>(0.82, 0.055, 0.075) + vec3<f32>(1.05, 0.23, 0.11) * detail;
        }
        alpha = clamp(0.075 + 0.34 * detail, 0.0, 0.60) * (1.0 - smoothstep(0.985, 1.0, radius));
    }
    let result = vec4<f32>(color, alpha);
    @if(TONEMAP_IN_SHADER) {
        return tone_mapping(result, view.color_grading);
    } @else {
        return result;
    }
}
