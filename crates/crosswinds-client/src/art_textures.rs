use std::sync::LazyLock;

use bevy::{
    asset::{AssetEventSystems, RenderAssetUsages},
    image::{CompressedImageFormats, ImageFilterMode, ImageSampler, ImageType, TextureError},
    prelude::*,
    render::render_resource::{TextureDataOrder, TextureDimension, TextureFormat},
    window::{PrimaryWindow, WindowBackendScaleFactorChanged, WindowCreated},
};

pub(crate) struct ArtTextures;

impl Plugin for ArtTextures {
    fn build(&self, app: &mut App) {
        app.init_resource::<PropTextures>()
            .add_systems(Update, report_display_density)
            .add_systems(PostUpdate, filter_model_textures.after(AssetEventSystems));
    }
}

fn report_display_density(
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut created: MessageReader<WindowCreated>,
    mut scale_changed: MessageReader<WindowBackendScaleFactorChanged>,
) {
    let Ok((id, window)) = windows.single() else {
        return;
    };
    let opened = created.read().any(|event| event.window == id);
    let changed = scale_changed.read().any(|event| event.window == id);
    if opened || changed {
        // Winit updates this to the current monitor's OS scale, independently of
        // any logical-size override. Texture LOD uses physical framebuffer pixels.
        info!(
            "Display scale {:.0}%, framebuffer {}x{}, native texture detail",
            window.resolution.base_scale_factor() * 100.0,
            window.physical_width(),
            window.physical_height(),
        );
    }
}

#[derive(Resource)]
pub(crate) struct PropTextures {
    pub stone: Handle<Image>,
    pub brass: Handle<Image>,
    pub crystal: Handle<Image>,
    pub shell: Handle<Image>,
}

impl FromWorld for PropTextures {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        let mut load = |bytes: &[u8]| {
            load_prop_texture(&mut images, bytes).expect("embedded prop texture is a valid PNG")
        };
        Self {
            stone: load(include_bytes!("../../../assets/textures/carved_stone.png")),
            brass: load(include_bytes!("../../../assets/textures/rose_brass.png")),
            crystal: load(include_bytes!(
                "../../../assets/textures/structure_crystal.png"
            )),
            shell: load(include_bytes!("../../../assets/textures/sprite_shell.png")),
        }
    }
}

pub(crate) fn load_prop_texture(
    images: &mut Assets<Image>,
    bytes: &[u8],
) -> Result<Handle<Image>, TextureError> {
    let mut image = Image::from_buffer(
        bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )?;
    build_mips(&mut image);
    Ok(images.add(image))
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
            image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        }
    }
}

pub(crate) fn build_mips(image: &mut Image) {
    let descriptor = &mut image.texture_descriptor;
    let [width, height] = [descriptor.size.width, descriptor.size.height].map(|n| n as usize);
    let srgb = descriptor.format == TextureFormat::Rgba8UnormSrgb;
    if !matches!(
        descriptor.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    ) || descriptor.dimension != TextureDimension::D2
        || descriptor.mip_level_count != 1
        || !width.is_power_of_two()
        || !height.is_power_of_two()
    {
        return;
    }
    let Some(data) = &mut image.data else {
        return;
    };
    let layers = descriptor.size.depth_or_array_layers as usize;
    let layer_size = width * height * 4;
    if data.len() != layer_size * layers {
        return;
    }
    static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let value = i as f32 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
    });

    let levels = width.max(height).ilog2() + 1;
    let mip_bytes: usize = (1..levels)
        .map(|level| (width >> level).max(1) * (height >> level).max(1) * 4)
        .sum();
    if layers == 1 {
        data.reserve_exact(mip_bytes);
        append_mips(data, 0, width, height, srgb.then_some(&*LINEAR));
    } else {
        // Cubemap PNG faces arrive consecutively. Keep each face and all of its
        // levels together for the GPU upload.
        let faces = std::mem::take(data);
        data.reserve_exact(faces.len() + mip_bytes * layers);
        for face in faces.chunks_exact(layer_size) {
            let offset = data.len();
            data.extend_from_slice(face);
            append_mips(data, offset, width, height, srgb.then_some(&*LINEAR));
        }
        image.data_order = TextureDataOrder::LayerMajor;
    }
    descriptor.mip_level_count = levels;

    // Sample the original artwork on close or high-density surfaces. The hardware
    // automatically selects lower levels for smaller projected texel footprints.
    let sampler = image.sampler.get_or_init_descriptor();
    sampler.mag_filter = ImageFilterMode::Linear;
    sampler.min_filter = ImageFilterMode::Linear;
    sampler.mipmap_filter = ImageFilterMode::Linear;
    sampler.anisotropy_clamp = 4;
}

// Mip generation visits millions of texels. Compute the transfer curve once
// instead of evaluating a power function for each of their color channels.
static SRGB: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..=65535)
        .map(|sample| {
            let value = sample as f32 / 65535.0;
            let srgb = if value <= 0.0031308 {
                value * 12.92
            } else {
                1.055 * value.powf(1.0 / 2.4) - 0.055
            };
            (srgb * 255.0).round() as u8
        })
        .collect()
});

fn append_mips(
    data: &mut Vec<u8>,
    mut offset: usize,
    mut width: usize,
    mut height: usize,
    linear: Option<&[f32; 256]>,
) {
    while width > 1 || height > 1 {
        let next_offset = data.len();
        for y in (0..height).step_by(2) {
            for x in (0..width).step_by(2) {
                let right = (x + 1).min(width - 1);
                let down = (y + 1).min(height - 1);
                let pixels = [(x, y), (right, y), (x, down), (right, down)]
                    .map(|(x, y)| offset + 4 * (y * width + x));
                let rgb = [0, 1, 2].map(|channel| {
                    let samples = pixels.map(|i| data[i + channel]);
                    if let Some(linear) = linear {
                        let value = samples
                            .map(|value| linear[value as usize])
                            .iter()
                            .sum::<f32>()
                            * 0.25;
                        SRGB[(value * 65535.0).round() as usize]
                    } else {
                        ((samples.map(u16::from).iter().sum::<u16>() + 2) / 4) as u8
                    }
                });
                let alpha = pixels.map(|i| u16::from(data[i + 3])).iter().sum::<u16>();
                data.extend([rgb[0], rgb[1], rgb[2], ((alpha + 2) / 4) as u8]);
            }
        }
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        offset = next_offset;
    }
}

#[cfg(test)]
mod tests {
    use bevy::render::render_resource::Extent3d;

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

    #[test]
    fn roughness_mips_average_linear_channels_directly() {
        let mut image = Image::new(
            Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            [0, 0, 0, 255, 255, 255, 255, 255].repeat(2),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        );
        build_mips(&mut image);
        assert_eq!(image.texture_descriptor.mip_level_count, 2);
        assert_eq!(&image.data.unwrap()[16..], &[128, 128, 128, 255]);
    }

    #[test]
    fn cubemap_mips_keep_faces_separate() {
        let mut image = Image::new(
            Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 6,
            },
            TextureDimension::D2,
            (0..6)
                .flat_map(|face| [face * 45, 0, 0, 255].repeat(4))
                .collect(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        build_mips(&mut image);
        assert_eq!(image.texture_descriptor.mip_level_count, 2);
        assert_eq!(image.data_order, TextureDataOrder::LayerMajor);
        for (face, pixels) in image.data.unwrap().as_chunks::<20>().0.iter().enumerate() {
            assert_eq!(pixels.as_slice(), [face as u8 * 45, 0, 0, 255].repeat(5));
        }
    }
}
