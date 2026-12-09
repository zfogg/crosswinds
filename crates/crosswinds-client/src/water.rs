use std::path::{Path, PathBuf};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry,
    material::OpaqueRendererMethod,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

const SHADER: &str = "shaders/gale_water.wesl";
type Sea = ExtendedMaterial<StandardMaterial, SeaWaves>;

pub(crate) struct GaleWater;

impl Plugin for GaleWater {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new(SHADER),
                include_bytes!("../../../assets/shaders/gale_water.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<Sea>::default())
            .add_systems(Startup, spawn);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct SeaWaves {
    #[uniform(100)]
    foam: LinearRgba,
}

impl MaterialExtension for SeaWaves {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/gale_water.wesl".into()
    }

    fn enable_shadows() -> bool {
        false
    }
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Sea>>,
) {
    commands.spawn((
        Name::new("Sea to the horizon"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(6_400.0, 6_400.0))),
        MeshMaterial3d(materials.add(Sea {
            base: StandardMaterial {
                base_color: Color::srgb(0.20, 0.53, 0.57),
                metallic: 0.13,
                perceptual_roughness: 0.29,
                opaque_render_method: OpaqueRendererMethod::Forward,
                ..default()
            },
            extension: SeaWaves {
                foam: LinearRgba::rgb(0.53, 0.80, 0.76),
            },
        })),
        Transform::from_xyz(0.0, -5.1, 0.0),
    ));
}
