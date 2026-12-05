use bevy::{
    asset::{AssetEventSystems, RenderAssetUsages},
    image::{CompressedImageFormats, ImageFilterMode, ImageSampler, ImageType},
    prelude::*,
    render::render_resource::TextureFormat,
};

pub(crate) struct ArtTextures;

impl Plugin for ArtTextures {
    fn build(&self, app: &mut App) {
        app.init_resource::<PropTextures>()
            .add_systems(PostUpdate, filter_model_textures.after(AssetEventSystems));
    }
}

#[derive(Resource)]
pub(crate) struct PropTextures {
    pub stone: Handle<Image>,
    pub brass: Handle<Image>,
    pub shell: Handle<Image>,
}

impl FromWorld for PropTextures {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        let mut load = |bytes: &[u8]| {
            let mut image = Image::from_buffer(
                bytes,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::linear(),
                RenderAssetUsages::RENDER_WORLD,
            )
            .expect("embedded prop texture is a valid PNG");
            build_mips(&mut image);
            images.add(image)
        };
        Self {
            stone: load(include_bytes!("../../../assets/textures/carved_stone.png")),
            brass: load(include_bytes!("../../../assets/textures/rose_brass.png")),
            shell: load(include_bytes!("../../../assets/textures/sprite_shell.png")),
        }
    }
}

fn filter_model_textures(
    mut changes: MessageReader<AssetEvent<Image>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    for change in changes.read() {
        let AssetEvent::Added { id } = *change else {
            continue;
        };
        let Some(path) = assets.get_path(id) else {
            continue;
        };
        if path.path().extension().is_some_and(|ext| ext == "glb")
            && let Some(mut image) = images.get_mut(id)
        {
            build_mips(&mut image);
        }
    }
}

fn build_mips(image: &mut Image) {
    let descriptor = &mut image.texture_descriptor;
    let [mut width, mut height] =
        [descriptor.size.width, descriptor.size.height].map(|n| n as usize);
    if descriptor.format != TextureFormat::Rgba8UnormSrgb
        || descriptor.mip_level_count != 1
        || descriptor.size.depth_or_array_layers != 1
        || !width.is_power_of_two()
        || !height.is_power_of_two()
    {
        return;
    }
    let Some(data) = &mut image.data else {
        return;
    };
    let linear = std::array::from_fn::<_, 256, _>(|i| {
        let value = i as f32 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });

    let mut offset = 0;
    while width > 1 || height > 1 {
        let next_offset = data.len();
        for y in (0..height).step_by(2) {
            for x in (0..width).step_by(2) {
                let right = (x + 1).min(width - 1);
                let down = (y + 1).min(height - 1);
                let pixels = [(x, y), (right, y), (x, down), (right, down)]
                    .map(|(x, y)| offset + 4 * (y * width + x));
                let rgb = [0, 1, 2].map(|channel| {
                    let value = pixels
                        .map(|i| linear[data[i + channel] as usize])
                        .iter()
                        .sum::<f32>()
                        * 0.25;
                    let srgb = if value <= 0.0031308 {
                        value * 12.92
                    } else {
                        1.055 * value.powf(1.0 / 2.4) - 0.055
                    };
                    (srgb * 255.0).round() as u8
                });
                let alpha = pixels.map(|i| u16::from(data[i + 3])).iter().sum::<u16>();
                data.extend([rgb[0], rgb[1], rgb[2], ((alpha + 2) / 4) as u8]);
            }
        }
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        offset = next_offset;
        descriptor.mip_level_count += 1;
    }

    // Trilinear mip selection plus anisotropy keeps lane patterns stable at grazing angles.
    let sampler = image.sampler.get_or_init_descriptor();
    sampler.mag_filter = ImageFilterMode::Linear;
    sampler.min_filter = ImageFilterMode::Linear;
    sampler.mipmap_filter = ImageFilterMode::Linear;
    sampler.anisotropy_clamp = 4;
}

#[cfg(test)]
mod tests {
    use bevy::render::render_resource::{Extent3d, TextureDimension};

    use super::*;

    #[test]
    fn mip_chain_averages_srgb_texels_in_linear_light() {
        let mut image = Image::new(
            Extent3d {
                width: 4,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            [0, 0, 0, 255, 255, 255, 255, 255].repeat(2),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        build_mips(&mut image);
        assert_eq!(image.texture_descriptor.mip_level_count, 3);
        assert_eq!(&image.data.unwrap()[16..], &[188, 188, 188, 255].repeat(3));
    }
}
