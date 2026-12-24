use bevy::render::{
    RenderPlugin,
    settings::{Backends, RenderCreation, WgpuSettings},
};

pub(crate) fn plugin() -> RenderPlugin {
    let mut settings = WgpuSettings::default();
    if Backends::from_env().is_none_or(|backends| backends.is_empty()) {
        settings.backends = Some(platform_backends(&settings));
    }
    RenderPlugin {
        render_creation: RenderCreation::Automatic(Box::new(settings)),
        ..Default::default()
    }
}

#[cfg(target_os = "windows")]
fn platform_backends(settings: &WgpuSettings) -> Backends {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = Backends::VULKAN;
    descriptor.flags = settings.instance_flags;
    descriptor.backend_options.dx12.shader_compiler = settings.dx12_shader_compiler.clone();
    let instance = wgpu::Instance::new(descriptor);
    let adapters = bevy::tasks::block_on(instance.enumerate_adapters(Backends::VULKAN));
    if adapters
        .iter()
        .any(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu)
    {
        Backends::VULKAN
    } else {
        Backends::DX12
    }
}

#[cfg(not(target_os = "windows"))]
fn platform_backends(_: &WgpuSettings) -> Backends {
    if cfg!(target_os = "linux") {
        Backends::VULKAN
    } else if cfg!(target_os = "macos") {
        Backends::METAL
    } else {
        Backends::all()
    }
}

/// Installs a wgpu driver cache into Bevy's render and compute pipeline creation.
pub(crate) struct PersistentPipelineCache;

#[derive(bevy::prelude::Resource)]
struct PipelineCacheLifetime {
    _lifetime: std::sync::Arc<()>,
}

impl bevy::prelude::Plugin for PersistentPipelineCache {
    fn build(&self, app: &mut bevy::prelude::App) {
        use bevy::render::{RenderApp, RenderStartup};
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(RenderStartup, initialize_pipeline_cache);
        }
    }
}

fn initialize_pipeline_cache(world: &mut bevy::prelude::World) {
    use bevy::render::{
        render_resource::PipelineCache,
        renderer::{RenderAdapterInfo, RenderDevice},
    };
    use gotel::{
        opentelemetry::{Context, trace::SpanKind},
        process::Span,
    };
    world.remove_resource::<PipelineCacheLifetime>();
    let span = Span::at(
        "render.pipeline_cache",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    let device = world.resource::<RenderDevice>().clone();
    let info = world.resource::<RenderAdapterInfo>();
    let Some(key) = wgpu::util::pipeline_cache_key(info) else {
        span.finish("unsupported", None);
        return;
    };
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        span.finish("unsupported", None);
        return;
    }
    let Some(path) =
        dirs::data_local_dir().map(|dir| dir.join("crosswinds/cache/shaders").join(key))
    else {
        span.finish("unavailable", None);
        return;
    };
    let data = read_cache_bytes(&path);
    span.attribute(
        "cache.state",
        if data.is_some() {
            "loaded"
        } else if path.exists() {
            "invalid"
        } else {
            "missing"
        },
    );
    // The cache is written solely from wgpu's get_data, atomically, with a checksum.
    // wgpu validates adapter and driver compatibility and falls back to an empty cache.
    // Like other per-user app data, the file is trusted against deliberate modification.
    let cache = unsafe {
        device
            .wgpu_device()
            .create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("Crosswinds pipeline cache"),
                data: data.as_deref(),
                fallback: true,
            })
    };
    world
        .resource_mut::<PipelineCache>()
        .set_persistent_cache(cache.clone());
    let lifetime = std::sync::Arc::new(());
    let alive = std::sync::Arc::downgrade(&lifetime);
    let parent = span.context();
    std::thread::spawn(move || {
        let mut previous = data.map(|data| blake3::hash(&data));
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            if alive.strong_count() == 0 {
                break;
            }
            let Some(data) = cache.get_data() else {
                break;
            };
            let hash = blake3::hash(&data);
            if previous == Some(hash) {
                continue;
            }
            let save = Span::at(
                "render.pipeline_cache.save",
                SpanKind::Internal,
                &parent,
                std::time::SystemTime::now(),
            );
            if write_cache_bytes(&path, &data).is_ok() {
                previous = Some(hash);
                save.finish("saved", None);
            } else {
                save.finish("failure", None);
            }
        }
    });
    world.insert_resource(PipelineCacheLifetime {
        _lifetime: lifetime,
    });
    span.finish("enabled", None);
}

const MAX_DRIVER_CACHE: u64 = 128 * 1024 * 1024;

pub(crate) fn read_cache_bytes(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_DRIVER_CACHE + 33)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() < 32 || bytes.len() as u64 > MAX_DRIVER_CACHE + 32 {
        return None;
    }
    let (digest, data) = bytes.split_at(32);
    (blake3::hash(data).as_bytes() == digest).then(|| data.to_vec())
}

pub(crate) fn write_cache_bytes(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if data.len() as u64 > MAX_DRIVER_CACHE {
        return Err(std::io::Error::other("pipeline cache exceeds size limit"));
    }
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("pipeline cache directory unavailable"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(blake3::hash(data).as_bytes())?;
    file.write_all(data)?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn driver_cache_rejects_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache");
        write_cache_bytes(&path, b"driver bytes").unwrap();
        assert_eq!(
            read_cache_bytes(&path).as_deref(),
            Some(b"driver bytes".as_slice())
        );
        std::fs::write(&path, b"broken").unwrap();
        assert!(read_cache_bytes(&path).is_none());
    }
}
