use std::sync::LazyLock;

use bevy::{
    asset::{AssetEventSystems, RenderAssetUsages},
    image::{CompressedImageFormats, ImageFilterMode, ImageSampler, ImageType, TextureError},
    prelude::*,
    render::render_resource::{Extent3d, TextureDataOrder, TextureDimension, TextureFormat},
    window::{PrimaryWindow, WindowBackendScaleFactorChanged, WindowCreated},
};

pub(crate) struct ArtTextures;

#[derive(Resource, Default)]
pub(crate) struct PendingModelMips(pub(crate) usize);

impl Plugin for ArtTextures {
    fn build(&self, app: &mut App) {
        app.init_resource::<PropTextures>()
            .init_resource::<PendingModelMips>()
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
    use gotel::{
        opentelemetry::{Context, trace::SpanKind},
        process::Span,
    };
    let span = Span::at(
        "render.texture_cache",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    let mut hash = blake3::Hasher::new();
    hash.update(include_bytes!("art_textures.rs"));
    hash.update(include_bytes!("../../../Cargo.lock"));
    hash.update(bytes);
    let path = dirs::data_local_dir().map(|base| {
        base.join("crosswinds/cache/textures")
            .join(format!("{}.bin", hash.finalize()))
    });
    if let Some(image) = path.as_deref().and_then(read_cached_texture) {
        span.finish("hit", None);
        return Ok(images.add(image));
    }
    let mut image = match Image::from_buffer(
        bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    ) {
        Ok(image) => image,
        Err(error) => {
            span.finish("failure", None);
            return Err(error);
        }
    };
    build_mips(&mut image);
    if let (Some(path), Some(bytes)) = (path, serialize_texture(&image)) {
        queue_texture(path, bytes, span.context());
    }
    span.finish("generated", None);
    Ok(images.add(image))
}

fn serialize_texture(image: &Image) -> Option<Vec<u8>> {
    let desc = &image.texture_descriptor;
    if desc.format != TextureFormat::Rgba8UnormSrgb
        || desc.dimension != TextureDimension::D2
        || desc.size.depth_or_array_layers != 1
        || desc.mip_level_count < 2
    {
        return None;
    }
    let data = image.data.as_ref()?;
    let mut bytes = Vec::with_capacity(12 + data.len());
    for n in [desc.size.width, desc.size.height, desc.mip_level_count] {
        bytes.extend_from_slice(&n.to_le_bytes());
    }
    bytes.extend_from_slice(data);
    Some(bytes)
}

fn read_cached_texture(path: &std::path::Path) -> Option<Image> {
    let bytes = crate::renderer::read_cache_bytes(path)?;
    if bytes.len() < 12 {
        return None;
    }
    let number = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let (width, height, levels) = (number(0), number(4), number(8));
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || !width.is_power_of_two()
        || !height.is_power_of_two()
        || levels != width.max(height).ilog2() + 1
    {
        return None;
    }
    let expected = (0..levels).try_fold(0_usize, |total, level| {
        total.checked_add((width >> level).max(1) as usize * (height >> level).max(1) as usize * 4)
    })?;
    if bytes.len() != 12 + expected {
        return None;
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(bytes[12..].to_vec());
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::linear();
    configure_mip_sampler(&mut image);
    Some(image)
}

type TextureWrite = (std::path::PathBuf, Vec<u8>, gotel::opentelemetry::Context);

fn queue_texture(path: std::path::PathBuf, bytes: Vec<u8>, context: gotel::opentelemetry::Context) {
    static WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<TextureWrite>> =
        std::sync::OnceLock::new();
    let sender = WRITER.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel::<TextureWrite>();
        std::thread::spawn(move || {
            for (path, bytes, context) in receiver {
                let span = gotel::process::Span::at(
                    "render.texture_cache.save",
                    gotel::opentelemetry::trace::SpanKind::Internal,
                    &context,
                    std::time::SystemTime::now(),
                );
                if crate::renderer::write_cache_bytes(&path, &bytes).is_ok() {
                    span.finish("saved", None);
                } else {
                    span.finish("failure", None);
                }
            }
        });
        sender
    });
    if sender.send((path, bytes, context)).is_err() {
        bevy::log::warn!("Could not queue a decoded texture cache entry");
    }
}

fn filter_model_textures(
    mut changes: MessageReader<AssetEvent<Image>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut pending_count: ResMut<PendingModelMips>,
    mut pending: Local<std::collections::VecDeque<AssetId<Image>>>,
) {
    for change in changes.read() {
        let AssetEvent::Added { id } = *change else {
            continue;
        };
        let Some(path) = assets.get_path(id) else {
            continue;
        };
        if path.path().extension().is_some_and(|ext| ext == "glb") {
            pending.push_back(id);
        }
    }
    // Cap mipmap generation per frame so large map GLBs never hitch the loading animation.
    for _ in 0..2 {
        let Some(id) = pending.pop_front() else {
            break;
        };
        if let Some(mut image) = images.get_mut(id) {
            build_mips(&mut image);
            image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        }
    }
    pending_count.0 = pending.len();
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

    configure_mip_sampler(image);
}

fn configure_mip_sampler(image: &mut Image) {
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
    use super::*;

    #[test]
    fn cached_mips_preserve_texture_data_and_reject_bad_metadata() {
        let mut image = Image::new(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            vec![128; 64],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        build_mips(&mut image);
        let bytes = serialize_texture(&image).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("texture");
        crate::renderer::write_cache_bytes(&path, &bytes).unwrap();
        let restored = read_cached_texture(&path).unwrap();
        assert_eq!(restored.data, image.data);
        assert_eq!(
            restored.texture_descriptor.mip_level_count,
            image.texture_descriptor.mip_level_count
        );
        assert_eq!(restored.sampler, image.sampler);
        crate::renderer::write_cache_bytes(&path, &[0; 12]).unwrap();
        assert!(read_cached_texture(&path).is_none());
    }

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
