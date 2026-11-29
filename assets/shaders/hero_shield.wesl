import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let direction = normalize(view.world_position - in.world_position.xyz);
    let edge = pow(clamp(1.0 - abs(dot(normalize(in.world_normal), direction)), 0.0, 1.0), 2.6);
    let u = in.uv.x * 6.2831853;
    let v = in.uv.y;
    let field = sin(u * 9.0 + v * 11.0) * sin(u * 9.0 - v * 11.0);
    let wire = 1.0 - smoothstep(0.018, 0.12, abs(field));
    let sweep = pow(0.5 + 0.5 * sin(v * 14.0 - globals.time * 5.0), 9.0);
    let band = 1.0 - smoothstep(0.01, 0.045, abs(v - 0.56));
    let light = 0.43 * edge + 0.42 * wire * sweep + 0.36 * band;
    let opacity = min(0.81, 0.035 + edge * 0.64 + wire * 0.07 + sweep * 0.08 + band * 0.16);
    let color = vec4<f32>(tint.rgb * (0.65 + 2.1 * light), opacity);
    @if(TONEMAP_IN_SHADER) {
    return tone_mapping(color, view.color_grading);
    } @else {
    return color;
    }
}
