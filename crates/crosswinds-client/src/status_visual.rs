use std::path::{Path, PathBuf};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry, prelude::*, render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::{CAMPAIGN_TEAM_SIZE, HeroId, MINION_MODEL_LIFT, Player, Slowable};

use crate::{
    Game, PreviousPositions,
    menu::{LiveMatch, Screen},
};

pub(crate) struct StatusVisuals;

const SHADER: &str = "shaders/hero_shield.wesl";

impl Plugin for StatusVisuals {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new(SHADER),
                include_bytes!("../../../assets/shaders/hero_shield.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<ShieldMaterial>::default())
            .add_systems(Startup, build_shields)
            .add_systems(
                Update,
                (sync_shields, draw_slows.run_if(in_state(LiveMatch))),
            );
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub(crate) struct ShieldMaterial {
    #[uniform(0)]
    tint: Vec4,
}

pub(crate) fn spawn_warmup_probe(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<ShieldMaterial>,
    position: Vec3,
) {
    commands.spawn((
        crate::loading::WarmupProbe,
        Name::new("Warmup probe: hero_shield"),
        Mesh3d(meshes.add(Sphere::new(1.0).mesh().uv(8, 6))),
        MeshMaterial3d(materials.add(ShieldMaterial {
            tint: Vec4::new(0.46, 0.40, 1.0, 1.0),
        })),
        Transform::from_translation(position).with_scale(Vec3::splat(0.001)),
    ));
}

impl Material for ShieldMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/hero_shield.wesl".into()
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
struct ShieldLooks {
    guard: Handle<ShieldMaterial>,
    storm: Handle<ShieldMaterial>,
}

#[derive(Component)]
struct ShieldField(usize);

fn build_shields(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ShieldMaterial>>,
) {
    let guard = materials.add(ShieldMaterial {
        tint: Vec4::new(1.0, 0.52, 0.16, 1.0),
    });
    let storm = materials.add(ShieldMaterial {
        tint: Vec4::new(0.46, 0.40, 1.0, 1.0),
    });
    let field = meshes.add(Sphere::new(1.0).mesh().uv(40, 24));
    for slot in 0..CAMPAIGN_TEAM_SIZE * 2 {
        commands.spawn((
            Name::new("Hero shield"),
            ShieldField(slot),
            Mesh3d(field.clone()),
            MeshMaterial3d(guard.clone()),
            Transform::from_scale(Vec3::new(0.83, 1.04, 0.83)),
            Visibility::Hidden,
        ));
    }
    commands.insert_resource(ShieldLooks { guard, storm });
}

fn sync_shields(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    previous: Res<PreviousPositions>,
    fixed: Res<Time<Fixed>>,
    looks: Res<ShieldLooks>,
    mut fields: Query<(
        &ShieldField,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<ShieldMaterial>,
    )>,
) {
    let in_match = screen.get().match_is_live() || *screen.get() == Screen::Results;
    for (field, mut transform, mut visibility, mut material) in &mut fields {
        let Some(hero) = game.0.heroes().nth(field.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        if !in_match
            || hero.health <= 0.0
            || hero.shield_amount() <= 0.0
            || game.0.hero_hidden_in_bush(game.0.hero.team, hero)
        {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let before = match field.0 {
            0 => previous.hero,
            1 => previous.enemy,
            _ => Vec3::from_array(hero.previous_position().to_array()),
        };
        let here = before.lerp(
            Vec3::from_array(hero.position.to_array()),
            fixed.overstep_fraction(),
        );
        transform.translation = here + Vec3::Y * 0.075;
        let wanted = if hero.definition.id == HeroId::Ione {
            &looks.storm
        } else {
            &looks.guard
        };
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
        visibility.set_if_neq(Visibility::Inherited);
    }
}

fn draw_slows(
    game: Res<Game>,
    previous: Res<PreviousPositions>,
    fixed: Res<Time<Fixed>>,
    mut gizmos: Gizmos,
) {
    let blend = fixed.overstep_fraction();
    let phase = game.0.time * 1.8;
    for (index, hero) in game.0.heroes().enumerate() {
        if hero.health > 0.0
            && hero.is_slowed()
            && !game.0.hero_hidden_in_bush(game.0.hero.team, hero)
        {
            let before = match index {
                0 => previous.hero,
                1 => previous.enemy,
                _ => Vec3::from_array(hero.previous_position().to_array()),
            };
            let center = before.lerp(Vec3::from_array(hero.position.to_array()), blend);
            slow_bands(&mut gizmos, center - Vec3::Y * 0.70, 0.55, phase);
        }
    }
    for unit in game.0.minions().iter().filter(|unit| unit.is_slowed()) {
        let center = unit.previous_position().lerp(unit.position, blend);
        slow_bands(
            &mut gizmos,
            Vec3::from_array(center.to_array()) + Vec3::Y * MINION_MODEL_LIFT,
            0.37,
            phase + unit.id() as f32 * 0.23,
        );
    }
}

fn slow_bands(gizmos: &mut Gizmos, center: Vec3, radius: f32, phase: f32) {
    let color = Color::srgb(0.46, 0.91, 1.0);
    for offset in [0.0, std::f32::consts::PI] {
        let point = |fraction: f32| {
            let angle = phase + offset + fraction * 1.8;
            let (sin, cos) = angle.sin_cos();
            center + radius * Vec3::new(cos, 0.22 * (fraction - 0.5), sin)
        };
        gizmos.linestrip((0..=9).map(|segment| point(segment as f32 / 9.0)), color);
        let tip = point(1.0);
        gizmos.line(tip, tip + Vec3::Y * radius * 0.38, color);
    }
}
