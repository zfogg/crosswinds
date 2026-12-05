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
