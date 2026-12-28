use bevy::{
    asset::RenderAssetUsages,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use crosswinds_sim::{
    AbilityId, BasicWindupView, CastView, HeroId, MatchState, PROJECTILE_RADIUS, PlacementPreview,
    Terrain,
};

use crate::{
    Game, PlayerInput, PreviousPositions, ShoulderLook, aim_at_position, render_hero_position,
};

#[derive(Component)]
pub(crate) struct CastGlow(u8);

#[derive(Component)]
pub(crate) struct CastSpark(u8);

#[derive(Component)]
pub(crate) struct UltimateLight(u8);

const SPARKS_PER_HERO: u8 = 8;

#[derive(Resource)]
pub(crate) struct CastGlowMaterials([Handle<StandardMaterial>; 3]);

pub(crate) fn spawn_glows(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let colors = [
        (
            Color::srgba(1.0, 0.50, 0.18, 0.35),
            LinearRgba::rgb(3.0, 0.8, 0.15),
        ),
        (
            Color::srgba(0.45, 1.0, 0.58, 0.35),
            LinearRgba::rgb(0.7, 2.4, 0.8),
        ),
        (
            Color::srgba(0.72, 0.52, 1.0, 0.35),
            LinearRgba::rgb(1.2, 0.65, 3.0),
        ),
    ];
    let glow = colors.map(|(base_color, emissive)| {
        materials.add(StandardMaterial {
            base_color,
            emissive,
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        })
    });
    let mesh = meshes.add(Sphere::new(1.0));
    for seat in 0..10 {
        commands.spawn((
            UltimateLight(seat),
            PointLight {
                intensity: 0.0,
                range: 7.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
            Visibility::Hidden,
        ));
        commands.spawn((
            CastGlow(seat),
            Mesh3d(mesh.clone()),
            MeshMaterial3d(glow[0].clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
        ));
        for spark in 0..SPARKS_PER_HERO {
            commands.spawn((
                CastGlow(seat),
                CastSpark(spark),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(glow[0].clone()),
                Transform::default(),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }
    }
    commands.insert_resource(CastGlowMaterials(glow));
}

pub(crate) fn present_ultimate_lights(
    game: Res<Game>,
    screen: Res<State<crate::menu::Screen>>,
    fixed: Res<Time<Fixed>>,
    mut lights: Query<(
        &UltimateLight,
        &mut PointLight,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    let before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    for (seat, mut light, mut transform, mut visibility) in &mut lights {
        let Some(hero) = game.0.hero_instance(crosswinds_sim::HeroInstanceId(seat.0)) else {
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
        light.color = match cast.ability {
            AbilityId::BrannShockwave => Color::srgb(1.0, 0.38, 0.12),
            AbilityId::SableVolley => Color::srgb(0.40, 1.0, 0.52),
            _ => Color::srgb(0.65, 0.36, 1.0),
        };
        light.intensity = 80_000.0 * cast.pose.clamp(0.0, 1.0).powi(2);
        transform.translation =
            render_hero_position(hero, fixed.overstep_fraction()) + Vec3::Y * 1.25;
        *visibility = Visibility::Visible;
    }
}

pub(crate) fn present_glows(
    game: Res<Game>,
    screen: Res<State<crate::menu::Screen>>,
    fixed: Res<Time<Fixed>>,
    materials: Res<CastGlowMaterials>,
    mut glows: Query<(
        &CastGlow,
        Option<&CastSpark>,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    for (seat, spark, mut transform, mut visibility, mut material) in &mut glows {
        let Some(hero) = game.0.hero_instance(crosswinds_sim::HeroInstanceId(seat.0)) else {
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
            .filter(|cast| cast.windup)
        else {
            *visibility = Visibility::Hidden;
            continue;
        };
        if !screen.get().match_is_live() {
            *visibility = Visibility::Hidden;
            continue;
        }
        let tint = match hero.definition.id {
            HeroId::Brann => 0,
            HeroId::Sable => 1,
            HeroId::Ione => 2,
            HeroId::Pip => 1,
            HeroId::Kestral => 1,
            HeroId::Vesper => 2,
        };
        if material.0 != materials.0[tint] {
            material.0 = materials.0[tint].clone();
        }
        let aim = Vec3::from_array(cast.direction.to_array()).normalize_or_zero();
        let position = render_hero_position(hero, fixed.overstep_fraction());
        let ease = cast.pose * cast.pose * (3.0 - 2.0 * cast.pose);
        let side = Vec3::Y.cross(aim).normalize_or_zero();
        if let Some(spark) = spark {
            let (offset, size) = spark_pose(spark.0, cast.pose, game.0.time, aim, side);
            transform.translation = position + offset;
            transform.scale = Vec3::splat(size);
        } else {
            transform.translation = position + Vec3::Y * 0.48 + aim * 0.28 + side * 0.72;
            transform.scale = Vec3::splat(0.18 + 0.42 * ease);
        }
        *visibility = Visibility::Visible;
    }
}

// Sparks spiral toward the casting hand as the wind-up reaches its release.
// Their paths are derived from match time, so observers see the same motion.
fn spark_pose(index: u8, pose: f32, time: f32, aim: Vec3, side: Vec3) -> (Vec3, f32) {
    let ease = pose.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * pose.clamp(0.0, 1.0));
    let angle = index as f32 * std::f32::consts::TAU / f32::from(SPARKS_PER_HERO) + time * 3.0;
    let radius = 1.15 - 0.60 * ease;
    let offset = side * (0.48 + angle.cos() * radius)
        + aim * (0.28 + angle.sin() * radius * 0.55)
        + Vec3::Y * (0.40 + 0.35 * (angle * 1.5).sin() + 0.35 * ease);
    (offset, 0.055 + 0.045 * ease)
}

#[derive(Component)]
pub(crate) struct CastArrow;

#[derive(Default, Resource)]
pub(crate) struct ReticleShadow(bool);

#[derive(Component)]
pub(crate) struct ArrowSurface;

pub(crate) fn spawn_arrow(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    textures: Res<crate::art_textures::PropTextures>,
) {
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 0.82, 0.18, 0.7),
        base_color_texture: Some(textures.brass.clone()),
        metallic: 0.22,
        perceptual_roughness: 0.42,
        reflectance: 0.55,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let arrow_material = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.7),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let outline_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.012, 0.014, 0.022, 0.105),
        unlit: true,
        cull_mode: Some(bevy::render::render_resource::Face::Front),
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    // A shallow extruded arrow remains readable from the shoulder camera.
    let outline = [
        [-0.18, 0.0, -0.38],
        [0.18, 0.0, -0.38],
        [0.18, 0.0, -4.4],
        [0.64, 0.0, -4.4],
        [0.0, 0.0, -6.7],
        [-0.64, 0.0, -4.4],
        [-0.18, 0.0, -4.4],
    ];
    let mut vertices = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    for height in [0.0, 0.06] {
        for point in outline {
            vertices.push([point[0], height, point[2]]);
            normals.push([0.0, 1.0, 0.0]);
        }
    }
    indices.extend([7, 8, 9, 7, 9, 13, 13, 9, 10, 13, 10, 12, 12, 10, 11]);
    for index in 0..7_u32 {
        let next = (index + 1) % 7;
        indices.extend([index, next, next + 7, index, next + 7, index + 7]);
    }
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, arrow_gradient([1.0, 0.82, 0.18]))
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices));
    let arrow = meshes.add(mesh);
    // The cone and shaft share an axis, with the tip pointing down the aim ray.
    let nose = meshes.add(Cone::new(0.23, 1.35));
    let shaft = meshes.add(Cylinder::new(0.10, 1.45));
    use crate::cel_shading::CelShade;
    commands
        .spawn((
            CastArrow,
            Transform::default(),
            Visibility::Hidden,
            crate::cel_shading::CelShadeInk(outline_material),
        ))
        .cel_shade()
        .with_children(|parent| {
            parent.spawn((
                ArrowSurface,
                Mesh3d(arrow),
                MeshMaterial3d(arrow_material),
                NotShadowCaster,
            ));
            for (shape, transform) in [
                (
                    nose,
                    Transform::from_xyz(0.0, 0.72, -4.0)
                        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                ),
                (
                    shaft,
                    Transform::from_xyz(0.0, 0.72, -2.60)
                        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                ),
            ] {
                parent.spawn((Mesh3d(shape), MeshMaterial3d(material.clone()), transform));
            }
        });
}

fn arrow_gradient(color: [f32; 3]) -> Vec<[f32; 4]> {
    let along = [0.0_f32, 0.0, 0.64, 0.64, 1.0, 0.64, 0.64];
    along
        .into_iter()
        .cycle()
        .take(14)
        .map(|t| {
            [
                1.0 + (color[0] - 1.0) * t,
                1.0 + (color[1] - 1.0) * t,
                1.0 + (color[2] - 1.0) * t,
                1.0,
            ]
        })
        .collect()
}

pub(crate) fn position_arrow(
    game: Res<Game>,
    input: Res<PlayerInput>,
    look: Res<ShoulderLook>,
    screen: Res<State<crate::menu::Screen>>,
    settings: Res<crate::settings::ClientSettings>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    child_materials: Query<(
        &MeshMaterial3d<StandardMaterial>,
        &Mesh3d,
        Has<ArrowSurface>,
    )>,
    seats: Option<Res<crate::script::ScriptSeats>>,
    shadow: Res<ReticleShadow>,
    mut arrows: Query<
        (
            &mut Transform,
            &mut Visibility,
            &Children,
            &crate::cel_shading::CelShadeInk,
        ),
        With<CastArrow>,
    >,
) {
    let Ok((mut transform, mut visibility, children, ink)) = arrows.single_mut() else {
        return;
    };
    if settings.is_changed() || shadow.is_changed() {
        if let Some(mut material) = materials.get_mut(&ink.0) {
            material.base_color = Color::srgba(
                0.012,
                0.014,
                0.022,
                settings.values().reticle_opacity * 0.15,
            );
        }
        for child in children {
            if let Ok((handle, mesh, arrow)) = child_materials.get(*child) {
                let [red, green, blue] = settings.values().reticle_color;
                let opacity = settings.values().reticle_opacity;
                if let Some(mut material) = materials.get_mut(&handle.0) {
                    material.base_color = if arrow {
                        Color::srgba(1.0, 1.0, 1.0, opacity)
                    } else {
                        Color::srgba(red, green, blue, opacity)
                    };
                }
                if arrow && let Some(mut mesh) = meshes.get_mut(&mesh.0) {
                    mesh.insert_attribute(
                        Mesh::ATTRIBUTE_COLOR,
                        arrow_gradient([red, green, blue]),
                    );
                }
            }
        }
    }
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.viewed(&game.0));
    let controlled = seats
        .as_ref()
        .is_none_or(|seats| seats.controlled(&game.0).instance == hero.instance);
    if *screen.get() != crate::menu::Screen::Playing
        || input.placement.is_none()
        || !look.captured
        || !controlled
        || settings.values().reticle_style != crate::settings::ReticleStyle::ThreeDimensional
    {
        *visibility = Visibility::Hidden;
        return;
    }
    let position = Vec3::from_array(hero.position.to_array());
    let target = aim_at_position(&game.0, position, &look).point;
    let direction = (Vec3::from_array(target.to_array()) - position)
        .with_y(0.0)
        .normalize_or_zero();
    if direction == Vec3::ZERO {
        *visibility = Visibility::Hidden;
        return;
    }
    let ground = game
        .0
        .terrain()
        .ground_point(position.to_array().into(), game.0.shortcut_active())
        .map(|point| Vec3::from_array(point.to_array()))
        .unwrap_or(position - Vec3::Y);
    transform.translation = ground + direction * 0.65 + Vec3::Y * 0.18;
    transform.rotation = Quat::from_rotation_arc(Vec3::NEG_Z, direction);
    *visibility = Visibility::Visible;
}

pub(crate) fn update_reticle_shadow(
    arrows: Query<(Entity, &Transform, &Visibility), With<CastArrow>>,
    parents: Query<&ChildOf>,
    lights: Query<&GlobalTransform, With<DirectionalLight>>,
    noncasters: Query<(), With<NotShadowCaster>>,
    mut ray: bevy::picking::mesh_picking::ray_cast::MeshRayCast,
    time: Res<Time>,
    mut next_check: Local<f32>,
    mut shadow: ResMut<ReticleShadow>,
) {
    use crate::shadow_query::ShadowQuery;
    if time.elapsed_secs() < *next_check {
        return;
    }
    *next_check = time.elapsed_secs() + 0.25;
    let Ok((arrow, transform, visibility)) = arrows.single() else {
        return;
    };
    if *visibility == Visibility::Hidden {
        return;
    }
    let toward_light = lights.iter().next().map_or(Vec3::Y, |light| *light.back());
    let point = transform.translation + transform.rotation * Vec3::new(0.0, 0.35, -3.9);
    let blocked = ray.is_shadowed(point, toward_light, 35.0, &|entity| {
        if noncasters.contains(entity) {
            return false;
        }
        let mut current = Some(entity);
        while let Some(id) = current {
            if id == arrow {
                return false;
            }
            current = parents.get(id).ok().map(ChildOf::parent);
        }
        true
    });
    if shadow.0 != blocked {
        shadow.0 = blocked;
    }
}

pub(crate) fn present(
    game: Res<Game>,
    input: Res<PlayerInput>,
    look: Res<ShoulderLook>,
    previous: Res<PreviousPositions>,
    fixed: Res<Time<Fixed>>,
    settings: Res<crate::settings::ClientSettings>,
    mut gizmos: Gizmos,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    let game = &game.0;
    let bridge = game.shortcut_active();
    let before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    if !game.hero_hidden_in_bush(game.hero.team, &game.enemy)
        && let Some(windup) = game.basic_windup(game.enemy.team, before_tick)
    {
        let origin = previous.enemy.lerp(
            Vec3::from_array(game.enemy.position.to_array()),
            fixed.overstep_fraction(),
        );
        draw_enemy_windup(&mut gizmos, game.terrain(), origin, windup, bridge);
    }
    let hero = seats
        .as_ref()
        .map_or(&game.hero, |seats| seats.viewed(game));
    let alpha = fixed.overstep_fraction();
    let position = if hero.instance == game.hero.instance {
        previous
            .hero
            .lerp(Vec3::from_array(hero.position.to_array()), alpha)
    } else {
        render_hero_position(hero, alpha)
    };
    for other in game
        .visible_heroes(hero.team)
        .filter(|other| other.instance != hero.instance)
    {
        if let Some(cast) = game
            .cast_view_for(other.instance, before_tick)
            .filter(|cast| cast.windup)
        {
            let origin = render_hero_position(other, alpha);
            draw_charge(
                &mut gizmos,
                game.terrain(),
                origin,
                other.definition.id,
                cast,
                bridge,
            );
        }
    }
    if input.placement.is_some()
        && look.captured
        && settings.values().reticle_style == crate::settings::ReticleStyle::FloorLine
        && seats
            .as_ref()
            .is_none_or(|seats| seats.controlled(game).instance == hero.instance)
    {
        let target = Vec3::from_array(aim_at_position(game, position, &look).point.to_array());
        let offset = (target - position).with_y(0.0).clamp_length_max(16.5);
        let direction = offset.normalize_or_zero();
        let ground = |point: Vec3| {
            game.terrain()
                .ground_point(point.to_array().into(), bridge)
                .map(|point| Vec3::from_array(point.to_array()) + Vec3::Y * 0.18)
        };
        let [r, g, b] = settings.values().reticle_color;
        let color = Color::srgba(r, g, b, settings.values().reticle_opacity);
        let mut previous = ground(position);
        for step in 1..=32 {
            let next = ground(position + offset * (step as f32 / 32.0));
            if let (Some(from), Some(to)) = (previous, next) {
                gizmos.line(from, to, color);
            }
            previous = next;
        }
        if let Some(end) = previous {
            let side = Vec3::Y.cross(direction);
            gizmos.line(end, end - direction * 0.7 + side * 0.4, color);
            gizmos.line(end, end - direction * 0.7 - side * 0.4, color);
        }
    }
    if let Some(cast) = game
        .cast_view_for(hero.instance, before_tick)
        .filter(|cast| cast.windup)
    {
        if let Some(placement) = cast.ground {
            let color = if placement.ready {
                Color::srgb(0.82, 0.57, 1.0)
            } else {
                Color::srgb(0.99, 0.41, 0.24)
            };
            draw_placement(&mut gizmos, game, cast.ability, placement, color, position);
            placement_ring(
                &mut gizmos,
                game,
                cast.ability,
                Vec3::from_array(placement.center.to_array()),
                placement.radius * (1.0 - 0.78 * cast.pose),
                color,
            );
        }
        draw_charge(
            &mut gizmos,
            game.terrain(),
            position,
            hero.definition.id,
            cast,
            bridge,
        );
    } else if let Some(ability) = input.placement.filter(|_| look.captured)
        && seats
            .as_ref()
            .is_none_or(|seats| seats.controlled(game).instance == hero.instance)
        && let Some(placement) = game.preview_placement_for(
            hero.instance,
            ability,
            aim_at_position(game, position, &look).point,
        )
    {
        let color = if placement.ready {
            Color::srgb(0.52, 0.89, 1.0)
        } else {
            Color::srgb(0.99, 0.41, 0.24)
        };
        draw_placement(&mut gizmos, game, ability, placement, color, position);
    }
}

fn draw_enemy_windup(
    gizmos: &mut Gizmos,
    terrain: &Terrain,
    origin: Vec3,
    windup: BasicWindupView,
    bridge: bool,
) {
    let aim = Vec3::from_array(windup.direction.to_array());
    let end = origin + aim * (1.0 + 1.3 * windup.progress);
    let clear = terrain
        .sphere_cast_in_match(origin.to_array(), end.to_array(), PROJECTILE_RADIUS, bridge)
        .unwrap_or(1.0);
    let tip = origin.lerp(end, clear);
    let charge = origin.lerp(tip, 0.42);
    let color = Color::srgba(1.0, 0.42 + 0.37 * windup.progress, 0.16, 0.85);
    gizmos.line(charge, tip, color);
    let rotation = Quat::from_rotation_arc(Vec3::Z, aim);
    gizmos.circle(
        Isometry3d::new(charge, rotation),
        0.27 - 0.15 * windup.progress,
        color,
    );
    for offset in [-0.24_f32, 0.24] {
        let side = rotation * Vec3::X * offset * (1.0 - 0.55 * windup.progress);
        gizmos.line(charge + side, tip, color.with_alpha(0.65));
    }
}

fn draw_placement(
    gizmos: &mut Gizmos,
    game: &MatchState,
    ability: AbilityId,
    placement: PlacementPreview,
    color: Color,
    origin: Vec3,
) {
    let center = Vec3::from_array(placement.center.to_array());
    placement_ring(gizmos, game, ability, center, placement.radius, color);
    gizmos.line(center + Vec3::Y * 0.035, center + Vec3::Y * 0.25, color);
    if ability == AbilityId::IoneArcingOrb {
        gizmos.linestrip(
            MatchState::orb_preview_path_from(origin.to_array().into(), placement.center)
                .map(|point| Vec3::from_array(point.to_array())),
            color.with_alpha(0.72),
        );
    }
}

fn placement_ring(
    gizmos: &mut Gizmos,
    game: &MatchState,
    ability: AbilityId,
    center: Vec3,
    radius: f32,
    color: Color,
) {
    if matches!(
        ability,
        AbilityId::IoneGroundSlow | AbilityId::IoneStormZone
    ) {
        zone_ring(gizmos, game, center, radius, color);
    } else {
        ground_ring(
            gizmos,
            game.terrain(),
            center,
            radius,
            color,
            game.shortcut_active(),
        );
    }
}

fn zone_ring(gizmos: &mut Gizmos, game: &MatchState, center: Vec3, radius: f32, color: Color) {
    gizmos.linestrip(
        (0..=36).map(|segment| {
            let angle = segment as f32 * std::f32::consts::TAU / 36.0;
            let edge = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius;
            zone_marker(game, center, edge)
        }),
        color,
    );
}

fn zone_marker(game: &MatchState, center: Vec3, edge: Vec3) -> Vec3 {
    Vec3::from_array(game.zone_reach(center.to_array(), edge.to_array())) + Vec3::Y * 0.07
}

fn draw_charge(
    gizmos: &mut Gizmos,
    terrain: &Terrain,
    hero: Vec3,
    id: HeroId,
    cast: CastView,
    bridge: bool,
) {
    let [red, green, blue] = match id {
        HeroId::Brann => [1.0, 0.62, 0.30],
        HeroId::Sable => [0.58, 1.0, 0.67],
        HeroId::Ione => [0.77, 0.55, 1.0],
        HeroId::Pip => [0.35, 1.0, 0.78],
        HeroId::Kestral => [0.18, 0.92, 0.84],
        HeroId::Vesper => [0.95, 0.78, 0.34],
    };
    let color = Color::srgba(red, green, blue, 0.42 + 0.58 * cast.pose);
    let ease = cast.pose * cast.pose * (3.0 - 2.0 * cast.pose);
    let center = hero + Vec3::Y * (0.1 + 0.45 * ease);
    let vertical = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for ring in 0..2 {
        let height = ring as f32 * 0.22;
        gizmos.circle(
            Isometry3d::new(center + Vec3::Y * height, vertical),
            0.4 + 0.25 * ease + ring as f32 * 0.12,
            color.with_alpha(0.28 + 0.25 * ease),
        );
    }
    for spark in 0..6 {
        let angle = spark as f32 * std::f32::consts::TAU / 6.0 + cast.pose * 2.4;
        let radial = Vec3::new(angle.cos(), 0.0, angle.sin());
        let from = center + radial * (0.9 - 0.4 * ease);
        let to = center + radial * (0.7 - 0.35 * ease) + Vec3::Y * 0.18;
        gizmos.line(from, to, color);
    }
    if matches!(
        cast.ability,
        AbilityId::BrannShockwave | AbilityId::SableVolley | AbilityId::IoneStormZone
    ) {
        // Rising, rotating streaks make the crescendo legible from both teams.
        for strand in 0..3 {
            let phase = strand as f32 * std::f32::consts::TAU / 3.0 + ease * 2.8;
            gizmos.linestrip(
                (0..=12).map(|step| {
                    let t = step as f32 / 12.0;
                    let angle = phase + t * 2.4;
                    let radius = 0.65 + 0.25 * t + 0.15 * ease;
                    hero + Vec3::new(
                        angle.cos() * radius,
                        -0.55 + t * (1.8 + ease * 0.5),
                        angle.sin() * radius,
                    )
                }),
                color.with_alpha(0.35 + ease * 0.4),
            );
        }
    }
    match cast.ability {
        AbilityId::BrannGuardStance | AbilityId::IoneShield => {
            let horizontal = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            let ring = hero + Vec3::Y * (0.85 * cast.pose - 0.6);
            gizmos.circle(Isometry3d::new(ring, horizontal), 0.8, color);
        }
        AbilityId::BrannShockwave => {
            ground_ring(
                gizmos,
                terrain,
                hero - Vec3::Y,
                0.75 + 1.35 * cast.pose,
                color,
                bridge,
            );
        }
        AbilityId::SableVolley | AbilityId::SablePiercingShot | AbilityId::SableSnaringLine => {
            let aim = Vec3::from_array(cast.direction.to_array());
            let muzzle = hero + aim * 0.45;
            let spread: &[f32] = if cast.ability == AbilityId::SableVolley {
                &[-0.24, -0.12, 0.0, 0.12, 0.24]
            } else {
                &[0.0]
            };
            for &yaw in spread {
                let end = muzzle + Quat::from_rotation_y(yaw) * aim * (1.0 + cast.pose);
                let fraction = terrain
                    .sphere_cast_in_match(muzzle.to_array(), end.to_array(), 0.03, bridge)
                    .unwrap_or(1.0);
                gizmos.line(muzzle, muzzle.lerp(end, fraction), color);
            }
        }
        _ => {}
    }
}

pub(crate) fn ground_ring(
    gizmos: &mut Gizmos,
    terrain: &Terrain,
    center: Vec3,
    radius: f32,
    color: Color,
    bridge: bool,
) {
    let mut last = None;
    for index in 0..=48 {
        let angle = index as f32 * std::f32::consts::TAU / 48.0;
        let point = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius;
        let from = point + Vec3::Y * 0.85;
        let end = point - Vec3::Y * 0.85;
        let hit = terrain
            .sphere_cast_in_match(from.to_array(), end.to_array(), 0.01, bridge)
            .map(|fraction| from.lerp(end, fraction) + Vec3::Y * 0.04);
        if let (Some(start), Some(end)) = (last, hit) {
            gizmos.line(start, end, color);
        }
        last = hit;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_sparks_converge_and_remain_deterministic() {
        let (early, early_size) = spark_pose(0, 0.0, 0.0, Vec3::Z, Vec3::X);
        let (late, late_size) = spark_pose(0, 1.0, 0.0, Vec3::Z, Vec3::X);
        assert!(early.x > late.x);
        assert!(late_size > early_size);
        assert_eq!(spark_pose(0, 1.0, 0.0, Vec3::Z, Vec3::X), (late, late_size));
        assert_ne!(spark_pose(0, 1.0, 0.2, Vec3::Z, Vec3::X).0, late);
        for index in 0..SPARKS_PER_HERO {
            let (position, size) = spark_pose(index, 0.5, 10.0, Vec3::Z, Vec3::X);
            assert!(position.is_finite() && size.is_finite() && size > 0.0);
        }
    }
}
