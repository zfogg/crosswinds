use crate::*;

#[derive(Clone, Copy, Component, Eq, PartialEq, Hash)]
pub(crate) enum Actor {
    Player,
    Enemy,
    Remote(crosswinds_sim::HeroInstanceId),
}

#[derive(Component)]
pub(crate) struct CameraRig;
#[derive(Component)]
pub(crate) struct MatchHud;
#[derive(Component)]
pub(crate) struct TowerVisual(pub(crate) usize, pub(crate) scenery::MapLayer);

pub(crate) fn show_match_hud(mut hud: Query<&mut Visibility, With<MatchHud>>) {
    for mut visibility in &mut hud {
        *visibility = Visibility::Visible;
    }
}

pub(crate) fn hide_match_hud(mut hud: Query<&mut Visibility, With<MatchHud>>) {
    for mut visibility in &mut hud {
        *visibility = Visibility::Hidden;
    }
}

pub(crate) fn present_actors(
    (time, game): (Res<Time<Fixed>>, Res<Game>),
    previous: Res<PreviousPositions>,
    look: Res<ShoulderLook>,
    camera: Query<&Transform, (With<CameraRig>, Without<Actor>)>,
    online: Option<Res<net::Online>>,
    director: Option<Res<script::DirectorMode>>,
    spectator: Option<Res<spectator::SpectatorState>>,
    view: role_camera::CameraView,
    mut actors: Query<(
        &Actor,
        &avatar::Avatar,
        Has<avatar::MatchAvatar>,
        &mut Transform,
        &mut Visibility,
    )>,
    mut standing_rotations: Local<std::collections::HashMap<Actor, Quat>>,
) {
    let current = positions(&game.0);
    let alpha = time.overstep_fraction();
    let seconds_before_tick = time
        .timestep()
        .saturating_sub(time.overstep())
        .as_secs_f32();
    let hero = previous.hero.lerp(current.hero, alpha);
    let enemy = previous.enemy.lerp(current.enemy, alpha);
    let viewed = view.subject(&game.0);
    let viewed_position = if viewed.instance_id() == game.0.hero.instance {
        hero
    } else {
        render_hero_position(viewed, alpha)
    };
    let close_to_hero = camera.single().is_ok_and(|camera| {
        camera
            .translation
            .distance_squared(viewed_position + Vec3::Y * shoulder::CAMERA_FOCUS_HEIGHT)
            < 1.15_f32.powi(2)
    });
    let online = online.is_some_and(|session| session.round.is_some());
    for (&actor, avatar, dynamic, mut transform, mut visibility) in &mut actors {
        if dynamic != (online || matches!(actor, Actor::Remote(_))) {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let (state, position) = match actor {
            Actor::Player => (&game.0.hero, hero),
            Actor::Enemy => (&game.0.enemy, enemy),
            Actor::Remote(id) => {
                let Some(state) = game.0.hero_instance(id) else {
                    visibility.set_if_neq(Visibility::Hidden);
                    continue;
                };
                (state, render_hero_position(state, alpha))
            }
        };
        let hidden_by_vision = if let Some(spec) = spectator.as_deref().filter(|s| s.active) {
            spec.fog_team()
                .is_some_and(|team| game.0.hero_unseen_by(team, state))
        } else {
            game.0.hero_unseen_by(game.0.hero.team, state)
        };
        let hide_avatar = avatar.0 != state.definition.id
            || hidden_by_vision
            || (close_to_hero && viewed.instance_id() == state.instance);
        visibility.set_if_neq(if hide_avatar {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        if avatar.0 != state.definition.id {
            continue;
        }
        transform.translation = position;
        if state.health <= 0.0 {
            let elapsed = HERO_RESPAWN_SECONDS
                - state.respawn_time_remaining(game.0.time)
                - seconds_before_tick;
            let fall = (elapsed / 0.68).clamp(0.0, 1.0).powi(2);
            transform.rotation = standing_rotations
                .get(&actor)
                .copied()
                .unwrap_or(Quat::IDENTITY)
                * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * fall);
            transform.translation.y -= 0.75 * fall;
            continue;
        }
        match actor {
            Actor::Player => {
                let local_look = view
                    .seats
                    .as_ref()
                    .map(|seats| seats.look_for(&game.0, state, &look));
                let look = local_look.as_ref().unwrap_or(&look);
                let heading = if director.is_some() {
                    Transform::IDENTITY
                        .looking_to(Vec3::from_array(state.facing.to_array()), Vec3::Y)
                        .rotation
                } else {
                    look.heading()
                };
                let windup = state.attack_pose(seconds_before_tick);
                let (heading, lean) = game.0.cast_view(seconds_before_tick).map_or(
                    (
                        heading,
                        if state.definition.id == crosswinds_sim::HeroId::Pip {
                            0.0
                        } else {
                            windup * 0.35
                        },
                    ),
                    |cast| {
                        let aim = Vec3::from_array(cast.direction.to_array()).with_y(0.0);
                        let aim_heading = aim.try_normalize().map_or(heading, |aim| {
                            Transform::IDENTITY.looking_to(aim, Vec3::Y).rotation
                        });
                        (heading.slerp(aim_heading, cast.pose), 0.24 * cast.pose)
                    },
                );
                transform.rotation = heading * Quat::from_rotation_z(-lean);
            }
            Actor::Enemy => {
                let facing = Vec3::from_array(state.facing.to_array());
                if let Some(cast) = game.0.cast_view_for(state.instance, seconds_before_tick) {
                    let aim = Vec3::from_array(cast.direction.to_array()).with_y(0.0);
                    transform.look_to(aim.try_normalize().unwrap_or(facing), Vec3::Y);
                    transform.rotate_local_z(-0.25 * cast.pose);
                } else if let Some(windup) = game.0.basic_windup(state.team, seconds_before_tick) {
                    let aim = Vec3::from_array(windup.direction.to_array()).with_y(0.0);
                    let heading = aim.try_normalize().unwrap_or(facing);
                    transform.look_to(heading, Vec3::Y);
                    if state.definition.id != crosswinds_sim::HeroId::Pip {
                        transform.rotate_local_z(-0.25 * windup.progress);
                    }
                } else {
                    transform.look_to(facing, Vec3::Y);
                }
            }
            Actor::Remote(id) => {
                let facing = Vec3::from_array(state.facing.to_array());
                let cast = game.0.cast_view_for(id, 0.0);
                let direction = cast.map_or(facing, |cast| {
                    Vec3::from_array(cast.direction.to_array())
                        .with_y(0.0)
                        .normalize_or(facing)
                });
                transform.look_to(direction, Vec3::Y);
                if state.definition.id != crosswinds_sim::HeroId::Pip || cast.is_some() {
                    transform.rotate_local_z(
                        -0.25
                            * cast.map_or_else(
                                || state.attack_pose(seconds_before_tick),
                                |cast| cast.pose,
                            ),
                    );
                }
            }
        }
        if game.0.is_body_dashing(state.instance) {
            let movement =
                Vec3::from_array((state.position - state.previous_position()).to_array())
                    .with_y(0.0);
            let facing = Vec3::from_array(state.facing.to_array());
            transform.look_to(movement.try_normalize().unwrap_or(facing), Vec3::Y);
            transform.rotation *= Quat::from_rotation_x(0.28);
        } else if let Some(cast) = game.0.cast_view_for(state.instance, seconds_before_tick) {
            transform.rotation *= avatar::cast_body_pose(cast.ability, cast.pose, cast.windup);
        } else if state.definition.id == crosswinds_sim::HeroId::Pip {
            transform.rotation *= avatar::pip_basic_body_pose(
                state.attack_pose(seconds_before_tick),
                state.attack_serial,
            );
        } else if state.definition.id == crosswinds_sim::HeroId::Kestral {
            transform.rotation *= avatar::kestral_basic_body_pose(
                state.attack_pose(seconds_before_tick),
                state.attack_serial,
            );
        }
        standing_rotations.insert(actor, transform.rotation);
    }
}

pub(crate) fn render_hero_position(
    hero: &(impl crosswinds_sim::Player + ?Sized),
    alpha: f32,
) -> Vec3 {
    let old = Vec3::from_array(hero.previous_position().to_array());
    let current = Vec3::from_array(hero.position().to_array());
    if old.distance_squared(current) < 9.0 {
        old.lerp(current, alpha)
    } else {
        current
    }
}

pub(crate) fn camera_subject_position(
    game: &MatchState,
    hero: &(impl crosswinds_sim::Player + ?Sized),
    previous: &PreviousPositions,
    alpha: f32,
) -> Vec3 {
    if hero.instance_id() == game.hero.instance {
        previous
            .hero
            .lerp(Vec3::from_array(hero.position().to_array()), alpha)
    } else {
        render_hero_position(hero, alpha)
    }
}

pub(crate) fn coast_camera(terrain: &Terrain) -> Transform {
    let court = Vec3::from_array(terrain.anchor().position);
    Transform::from_translation(court + Vec3::new(-57.0, 121.0, 105.0))
        .looking_at(court + Vec3::new(15.0, 0.0, -18.0), Vec3::Y)
}

pub(crate) fn present_camera(
    view: role_camera::CameraView,
    time: Res<Time<Fixed>>,
    game: Res<Game>,
    previous: Res<PreviousPositions>,
    look: Res<ShoulderLook>,
    director: Option<Res<script::DirectorMode>>,
    script: Option<Res<script::ScriptInput>>,
    mut camera: Query<(&mut Transform, Option<&mut DistanceFog>), With<CameraRig>>,
    mut previous_subject: Local<Option<crosswinds_sim::HeroInstanceId>>,
) {
    let screen = &view.screen;
    let Ok((mut transform, fog)) = camera.single_mut() else {
        return;
    };
    if let Some(mut fog) = fog {
        let density =
            if scenery::MapLayer::current(&game, *screen.get()) == scenery::MapLayer::Arena {
                ARENA_HAZE_DENSITY
            } else {
                COAST_HAZE_DENSITY
            };
        if !matches!(fog.falloff, FogFalloff::ExponentialSquared { density: current } if current == density)
        {
            fog.falloff = FogFalloff::ExponentialSquared { density };
        }
    }
    match screen.get() {
        Screen::Exiting => {}
        Screen::Loading
        | Screen::LoadFailed
        | Screen::Title
        | Screen::TitleSettings(_)
        | Screen::Debug(menu::DebugOrigin::Title, _)
        | Screen::Leaderboard(_)
        | Screen::Social
        | Screen::CampaignQueue
        | Screen::OnlineRoom
        | Screen::Heroes => {
            *previous_subject = None;
            *transform = coast_camera(Terrain::gale_reach());
        }
        Screen::Playing
        | Screen::EscMenu
        | Screen::LeaveConfirm
        | Screen::MatchSettings(_)
        | Screen::Debug(menu::DebugOrigin::Match, _)
        | Screen::Debug(menu::DebugOrigin::Results, _)
        | Screen::Results
        | Screen::OnlineLoading => {
            let viewed = view.subject(&game.0);
            if *screen.get() == Screen::Playing
                && look.cursor_mode.is_hud()
                && *previous_subject == Some(viewed.instance_id())
            {
                return;
            }
            *previous_subject = Some(viewed.instance_id());
            let position =
                camera_subject_position(&game.0, viewed, &previous, time.overstep_fraction());
            let directed = director.is_some() && script.is_some_and(|script| script.active);
            let viewed_look = (!directed)
                .then(|| {
                    view.seats
                        .as_ref()
                        .map(|seats| seats.look_for(&game.0, viewed, &look))
                        .or_else(|| {
                            (viewed.instance_id() != game.0.hero.instance)
                                .then(|| ShoulderLook::for_spawn(viewed.facing().to_array()))
                        })
                })
                .flatten();
            *transform = viewed_look.as_ref().unwrap_or(&look).camera(
                game.0.terrain(),
                position,
                game.0.shortcut_active(),
            );
        }
    }
}

pub(crate) fn spawn_towers(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    textures: &art_textures::PropTextures,
    maps: [(&Terrain, Entity, scenery::MapLayer); 2],
) {
    let marking = materials.add(structure_markings::material());
    let stone = materials.add(StandardMaterial {
        base_color_texture: Some(textures.stone.clone()),
        perceptual_roughness: 0.76,
        ..default()
    });
    let brass = materials.add(StandardMaterial {
        base_color_texture: Some(textures.brass.clone()),
        metallic: 0.12,
        perceptual_roughness: 0.52,
        ..default()
    });
    let tide = materials.add(scenery::structure_lens(textures, [0.10, 0.70, 0.95]));
    let gale = materials.add(scenery::structure_lens(textures, [0.95, 0.24, 0.10]));
    let base = meshes.add(scenery::profile_mesh(
        &[
            (0.0, 0.70),
            (0.075, 0.70),
            (0.12, 0.64),
            (0.19, 0.64),
            (0.24, 0.56),
            (0.27, 0.42),
            (0.27, 0.0),
        ],
        40,
    ));
    let column = meshes.add(scenery::profile_mesh(
        &[
            (0.0, 0.40),
            (0.06, 0.40),
            (0.13, 0.35),
            (0.24, 0.31),
            (0.62, 0.31),
            (0.75, 0.36),
            (0.84, 0.39),
            (0.92, 0.36),
            (0.92, 0.0),
        ],
        12,
    ));
    let rim = meshes.add(scenery::profile_mesh(
        &[
            (-0.065, 0.40),
            (-0.06, 0.51),
            (-0.025, 0.58),
            (0.025, 0.58),
            (0.065, 0.49),
            (0.065, 0.38),
        ],
        40,
    ));
    let band = meshes.add(
        Torus::new(0.312, 0.349)
            .mesh()
            .major_resolution(36)
            .minor_resolution(8),
    );
    let prism = meshes.add(scenery::crystal_mesh(Vec3::new(0.24, 0.30, 0.24)));
    for (index, (site, terrain, parent, layer)) in
        maps.into_iter().flat_map(|(terrain, parent, layer)| {
            terrain
                .towers
                .iter()
                .enumerate()
                .map(move |(index, site)| (index, (site, terrain, parent, layer)))
        })
    {
        let color = if site.team == Team::Tide {
            &tide
        } else {
            &gale
        };
        let center = Vec3::from_array(site.position);
        let boundary = meshes.add(structure_markings::tower_mark(
            terrain, center, site.range, site.team,
        ));
        commands
            .spawn((
                TowerVisual(index, layer),
                cel_shading::CelShadeRoot,
                ChildOf(parent),
                Transform::from_translation(center),
                Visibility::Inherited,
            ))
            .with_children(|tower| {
                tower.spawn((
                    Name::new("Tower attack boundary"),
                    Mesh3d(boundary),
                    MeshMaterial3d(marking.clone()),
                    Transform::IDENTITY,
                    bevy::light::NotShadowCaster,
                ));
                for (mesh, material, height) in [
                    (&base, &stone, 0.0),
                    (&column, &stone, 0.24),
                    (&rim, &brass, 1.15),
                    (&rim, &brass, 0.29),
                    (&band, &brass, 0.55),
                    (&band, &brass, 0.79),
                ] {
                    tower.spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(0.0, height, 0.0),
                    ));
                }
                tower.spawn((
                    Mesh3d(prism.clone()),
                    MeshMaterial3d(color.clone()),
                    Transform::from_xyz(0.0, 1.46, 0.0).with_rotation(Quat::from_euler(
                        EulerRot::XYZ,
                        0.29,
                        0.78,
                        0.0,
                    )),
                ));
            });
    }
}

pub(crate) fn present_towers(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut visuals: Query<(&TowerVisual, &mut Visibility)>,
    mut gizmos: Gizmos,
) {
    let active = scenery::MapLayer::current(&game, *screen.get());
    let simulated = scenery::MapLayer::for_game(&game);
    for (index, mut visibility) in &mut visuals {
        if index.1 != active {
            continue;
        }
        if active != simulated {
            visibility.set_if_neq(Visibility::Inherited);
            continue;
        }
        let Some(tower) = game.0.towers().get(index.0) else {
            continue;
        };
        let alive = tower.health > 0.0;
        visibility.set_if_neq(if alive {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if !alive || !screen.get().match_is_live() {
            continue;
        }
        if let Some((target, buildup)) = tower.attack_telegraph() {
            gizmos.line(
                Vec3::from_array(tower.muzzle().to_array()),
                Vec3::from_array(target.to_array()),
                Color::srgba(1.0, 0.48 + 0.36 * buildup, 0.18, 0.24 + 0.66 * buildup),
            );
        }
    }
}

pub(crate) fn present_shockwaves(game: Res<Game>, mut gizmos: Gizmos) {
    for wave in game.0.shockwaves() {
        let center = Vec3::from_array(wave.origin.to_array()) - Vec3::Y;
        let intensity = 1.0 - wave.radius / wave.max_radius;
        let bright = Color::srgba(1.0, 0.72, 0.34, 0.45 + 0.55 * intensity);
        let trace = Color::srgba(1.0, 0.28, 0.07, 0.55 * intensity);
        for (radius, color) in [(wave.radius, bright), (wave.radius - 0.40, trace)] {
            if radius > 0.0 {
                cast_visual::ground_ring(
                    &mut gizmos,
                    game.0.terrain(),
                    center,
                    radius,
                    color,
                    game.0.shortcut_active(),
                );
            }
        }
    }
}
