import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sigil: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = (in.uv - vec2<f32>(0.5)) * 2.0;
    let radius = length(p);
    let angle = atan2(p.y, p.x);
    let fade = 1.0 - smoothstep(0.92, 1.0, radius);
    let rim = 1.0 - smoothstep(0.015, 0.045, abs(radius - 0.84));
    let inner = 1.0 - smoothstep(0.012, 0.04, abs(radius - 0.58));
    let turn = globals.time * (0.8 + sigil.w * 0.5);
    let rays = pow(max(0.0, cos(angle * (6.0 + sigil.w * 2.0) + turn)), 8.0);
    let wave = 0.5 + 0.5 * sin(radius * 19.0 - globals.time * 5.0);
    let pattern = rim + inner * 0.45 + rays * smoothstep(0.25, 0.65, radius) * 0.65;
    let alpha = clamp((pattern * 0.53 + wave * 0.06) * fade * sigil.z, 0.0, 0.8);
    var tint = vec3<f32>(1.5, 0.46, 0.12);
    if sigil.w > 1.5 {
        tint = vec3<f32>(0.86, 0.38, 1.8);
    } else if sigil.w > 0.5 {
        tint = vec3<f32>(0.36, 1.5, 0.64);
    }
    let color = vec4<f32>(tint * (0.55 + pattern * 0.6), alpha);
    @if(TONEMAP_IN_SHADER) {
        return tone_mapping(color, view.color_grading);
    } @else {
        return color;
    }
}
