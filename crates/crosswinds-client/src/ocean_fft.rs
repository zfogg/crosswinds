use std::borrow::Cow;

use bevy::{
    asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry},
    core_pipeline::schedule::camera_driver,
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{texture_2d_array, texture_storage_2d_array, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, RenderGraph, RenderQueue},
        texture::GpuImage,
    },
    shader::ShaderDefVal,
};
use bevy_aqua_fft::{BinSpec, STOCKHAM_WGSL, SpectrumAuthoring, make_h0};

const SIZE: u32 = 256;
const PERIOD: f32 = 128.0;

pub(crate) struct OceanFft;

impl Plugin for OceanFft {
    fn build(&self, app: &mut App) {
        let registry = app.world().resource::<EmbeddedAssetRegistry>();
        // Aqua uses Bevy 0.19 preprocessor directives. Bevy 0.20 processes WESL.
        let stockham = STOCKHAM_WGSL
            .replace("#ifdef FFT_VERTICAL", "@if(FFT_VERTICAL)")
            .replace("#ifndef FFT_VERTICAL", "@if(!FFT_VERTICAL)")
            .replace("#endif", "");
        registry.insert_asset(
            std::path::PathBuf::new(),
            std::path::Path::new("shaders/ocean_stockham.wesl"),
            stockham.into_bytes(),
        );
        registry.insert_asset(
            std::path::PathBuf::new(),
            std::path::Path::new("shaders/ocean_spectrum.wesl"),
            include_bytes!("../../../assets/shaders/ocean_spectrum.wesl").as_slice(),
        );
        app.add_plugins(ExtractResourcePlugin::<OceanField>::default())
            .sub_app_mut(RenderApp)
            .add_systems(RenderStartup, pipeline)
            .add_systems(Render, prepare.in_set(RenderSystems::PrepareBindGroups))
            .add_systems(RenderGraph, run_fft.before(camera_driver));
    }
}

#[derive(Resource, ExtractResource, Clone)]
#[extract_app(RenderApp)]
pub(crate) struct OceanField {
    spectrum: Handle<Image>,
    evolving: Handle<Image>,
    scratch: Handle<Image>,
    surface: Handle<Image>,
    pub(crate) time: f32,
}

impl OceanField {
    pub(crate) fn new(images: &mut Assets<Image>) -> Self {
        let spectrum = make_h0(
            SIZE,
            &[BinSpec {
                texel_width: PERIOD / SIZE as f32,
                texture_res: SIZE as f32,
                min_wavelength: 2.0,
                max_wavelength: 46.0,
            }],
            1.0,
            &SpectrumAuthoring {
                wind_radians: 0.64,
                wind_speed: 18.0,
                fetch: 8_500.0,
            },
        );
        Self {
            spectrum: images.add(image(spectrum.bytes, false)),
            evolving: images.add(image(vec![0; (SIZE * SIZE * 16) as usize], true)),
            scratch: images.add(image(vec![0; (SIZE * SIZE * 16) as usize], true)),
            surface: images.add(image(vec![0; (SIZE * SIZE * 16) as usize], true)),
            time: 0.0,
        }
    }

    pub(crate) fn surface(&self) -> Handle<Image> {
        self.surface.clone()
    }
}

fn image(data: Vec<u8>, storage: bool) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    if storage {
        image.texture_descriptor.usage |= TextureUsages::STORAGE_BINDING;
    }
    image
}

#[derive(Resource)]
pub(crate) struct OceanPipeline {
    textures: BindGroupLayoutDescriptor,
    evolution: BindGroupLayoutDescriptor,
    evolve: CachedComputePipelineId,
    horizontal: CachedComputePipelineId,
    vertical: CachedComputePipelineId,
}

impl OceanPipeline {
    pub(crate) fn compute_pipeline_ids(&self) -> [CachedComputePipelineId; 3] {
        [self.evolve, self.horizontal, self.vertical]
    }
}

fn pipeline(mut commands: Commands, cache: Res<PipelineCache>, assets: Res<AssetServer>) {
    let sample = texture_2d_array(TextureSampleType::Float { filterable: false });
    let target =
        texture_storage_2d_array(TextureFormat::Rgba32Float, StorageTextureAccess::WriteOnly);
    let textures = BindGroupLayoutDescriptor::new(
        "Ocean FFT textures",
        &BindGroupLayoutEntries::sequential(ShaderStages::COMPUTE, (sample, target)),
    );
    let evolution = BindGroupLayoutDescriptor::new(
        "Ocean spectrum evolution",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (sample, target, uniform_buffer::<Vec4>(false)),
        ),
    );
    let stockham = assets.load("embedded://shaders/ocean_stockham.wesl");
    let enqueue = |shader, layout, entry, shader_defs| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            shader,
            layout: vec![layout],
            entry_point: Some(Cow::Borrowed(entry)),
            shader_defs,
            ..default()
        })
    };
    let evolve = enqueue(
        assets.load("embedded://shaders/ocean_spectrum.wesl"),
        evolution.clone(),
        "evolve",
        vec![],
    );
    let horizontal = enqueue(stockham.clone(), textures.clone(), "main", vec![]);
    let vertical = enqueue(
        stockham,
        textures.clone(),
        "main",
        vec![ShaderDefVal::Bool("FFT_VERTICAL".into(), true)],
    );
    commands.insert_resource(OceanPipeline {
        textures,
        evolution,
        evolve,
        horizontal,
        vertical,
    });
}

#[derive(Resource)]
struct OceanBindings {
    groups: [BindGroup; 3],
    time: UniformBuffer<Vec4>,
}

fn prepare(
    mut commands: Commands,
    field: Option<Res<OceanField>>,
    existing: Option<ResMut<OceanBindings>>,
    pipeline: Res<OceanPipeline>,
    gpu: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
) {
    let Some(field) = field else {
        return;
    };
    let clock = Vec4::new(field.time, PERIOD, 0.0, 0.0);
    if let Some(mut bindings) = existing {
        bindings.time.set(clock);
        bindings.time.write_buffer(&device, &queue);
        return;
    }
    let (Some(spectrum), Some(evolving), Some(scratch), Some(surface)) = (
        gpu.get(&field.spectrum),
        gpu.get(&field.evolving),
        gpu.get(&field.scratch),
        gpu.get(&field.surface),
    ) else {
        return;
    };

    let mut time = UniformBuffer::from(clock);
    time.write_buffer(&device, &queue);
    let fft_layout = cache.get_bind_group_layout(&pipeline.textures);
    let bind_fft = |input: &GpuImage, output: &GpuImage| {
        device.create_bind_group(
            None,
            &fft_layout,
            &BindGroupEntries::sequential((&input.texture_view, &output.texture_view)),
        )
    };
    let evolve = device.create_bind_group(
        None,
        &cache.get_bind_group_layout(&pipeline.evolution),
        &BindGroupEntries::sequential((&spectrum.texture_view, &evolving.texture_view, &time)),
    );
    commands.insert_resource(OceanBindings {
        groups: [
            evolve,
            bind_fft(evolving, scratch),
            bind_fft(scratch, surface),
        ],
        time,
    });
}

fn run_fft(
    mut context: RenderContext,
    pipeline: Res<OceanPipeline>,
    bindings: Option<Res<OceanBindings>>,
    cache: Res<PipelineCache>,
) {
    let Some(bindings) = bindings else {
        return;
    };
    let [Some(evolve), Some(horizontal), Some(vertical)] =
        [pipeline.evolve, pipeline.horizontal, pipeline.vertical]
            .map(|id| cache.get_compute_pipeline(id))
    else {
        return;
    };
    // Separate passes establish ordering between each storage write and the subsequent sample.
    for (stage, group, x, y) in [
        (evolve, &bindings.groups[0], SIZE / 8, SIZE / 8),
        (horizontal, &bindings.groups[1], 1, SIZE),
        (vertical, &bindings.groups[2], 1, SIZE),
    ] {
        let mut pass = context
            .command_encoder()
            .begin_compute_pass(&ComputePassDescriptor::default());
        pass.set_pipeline(stage);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(x, y, 1);
    }
}
