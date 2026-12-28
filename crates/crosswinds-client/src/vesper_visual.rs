//! Visuals for Vesper's Eye of the Bell sanctuary (`BuffDebuffZone`), harmonic bell pillar,
//! and Tolling Bolt resonant chime flights.

use std::path::{Path, PathBuf};

use bevy::{
    asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::{ProjectileKind, Team};

use crate::{Game, Screen, spectator::SpectatorState};

const SHADER: &str = "shaders/sanctuary_bell.wesl";
const SECTORS: u32 = 48;

pub(crate) struct VesperVisual;

impl Plugin for VesperVisual {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new(SHADER),
                include_bytes!("../../../assets/shaders/sanctuary_bell.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<SanctuaryMaterial>::default())
            .add_systems(Startup, create_materials)
            .add_systems(Update, (sync_sanctuary_discs, draw_vesper_effects));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct SanctuaryMaterial {
    #[uniform(0)]
    style: f32,
}

impl Material for SanctuaryMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/sanctuary_bell.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Resource)]
struct SanctuaryMaterials {
    friendly: Handle<SanctuaryMaterial>,
    hostile: Handle<SanctuaryMaterial>,
}

#[derive(Component, PartialEq)]
struct SanctuaryDisc {
    owner: u8,
    center: [f32; 3],
    radius: f32,
    hostile: bool,
}

fn create_materials(mut commands: Commands, mut materials: ResMut<Assets<SanctuaryMaterial>>) {
    commands.insert_resource(SanctuaryMaterials {
        friendly: materials.add(SanctuaryMaterial { style: 1.0 }),
        hostile: materials.add(SanctuaryMaterial { style: 2.0 }),
    });
}

fn disc_mesh(radius: f32) -> Mesh {
    let mut positions = vec![[0.0, 0.12, 0.0]];
    let mut uv = vec![[0.0, 0.0]];
    let mut indices = Vec::with_capacity(SECTORS as usize * 3);
    for sector in 0..=SECTORS {
        let turn = sector as f32 / SECTORS as f32;
        let angle = turn * std::f32::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        positions.push([cos * radius, 0.12, sin * radius]);
        uv.push([1.0, turn]);
        if sector > 0 {
            indices.extend([0, sector + 1, sector]);
        }
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(indices))
}

fn sync_sanctuary_discs(
    mut commands: Commands,
    screen: Res<State<Screen>>,
    game: Res<Game>,
    spectator: Option<Res<SpectatorState>>,
    materials: Res<SanctuaryMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    discs: Query<(Entity, &SanctuaryDisc)>,
) {
    let live = screen.get().match_is_live();
    let spectating = spectator.is_some_and(|session| session.active);
    let active: Vec<SanctuaryDisc> = if live {
        game.0
            .sanctuary_zones()
            .iter()
            .filter(|zone| {
                zone.is_active()
                    && (spectating || game.0.can_scout_sanctuary_zone(game.0.hero.team, zone))
            })
            .map(|zone| SanctuaryDisc {
                owner: zone.owner.0,
                center: zone.center.to_array(),
                radius: zone.radius,
                hostile: if spectating {
                    zone.team == Team::Gale
                } else {
                    zone.team != game.0.hero.team
                },
            })
            .collect()
    } else {
        Vec::new()
    };

    for (entity, disc) in &discs {
        if !active.iter().any(|next| next == disc) {
            commands.entity(entity).despawn();
        }
    }
    for disc in active {
        if discs.iter().any(|(_, existing)| *existing == disc) {
            continue;
        }
        let material = if disc.hostile {
            &materials.hostile
        } else {
            &materials.friendly
        };
        let mesh = disc_mesh(disc.radius);
        let translation = Vec3::from_array(disc.center);
        commands.spawn((
            disc,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(translation),
            bevy::light::NotShadowCaster,
        ));
    }
}

fn draw_vesper_effects(
    screen: Res<State<Screen>>,
    game: Res<Game>,
    spectator: Option<Res<SpectatorState>>,
    mut gizmos: Gizmos,
) {
    if !screen.get().match_is_live() {
        return;
    }
    let spectating = spectator.is_some_and(|session| session.active);
    let phase = game.0.time;
    let vertical = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);

    // Draw central bronze bell frame + harmonic rings for active Sanctuary zones.
    for zone in game.0.sanctuary_zones() {
        if !zone.is_active()
            || (!spectating && !game.0.can_scout_sanctuary_zone(game.0.hero.team, zone))
        {
            continue;
        }
        let friendly = if spectating {
            zone.team == Team::Tide
        } else {
            zone.team == game.0.hero.team
        };
        let primary = if friendly {
            Color::srgba(0.95, 0.78, 0.30, 0.90)
        } else {
            Color::srgba(0.96, 0.34, 0.22, 0.90)
        };
        let accent = if friendly {
            Color::srgba(0.35, 0.96, 0.86, 0.75)
        } else {
            Color::srgba(1.0, 0.54, 0.28, 0.75)
        };
        let center = Vec3::from_array(zone.center.to_array());
        let top = center + Vec3::Y * 2.15;
        let sway = (phase * 3.2).sin() * 0.08;
        let bell_pos = center + Vec3::new(sway, 1.45, 0.0);

        // Twin bell-frame posts + crossbar.
        gizmos.line(center + Vec3::X * 0.42, top + Vec3::X * 0.32, primary);
        gizmos.line(center - Vec3::X * 0.42, top - Vec3::X * 0.32, primary);
        gizmos.line(top - Vec3::X * 0.36, top + Vec3::X * 0.36, primary);
        // Hanging sea-bell silhouette.
        gizmos.line(top, bell_pos + Vec3::Y * 0.28, primary);
        gizmos.circle(
            Isometry3d::new(bell_pos + Vec3::Y * 0.22, vertical),
            0.22,
            primary,
        );
        gizmos.circle(
            Isometry3d::new(bell_pos - Vec3::Y * 0.16, vertical),
            0.40,
            primary,
        );
        gizmos.circle(
            Isometry3d::new(bell_pos - Vec3::Y * 0.24, vertical),
            0.14,
            accent,
        );
        // Expanding chime pulse ring.
        let pulse = (phase * 0.9).fract();
        gizmos.circle(
            Isometry3d::new(center + Vec3::Y * (0.25 + pulse * 0.55), vertical),
            0.5 + pulse * (zone.radius - 0.5),
            accent.with_alpha((1.0 - pulse) * 0.65),
        );
    }

    // Draw golden-teal harmonic rings around in-flight Tolling Bolts.
    for flight in game
        .0
        .projectile_frames()
        .filter(|flight| flight.kind == ProjectileKind::TollingBolt)
    {
        let pos = Vec3::from_array(flight.position);
        let dir = Vec3::from_array(flight.direction).normalize_or_zero();
        let rot = Quat::from_rotation_arc(
            Vec3::Z,
            if dir.length_squared() > 0.0 {
                dir
            } else {
                Vec3::Z
            },
        );
        let color = if flight.team == Team::Tide {
            Color::srgba(0.45, 0.98, 0.88, 0.90)
        } else {
            Color::srgba(1.0, 0.65, 0.28, 0.90)
        };
        gizmos.circle(Isometry3d::new(pos, rot), 0.26, color);
        gizmos.circle(
            Isometry3d::new(pos - dir * 0.32, rot),
            0.18,
            Color::srgba(0.98, 0.84, 0.36, 0.72),
        );
    }
}
