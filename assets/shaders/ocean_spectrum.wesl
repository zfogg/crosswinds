@group(0) @binding(0) var spectrum: texture_2d_array<f32>;
@group(0) @binding(1) var evolving: texture_storage_2d_array<rgba32float, write>;
@group(0) @binding(2) var<uniform> clock: vec4<f32>;

fn complex_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

@compute @workgroup_size(8, 8, 1)
fn evolve(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(spectrum);
    let bin = vec2<i32>(id.xy);
    let signed = select(bin, bin - vec2<i32>(size), id.xy > size / 2u);
    let k = vec2<f32>(signed) * (6.283185307 / clock.y);
    let phase = sqrt(9.81 * length(k)) * clock.x;
    let rotation = vec2(cos(phase), -sin(phase));
    let mirror = vec2<i32>((size - id.xy) % size);
    let h = complex_mul(textureLoad(spectrum, bin, 0, 0).xy, rotation)
        + complex_mul(textureLoad(spectrum, mirror, 0, 0).xy, rotation) * vec2(1.0, -1.0);
    // Pack dH/dX and dH/dZ as the real and imaginary channels of a second transform.
    let slopes = vec2(-k.x * h.y - k.y * h.x, k.x * h.x - k.y * h.y);
    textureStore(evolving, bin, 0, vec4(h, slopes) / f32(size.x * size.y));
}
