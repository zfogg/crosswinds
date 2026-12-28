use std::path::{Path, PathBuf};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry, prelude::*, render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::{AbilityId, HeroInstanceId};

use crate::{Game, menu::Screen, presentation::render_hero_position};

pub(crate) struct UltimateVisuals;

impl Plugin for UltimateVisuals {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new("shaders/ultimate_sigil.wesl"),
                include_bytes!("../../../assets/shaders/ultimate_sigil.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<SigilMaterial>::default())
            .add_systems(Startup, spawn_sigils)
            .add_systems(Update, present_sigils);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub(crate) struct SigilMaterial {
    #[uniform(0)]
    state: Vec4,
}

pub(crate) fn spawn_warmup_probe(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<SigilMaterial>,
    position: Vec3,
) {
    commands.spawn((
        crate::loading::WarmupProbe,
        Name::new("Warmup probe: ultimate_sigil"),
        Mesh3d(meshes.add(Circle::new(1.0))),
        MeshMaterial3d(materials.add(SigilMaterial { state: Vec4::ONE })),
        Transform::from_translation(position).with_scale(Vec3::splat(0.001)),
    ));
}

impl Material for SigilMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/ultimate_sigil.wesl".into()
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

#[derive(Component)]
struct UltimateSigil(u8);

fn spawn_sigils(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SigilMaterial>>,
) {
    let disk = meshes.add(Circle::new(1.0));
    for seat in 0..10 {
        commands.spawn((
            UltimateSigil(seat),
            Mesh3d(disk.clone()),
            MeshMaterial3d(materials.add(SigilMaterial { state: Vec4::ZERO })),
            Transform::default(),
            Visibility::Hidden,
        ));
    }
}

fn present_sigils(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    fixed: Res<Time<Fixed>>,
    mut materials: ResMut<Assets<SigilMaterial>>,
    mut sigils: Query<(
        &UltimateSigil,
        &MeshMaterial3d<SigilMaterial>,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    let before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    for (seat, handle, mut transform, mut visibility) in &mut sigils {
        let Some(hero) = game.0.hero_instance(HeroInstanceId(seat.0)) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        if game.0.hero_hidden_in_bush(game.0.hero.team, hero) {
            *visibility = Visibility::Hidden;
            continue;
        }
        let Some(cast) = game
            .0
            .cast_view_for(hero.instance, before_tick)
            .filter(|cast| {
                screen.get().match_is_live()
                    && matches!(
                        cast.ability,
                        AbilityId::BrannShockwave
                            | AbilityId::SableVolley
                            | AbilityId::IoneStormZone
                    )
            })
        else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let position = render_hero_position(hero, fixed.overstep_fraction());
        let Some(ground) = game
            .0
            .terrain()
            .ground_point(position.to_array().into(), game.0.shortcut_active())
        else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let kind = match cast.ability {
            AbilityId::BrannShockwave => 0.0,
            AbilityId::SableVolley => 1.0,
            _ => 2.0,
        };
        let strength = cast.pose.clamp(0.0, 1.0);
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.state = Vec4::new(0.0, 0.0, strength, kind);
        }
        transform.translation = Vec3::from_array(ground.to_array()) + Vec3::Y * 0.08;
        transform.rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        transform.scale = Vec3::splat(0.8 + 0.8 * strength);
        *visibility = Visibility::Visible;
    }
}
