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

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum BridgeSlot {
    Primary,
    Secondary,
}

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
            .add_systems(Update, (update_surface, draw_anchor, draw_map_landmarks));
    }
}

#[derive(Clone, Copy, Debug, ShaderType)]
struct BridgeUniform {
    start_width: Vec4,
    axis_length: Vec4,
    status: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct BridgeMaterial {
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

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BridgeMaterial>>,
) {
    let terrain = Terrain::gale_reach();
    let spawn_deck = |commands: &mut Commands,
                      meshes: &mut Assets<Mesh>,
                      materials: &mut Assets<BridgeMaterial>,
                      slot: BridgeSlot,
                      name: &'static str,
                      shortcut: &crosswinds_sim::Deck,
                      [start, end]: [Vec3; 2]| {
        let axis = end - start;
        let [width, height, length] = shortcut.size.to_array();
        commands.spawn((
            Name::new(name),
            slot,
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
    };
    spawn_deck(
        &mut commands,
        &mut meshes,
        &mut materials,
        BridgeSlot::Primary,
        "Storm bridge",
        terrain.shortcut(),
        terrain.shortcut_endpoints(),
    );
    if let (Some(secondary), Some(endpoints)) = (
        terrain.secondary_shortcut(),
        terrain.secondary_shortcut_endpoints(),
    ) {
        spawn_deck(
            &mut commands,
            &mut meshes,
            &mut materials,
            BridgeSlot::Secondary,
            "Secondary storm bridge",
            secondary,
            endpoints,
        );
    }
}

fn update_surface(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut surfaces: Query<(
        &BridgeSlot,
        &mut Visibility,
        &MeshMaterial3d<BridgeMaterial>,
    )>,
    mut materials: ResMut<Assets<BridgeMaterial>>,
) {
    let live = screen.get().match_is_live();
    let override_remaining = game.0.dual_bridge_override_remaining();
    for (&slot, mut visibility, handle) in &mut surfaces {
        let bridge = live
            && match slot {
                BridgeSlot::Primary => game.0.shortcut_active(),
                BridgeSlot::Secondary => game.0.secondary_shortcut_active(),
            };
        let status = match slot {
            BridgeSlot::Primary => {
                if override_remaining > 0.0 {
                    if override_remaining < WARNING_SECONDS {
                        Vec4::X
                    } else {
                        Vec4::ZERO
                    }
                } else {
                    match game.0.anchor {
                        AnchorState::Open { remaining } if remaining < WARNING_SECONDS => Vec4::X,
                        AnchorState::Open { .. } => Vec4::ZERO,
                        _ => Vec4::Y,
                    }
                }
            }
            BridgeSlot::Secondary => {
                if override_remaining > 0.0 && override_remaining < WARNING_SECONDS {
                    Vec4::X
                } else if override_remaining > 0.0 {
                    Vec4::ZERO
                } else {
                    Vec4::Y
                }
            }
        };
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

fn draw_map_landmarks(
    time: Res<Time>,
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut gizmos: Gizmos,
) {
    if !screen.get().match_is_live() || game.0.arena_tickets().is_some() {
        return;
    }
    let map = game.0.terrain();
    let elapsed = time.elapsed_secs();
    const RING_SEGMENTS: usize = 32;

    // WindLift updraft vents: bronze rim + rising spiral wind ribbons when charged.
    for (index, vent) in map.wind_lifts.iter().enumerate() {
        let origin = Vec3::from_array(vent.origin) + Vec3::Y * 0.08;
        let cooldown = game
            .0
            .wind_lift_cooldowns()
            .get(index)
            .copied()
            .unwrap_or(0.0);
        let ready = cooldown <= 0.0;
        let color = if ready {
            Color::srgb(0.24, 0.90, 0.96)
        } else {
            Color::srgb(0.64, 0.48, 0.30)
        };
        gizmos.linestrip(
            (0..=RING_SEGMENTS).map(|i| {
                let angle = i as f32 * std::f32::consts::TAU / RING_SEGMENTS as f32;
                origin + Vec3::new(angle.cos(), 0.0, angle.sin()) * vent.radius
            }),
            color,
        );
        if ready {
            // Rising updraft wind ribbons telegraphing the +4m vertical boost.
            for strand in 0..3 {
                let base_angle = strand as f32 * (std::f32::consts::TAU / 3.0) + elapsed * 2.4;
                let phase = (elapsed * 1.1 + strand as f32 * 0.33).fract();
                gizmos.linestrip(
                    (0..=8).map(|step| {
                        let frac = step as f32 / 8.0;
                        let height = ((phase + frac * 0.65).fract()) * vent.launch_height;
                        let angle = base_angle + frac * 1.8;
                        let r = vent.radius * (0.68 - 0.16 * (height / vent.launch_height));
                        origin + Vec3::new(angle.cos() * r, height, angle.sin() * r)
                    }),
                    Color::srgba(0.45, 0.95, 1.0, 0.85),
                );
            }
        }
    }

    // Diegetic camp leash rings & signal-glass respawn bollards.
    for camp in &map.camps {
        let center = Vec3::from_array(camp.position) + Vec3::Y * 0.05;
        let boss = camp.evolution.is_some();
        let ring_color = if boss {
            Color::srgb(0.28, 0.82, 0.86)
        } else {
            Color::srgb(0.42, 0.60, 0.50)
        };
        gizmos.linestrip(
            (0..=RING_SEGMENTS).map(|i| {
                let angle = i as f32 * std::f32::consts::TAU / RING_SEGMENTS as f32;
                center + Vec3::new(angle.cos(), 0.0, angle.sin()) * camp.leash_radius
            }),
            ring_color,
        );
        let lantern = Vec3::from_array(camp.lantern_position);
        let top = lantern + Vec3::Y * if boss { 2.7 } else { 2.0 };
        let pulse = 0.65 + 0.35 * (elapsed * 3.0 + f32::from(camp.id.0)).sin();
        let glow = if boss {
            Color::srgb(0.22 * pulse, 0.85 * pulse, 0.95 * pulse)
        } else {
            Color::srgb(0.88 * pulse, 0.68 * pulse, 0.28 * pulse)
        };
        gizmos.line(lantern, top, Color::srgb(0.55, 0.38, 0.22));
        gizmos.line(top - Vec3::X * 0.22, top + Vec3::X * 0.22, glow);
        gizmos.line(top - Vec3::Z * 0.22, top + Vec3::Z * 0.22, glow);
    }
}
