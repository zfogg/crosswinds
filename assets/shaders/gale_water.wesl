import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> foam_tint: vec4<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var sea = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xz;
    let time = globals.time;
    let pixel_span = length(fwidth(p));
    let far_water = smoothstep(0.38, 2.9, pixel_span);
    let broad_swell = sin(dot(p, vec2<f32>(0.029, 0.046)) - time * 0.25);
    let view_dir = normalize(view.world_position - in.world_position.xyz);
    let sky_reflection = pow(1.0 - clamp(view_dir.y, 0.0, 1.0), 3.0);
    let horizon_water = mix(sea.material.base_color.rgb * (0.91 + 0.13 * broad_swell),
        vec3<f32>(0.39, 0.43, 0.55), sky_reflection * 0.54);
    if far_water >= 1.0 {
        sea.material.base_color = vec4<f32>(horizon_water, 1.0);
        sea.material.perceptual_roughness = 0.67;
        var distant: FragmentOutput;
        distant.color = main_pass_post_lighting_processing(sea, apply_pbr_lighting(sea));
        return distant;
    }

    // Long wind swell and a shorter, oblique chop carry light in different directions.
    let swell_axis = vec2<f32>(0.41, 0.65);
    let chop_axis = vec2<f32>(1.52, -0.92);
    let ripples_axis = vec2<f32>(3.9, 2.7);
    let shear = sin(dot(p, vec2<f32>(0.072, -0.038)) + time * 0.17);
    let crosswind = sin(dot(p, vec2<f32>(0.031, 0.087)) - time * 0.28);
    let swell = dot(p, swell_axis) - time * 1.30 + shear * 1.05 + crosswind * 0.48;
    let chop = dot(p, chop_axis) - time * 2.35;
    let ripples = dot(p, ripples_axis) + time * 3.25;
    let detail = 1.0 - smoothstep(0.19, 0.65, pixel_span);
    let slope = (1.0 - far_water) * (0.13 * swell_axis * cos(swell)
        + detail * 0.035 * chop_axis * cos(chop) + detail * 0.018 * ripples_axis * cos(ripples));
    sea.N = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));

    let height = sin(swell) * 0.61 + sin(chop) * 0.31 + sin(ripples) * detail * 0.08;
    let crest = sin(swell + 0.13 * sin(chop));
    let crest_width = clamp(0.09 + pixel_span * 0.7, 0.09, 0.27);
    let ribbons = smoothstep(0.94 - crest_width, 0.99, crest);
    let gaps = sin(dot(p, vec2<f32>(0.17, -0.21)) + time * 0.36 + shear)
        + 0.67 * sin(dot(p, vec2<f32>(0.37, 0.09)) - time * 0.36 + crosswind);
    let foam_detail = 1.0 - smoothstep(0.55, 2.6, pixel_span);
    let whitecaps = ribbons * smoothstep(0.27, 1.20, gaps) * (0.14 + 0.19 * foam_detail);
    let water = sea.material.base_color.rgb * (0.93 + 0.16 * height + 0.08 * shear + 0.08 * crosswind);
    sea.material.base_color = vec4<f32>(mix(mix(water, foam_tint.rgb, whitecaps), horizon_water, far_water), 1.0);
    sea.material.perceptual_roughness = mix(mix(0.25, 0.80, whitecaps), 0.67, far_water);
    sea.material.metallic *= 1.0 - whitecaps * (1.0 - far_water);

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(sea, apply_pbr_lighting(sea));
    return out;
}
