import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> progress: f32;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let centered = in.uv * 2.0 - vec2<f32>(1.0, 1.0);
    let r = length(centered);
    let angle = atan2(centered.y, centered.x);

    // Thick, high-contrast molten shockwave ring + bright impact core
    let ring_pos = 0.18 + progress * 0.74;
    let wave = 1.0 - smoothstep(0.02, 0.20, abs(r - ring_pos));
    let inner_wave = 1.0 - smoothstep(0.01, 0.12, abs(r - ring_pos * 0.62));
    let core = (1.0 - smoothstep(0.0, 0.46, r)) * (1.0 - smoothstep(0.0, 0.75, progress));
    let rays = pow(0.5 + 0.5 * cos(angle * 10.0 + globals.time * 8.0), 4.0);

    // Flashing red-yellow ember sparkles orbiting & bursting outward
    let spark_a = pow(0.5 + 0.5 * sin(angle * 23.0 + r * 38.0 - globals.time * 22.0), 14.0);
    let spark_b = pow(0.5 + 0.5 * cos(angle * 17.0 - r * 29.0 + globals.time * 28.0), 14.0);
    let spark_mask = (1.0 - smoothstep(0.15, 0.96, r)) * (spark_a + spark_b);
    let spark_flash = 0.5 + 0.5 * sin(globals.time * 36.0 + angle * 5.0);
    let ember_color = mix(vec3<f32>(2.4, 0.22, 0.04), vec3<f32>(2.8, 2.25, 0.18), spark_flash);

    let fade = 1.0 - smoothstep(0.55, 1.0, progress);
    let base_intensity = clamp((wave * 1.35 + inner_wave * 0.85 + core * 0.95 + rays * wave * 0.65) * fade, 0.0, 1.0);
    let wave_color = mix(vec3<f32>(2.1, 0.35, 0.06), vec3<f32>(2.6, 1.75, 0.28), wave + rays * 0.4);
    let color = wave_color * base_intensity + ember_color * spark_mask * fade * 1.4;
    let alpha = clamp((base_intensity * 0.98 + spark_mask * fade * 0.95), 0.0, 1.0);

    let result = vec4<f32>(color, alpha);
    @if(TONEMAP_IN_SHADER) {
        return tone_mapping(result, view.color_grading);
    } @else {
        return result;
    }
}
