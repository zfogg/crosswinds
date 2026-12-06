struct ViewFrame {
    offset: vec2<f32>,
    fade: f32,
}

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;
@group(0) @binding(2) var<uniform> view: ViewFrame;

@fragment
fn fragment(@location(0) screen_uv: vec2<f32>) -> @location(0) vec4<f32> {
    let uv = screen_uv - view.offset;
    if view.fade >= 1.0 || any(uv < vec2(0.0)) || any(uv > vec2(1.0)) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let color = textureSampleLevel(scene, scene_sampler, uv, 0.0);
    return vec4(color.rgb * (1.0 - view.fade), color.a);
}
