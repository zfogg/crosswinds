use std::path::{Path, PathBuf};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry, prelude::*, render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::{CAMPAIGN_TEAM_SIZE, CrowdControllable, HeroId, MINION_MODEL_LIFT, Player};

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
                (
                    sync_shields,
                    draw_status_effects.run_if(in_state(LiveMatch)),
                ),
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

fn draw_status_effects(
    game: Res<Game>,
    previous: Res<PreviousPositions>,
    fixed: Res<Time<Fixed>>,
    mut gizmos: Gizmos,
) {
    let blend = fixed.overstep_fraction();
    let phase = game.0.time * 1.8;
    for (index, hero) in game.0.heroes().enumerate() {
        if hero.health <= 0.0 || game.0.hero_hidden_in_bush(game.0.hero.team, hero) {
            continue;
        }
        let cc = hero.cc_mask();
        let has_buffs = hero.active_camp_buffs().next().is_some();
        if !cc.has_any_cc() && !cc.cc_immune && !has_buffs {
            continue;
        }
        let before = match index {
            0 => previous.hero,
            1 => previous.enemy,
            _ => Vec3::from_array(hero.previous_position().to_array()),
        };
        let center = before.lerp(Vec3::from_array(hero.position.to_array()), blend);
        if cc.slowed {
            slow_bands(&mut gizmos, center - Vec3::Y * 0.70, 0.55, phase);
        }
        if cc.rooted {
            root_snare(&mut gizmos, center - Vec3::Y * 0.85, 0.62);
        }
        if cc.silenced {
            silence_mark(&mut gizmos, center + Vec3::Y * 1.38, 0.34);
        }
        if cc.stunned {
            stun_halo(&mut gizmos, center + Vec3::Y * 1.52, 0.44, phase * 1.7);
        }
        if cc.cc_immune {
            immunity_ring(&mut gizmos, center, 0.72, phase);
        }
        for (slot, (buff, _)) in hero.active_camp_buffs().enumerate() {
            let color = match buff {
                crosswinds_sim::CampBuffKind::GaleCrest => Color::srgb(0.28, 0.88, 0.98),
                crosswinds_sim::CampBuffKind::ReefMight => Color::srgb(0.98, 0.38, 0.24),
                crosswinds_sim::CampBuffKind::Slipstream => Color::srgb(0.32, 0.94, 0.74),
                crosswinds_sim::CampBuffKind::TempestBanner => Color::srgb(0.84, 0.52, 1.0),
            };
            let radius = 0.78 + slot as f32 * 0.14;
            let y = center.y - 0.82 + slot as f32 * 0.08;
            gizmos.linestrip(
                (0..=18).map(|step| {
                    let angle = phase * 0.8 + step as f32 / 18.0 * std::f32::consts::TAU;
                    let (sin, cos) = angle.sin_cos();
                    Vec3::new(center.x + cos * radius, y, center.z + sin * radius)
                }),
                color,
            );
        }
    }
    for unit in game.0.minions().iter() {
        let cc = unit.cc_mask();
        if !cc.has_any_cc() {
            continue;
        }
        let center = unit.previous_position().lerp(unit.position, blend);
        let pos = Vec3::from_array(center.to_array()) + Vec3::Y * MINION_MODEL_LIFT;
        if cc.slowed {
            slow_bands(&mut gizmos, pos, 0.37, phase + unit.id() as f32 * 0.23);
        }
        if cc.rooted {
            root_snare(&mut gizmos, pos - Vec3::Y * 0.25, 0.44);
        }
        if cc.stunned {
            stun_halo(
                &mut gizmos,
                pos + Vec3::Y * 0.85,
                0.30,
                phase * 1.7 + unit.id() as f32 * 0.3,
            );
        }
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

fn root_snare(gizmos: &mut Gizmos, base: Vec3, radius: f32) {
    let color = Color::srgb(0.95, 0.38, 0.22);
    let ring = |y_offset: f32| {
        (0..=16).map(move |step| {
            let angle = step as f32 / 16.0 * std::f32::consts::TAU;
            let (sin, cos) = angle.sin_cos();
            base + Vec3::new(cos * radius, y_offset, sin * radius)
        })
    };
    gizmos.linestrip(ring(0.05), color);
    gizmos.linestrip(ring(0.32), color);
    for i in 0..4 {
        let angle = i as f32 * std::f32::consts::FRAC_PI_2;
        let (sin, cos) = angle.sin_cos();
        let offset = Vec3::new(cos * radius, 0.0, sin * radius);
        gizmos.line(base + offset, base + offset + Vec3::Y * 0.42, color);
    }
}

fn silence_mark(gizmos: &mut Gizmos, center: Vec3, radius: f32) {
    let color = Color::srgb(0.76, 0.36, 0.98);
    gizmos.linestrip(
        (0..=16).map(|step| {
            let angle = step as f32 / 16.0 * std::f32::consts::TAU;
            let (sin, cos) = angle.sin_cos();
            center + Vec3::new(cos * radius, 0.0, sin * radius)
        }),
        color,
    );
    gizmos.line(
        center + Vec3::new(-radius, 0.0, -radius) * 0.72,
        center + Vec3::new(radius, 0.0, radius) * 0.72,
        color,
    );
    gizmos.line(
        center + Vec3::new(-radius, 0.0, radius) * 0.72,
        center + Vec3::new(radius, 0.0, -radius) * 0.72,
        color,
    );
}

fn stun_halo(gizmos: &mut Gizmos, center: Vec3, radius: f32, phase: f32) {
    let color = Color::srgb(1.0, 0.84, 0.24);
    gizmos.linestrip(
        (0..=18).map(|step| {
            let angle = step as f32 / 18.0 * std::f32::consts::TAU;
            let (sin, cos) = angle.sin_cos();
            center + Vec3::new(cos * radius, 0.0, sin * radius)
        }),
        color,
    );
    for star in 0..3 {
        let angle = phase + star as f32 * (std::f32::consts::TAU / 3.0);
        let (sin, cos) = angle.sin_cos();
        let pos = center + Vec3::new(cos * radius, 0.04, sin * radius);
        gizmos.line(pos - Vec3::Y * 0.08, pos + Vec3::Y * 0.08, color);
        gizmos.line(pos - Vec3::X * 0.08, pos + Vec3::X * 0.08, color);
    }
}

fn immunity_ring(gizmos: &mut Gizmos, center: Vec3, radius: f32, phase: f32) {
    let color = Color::srgb(0.98, 0.96, 0.72);
    gizmos.linestrip(
        (0..=20).map(|step| {
            let angle = phase + step as f32 / 20.0 * std::f32::consts::TAU;
            let (sin, cos) = angle.sin_cos();
            center + Vec3::new(cos * radius, 0.1 * (angle * 2.0).sin(), sin * radius)
        }),
        color,
    );
}
