import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> progress: f32;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let centered = in.uv * 2.0 - vec2<f32>(1.0, 1.0);
    let r = length(centered);
    let angle = atan2(centered.y, centered.x);
    let wave = 1.0 - smoothstep(0.02, 0.14, abs(r - (0.22 + progress * 0.72)));
    let inner = 1.0 - smoothstep(0.0, 0.42, r);
    let rays = pow(0.5 + 0.5 * cos(angle * 8.0 + globals.time * 6.0), 6.0);
    let fade = 1.0 - smoothstep(0.35, 1.0, progress);
    let intensity = clamp((wave * 1.15 + inner * 0.45 * (1.0 - progress) + rays * wave * 0.55) * fade, 0.0, 1.0);
    let color = mix(vec3<f32>(1.0, 0.52, 0.14), vec3<f32>(1.8, 1.35, 0.45), wave + rays * 0.35);
    let result = vec4<f32>(color, intensity * 0.88);
    @if(TONEMAP_IN_SHADER) {
        return tone_mapping(result, view.color_grading);
    } @else {
        return result;
    }
}
