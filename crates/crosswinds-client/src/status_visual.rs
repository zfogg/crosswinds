use std::path::{Path, PathBuf};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry, prelude::*, render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::{HeroId, MINION_MODEL_LIFT, Team};

use crate::{Game, PreviousPositions, menu::Screen};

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
                (sync_shields, draw_slows.run_if(in_state(Screen::Playing))),
            );
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
struct ShieldMaterial {
    #[uniform(0)]
    tint: Vec4,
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
struct ShieldField(Team);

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
    for team in [Team::Tide, Team::Gale] {
        commands.spawn((
            Name::new("Hero shield"),
            ShieldField(team),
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
    let in_match = matches!(
        screen.get(),
        Screen::Playing | Screen::Paused | Screen::PauseSettings | Screen::Results
    );
    for (field, mut transform, mut visibility, mut material) in &mut fields {
        let (hero, previous) = if field.0 == game.0.hero.team {
            (&game.0.hero, previous.hero)
        } else {
            (&game.0.enemy, previous.enemy)
        };
        if !in_match || hero.health <= 0.0 || hero.shield_amount() <= 0.0 {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let here = previous.lerp(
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
    for (hero, previous) in [
        (&game.0.hero, previous.hero),
        (&game.0.enemy, previous.enemy),
    ] {
        if hero.health > 0.0 && hero.is_slowed() {
            let center = previous.lerp(Vec3::from_array(hero.position.to_array()), blend);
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
