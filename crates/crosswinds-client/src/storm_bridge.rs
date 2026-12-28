use std::path::{Path, PathBuf};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry,
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use crosswinds_sim::{AnchorState, Team, Terrain};

use crate::{Game, menu::Screen};

pub(crate) struct StormBridge;

pub(crate) const WARNING_SECONDS: f32 = 3.0;
const SHADER: &str = "shaders/storm_bridge.wesl";

impl Plugin for StormBridge {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new(SHADER),
                include_bytes!("../../../assets/shaders/storm_bridge.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<BridgeMaterial>::default())
            .add_systems(Startup, spawn)
            .add_systems(Update, (update_surface, draw_anchor));
    }
}

#[derive(Clone, Copy, Debug, ShaderType)]
struct BridgeUniform {
    start_width: Vec4,
    axis_length: Vec4,
    status: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(crate) struct BridgeMaterial {
    #[uniform(0)]
    look: BridgeUniform,
}

impl Material for BridgeMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/storm_bridge.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

pub(crate) fn spawn_warmup_probe(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<BridgeMaterial>,
    position: Vec3,
) {
    commands.spawn((
        crate::loading::WarmupProbe,
        Name::new("Warmup probe: storm_bridge"),
        Mesh3d(meshes.add(Cuboid::from_size(Vec3::ONE))),
        MeshMaterial3d(materials.add(BridgeMaterial {
            look: BridgeUniform {
                start_width: Vec4::new(0.0, 0.0, 0.0, 1.0),
                axis_length: Vec4::new(0.0, 0.0, 1.0, 1.0),
                status: Vec4::ZERO,
            },
        })),
        Transform::from_translation(position).with_scale(Vec3::splat(0.001)),
    ));
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BridgeMaterial>>,
) {
    let terrain = Terrain::gale_reach();
    let shortcut = terrain.shortcut();
    let [start, end] = terrain.shortcut_endpoints();
    let axis = end - start;
    let [width, height, length] = shortcut.size.to_array();
    commands.spawn((
        Name::new("Storm bridge"),
        Mesh3d(meshes.add(Cuboid::new(width, height, length))),
        MeshMaterial3d(materials.add(BridgeMaterial {
            look: BridgeUniform {
                start_width: start.extend(width),
                axis_length: axis.normalize().extend(axis.length()),
                status: Vec4::ZERO,
            },
        })),
        Transform::from_translation(shortcut.center).with_rotation(shortcut.rotation),
        Visibility::Hidden,
    ));
}

fn update_surface(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut surfaces: Query<(&mut Visibility, &MeshMaterial3d<BridgeMaterial>)>,
    mut materials: ResMut<Assets<BridgeMaterial>>,
) {
    let bridge = game.0.shortcut_active() && screen.get().match_is_live();
    let status = match game.0.anchor {
        AnchorState::Open { remaining } if remaining < WARNING_SECONDS => Vec4::X,
        AnchorState::Open { .. } => Vec4::ZERO,
        _ => Vec4::Y,
    };
    for (mut visibility, handle) in &mut surfaces {
        visibility.set_if_neq(if bridge {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if bridge
            && materials
                .get(&handle.0)
                .is_some_and(|material| material.look.status != status)
            && let Some(mut material) = materials.get_mut(&handle.0)
        {
            material.look.status = status;
        }
    }
}

fn draw_anchor(game: Res<Game>, screen: Res<State<Screen>>, mut gizmos: Gizmos) {
    if !screen.get().match_is_live() || game.0.arena_tickets().is_some() {
        return;
    }
    let site = game.0.terrain().anchor();
    let center = Vec3::from_array(site.position) + Vec3::Y * 0.083;
    let (color, progress) = match game.0.anchor {
        AnchorState::Capturing { team, remaining } => {
            let color = if team == Team::Tide {
                Color::srgb(0.26, 0.85, 1.0)
            } else {
                Color::srgb(1.0, 0.47, 0.22)
            };
            (color, 1.0 - remaining / site.capture_seconds)
        }
        AnchorState::Open { remaining } => {
            let color = if remaining < WARNING_SECONDS {
                Color::srgb(1.0, 0.55, 0.22)
            } else {
                Color::srgb(0.28, 0.9, 1.0)
            };
            (color, remaining / site.open_seconds)
        }
        AnchorState::Scheduled { .. } => (Color::srgb(0.62, 0.94, 1.0), 1.0),
        AnchorState::Cooling { .. } => (Color::srgb(0.63, 0.49, 0.33), 0.0),
        AnchorState::Ready => (Color::srgb(1.0, 0.67, 0.31), 0.0),
    };
    const SEGMENTS: usize = 48;
    let ring = |segment: usize, radius| {
        let angle = segment as f32 * std::f32::consts::TAU / SEGMENTS as f32;
        center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius
    };
    gizmos.linestrip((0..=SEGMENTS).map(|i| ring(i, site.radius)), color);
    if progress > 0.0 {
        let filled = (SEGMENTS as f32 * progress.clamp(0.0, 1.0)).ceil() as usize;
        gizmos.linestrip((0..=filled).map(|i| ring(i, site.radius * 0.91)), color);
    }
}
