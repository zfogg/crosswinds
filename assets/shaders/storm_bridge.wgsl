// Gale Reach's bridge pulse: a small, reusable WGSL starting point for the client effect pass.
struct VertexOutput { @builtin(position) clip_position: vec4<f32>, @location(0) world_position: vec3<f32> };
@group(2) @binding(0) var<uniform> time: f32;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let wave = 0.5 + 0.5 * sin(time * 4.0 + in.world_position.x * 2.2);
    let storm = vec3<f32>(0.12, 0.55, 0.95) * (0.35 + wave * 0.65);
    return vec4<f32>(storm, 0.82);
}

