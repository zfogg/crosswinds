use avian3d::prelude::*;
use bevy::{
    input::InputSystems,
    pbr::{DistanceFog, FogFalloff},
    post_process::bloom::Bloom,
    prelude::*,
};
use crosswinds_sim::{
    AbilityId, HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT, HERO_RESPAWN_SECONDS, HeroId,
    MatchCommand, MatchOutcome, MatchState, Team, Terrain,
};

mod avatar;
mod bindings;
mod deaths;
mod fireball;
mod hud;
mod impacts;
mod menu;
mod minimap;
mod minion_visual;
mod reticle;
mod scenery;
mod settings;
mod settings_menu;
mod shoulder;
mod sound;
use bindings::Control;
use menu::Screen;
use shoulder::ShoulderLook;

#[derive(Resource)]
struct Game(MatchState);

#[derive(Resource, Default)]
struct PlayerInput {
    movement: Vec3,
    facing: Vec3,
    pending: Vec<MatchCommand>,
    held_ground_slots: [bool; 4],
    placement: Option<AbilityId>,
}

#[derive(Resource)]
struct PreviousPositions {
    hero: Vec3,
    enemy: Vec3,
}

#[derive(Component)]
enum Actor {
    Player,
    Enemy,
}

#[derive(Component)]
struct PlayerCollider;
#[derive(Component)]
struct CameraRig;
#[derive(Component)]
struct MatchHud;
#[derive(Component)]
struct TowerVisual(usize);
#[derive(Component)]
struct ShortcutDeck;

fn main() {
    let settings = settings::ClientSettings::load();
    let game = MatchState::new(HeroId::Sable);
    let previous = positions(&game);
    let look = ShoulderLook::for_spawn(game.hero.facing.to_array());
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(settings.window()),
                ..default()
            }),
            PhysicsPlugins::default(),
            menu::MatchMenu,
            settings_menu::SettingsMenu,
            hud::CombatHud,
            impacts::DamageReadouts,
            minimap::Minimap,
            fireball::Fireballs,
            deaths::DeathFeedback,
            minion_visual::MinionVisuals,
        ))
        .insert_resource(settings)
        .insert_resource(ClearColor(Color::srgb(0.15, 0.25, 0.31)))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.64, 0.80, 0.98),
            brightness: 200.0,
            ..default()
        })
        .insert_resource(Game(game))
        .insert_resource(previous)
        .init_resource::<PlayerInput>()
        .init_resource::<shoulder::CameraShake>()
        .insert_resource(look)
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .add_systems(Startup, (setup, reticle::spawn_reticle, sound::load))
        .add_systems(
            PreUpdate,
            (shoulder::update_look, sample_input)
                .chain()
                .after(InputSystems)
                .run_if(in_state(Screen::Playing)),
        )
        .add_systems(
            Update,
            (
                present_actors,
                present_camera,
                present_bridge,
                present_zones,
                present_placement.run_if(in_state(Screen::Playing)),
                present_towers,
                avatar::animate_joints,
                scenery::animate_cores,
                reticle::update_reticle,
                shoulder::apply_shake
                    .after(present_camera)
                    .run_if(in_state(Screen::Playing)),
            ),
        )
        .add_systems(
            Update,
            (settings::select_display_mode, settings::apply_display_mode).chain(),
        )
        .add_systems(Last, settings::flush)
        .add_systems(
            OnEnter(Screen::Playing),
            (
                show_match_hud,
                shoulder::capture_cursor,
                shoulder::clear_shake,
            ),
        )
        .add_systems(OnExit(Screen::Playing), hide_match_hud)
        .add_systems(
            FixedUpdate,
            (tick, (sound::play, shoulder::record_shake))
                .chain()
                .run_if(in_state(Screen::Playing)),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let terrain = Terrain::gale_reach();
    commands.spawn((
        CameraRig,
        Camera3d::default(),
        Bloom {
            intensity: 0.11,
            ..Bloom::NATURAL
        },
        DistanceFog {
            color: Color::srgb(0.15, 0.25, 0.31),
            falloff: FogFalloff::Linear {
                start: 34.0,
                end: 117.0,
            },
            ..default()
        },
        coast_camera(terrain),
    ));
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.82, 0.66),
            illuminance: 13_500.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 12.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let island = materials.add(Color::srgb(0.13, 0.22, 0.25));
    let cover = materials.add(Color::srgb(0.20, 0.28, 0.30));
    spawn_towers(&mut commands, &mut meshes, &mut materials, terrain);
    scenery::build_coast(&mut commands, &mut meshes, &mut materials, terrain);
    let shortcut = terrain.shortcut();
    let [width, height, depth] = shortcut.size.to_array();
    commands.spawn((
        ShortcutDeck,
        Mesh3d(meshes.add(Cuboid::new(width, height, depth))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.17, 0.53, 0.63),
            emissive: LinearRgba::rgb(0.03, 0.66, 0.89),
            metallic: 0.45,
            ..default()
        })),
        Transform::from_translation(Vec3::from_array(shortcut.center.to_array()))
            .with_rotation(Quat::from_array(shortcut.rotation.to_array())),
        Visibility::Hidden,
    ));
    for deck in terrain.decks() {
        let [width, height, depth] = deck.size.to_array();
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(width, height, depth),
            Mesh3d(meshes.add(Cuboid::new(width, height, depth))),
            MeshMaterial3d(island.clone()),
            Transform::from_translation(Vec3::from_array(deck.center.to_array()))
                .with_rotation(Quat::from_array(deck.rotation.to_array())),
        ));
    }
    for solid in &terrain.cover {
        let [width, height, depth] = solid.size;
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(width, height, depth),
            Mesh3d(meshes.add(Cuboid::new(width, height, depth))),
            MeshMaterial3d(cover.clone()),
            Transform::from_translation(Vec3::from_array(solid.center)),
        ));
    }
    let lanes = [
        materials.add(Color::srgb(0.27, 0.32, 0.43)),
        materials.add(Color::srgb(0.41, 0.39, 0.29)),
        materials.add(Color::srgb(0.41, 0.26, 0.17)),
    ];
    for (i, lane) in lanes.iter().enumerate() {
        let route: Vec<_> = terrain
            .lane_route(i, Team::Tide)
            .map(|point| Vec3::from_array(point.to_array()))
            .collect();
        for edge in route.windows(2) {
            let delta = edge[1] - edge[0];
            let center = edge[0].lerp(edge[1], 0.5) + Vec3::Y * 0.03;
            let forward = delta.normalize_or_zero();
            let side = forward.cross(Vec3::Y).normalize_or_zero();
            let rotation = Quat::from_mat3(&Mat3::from_cols(forward, side.cross(forward), side));
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(delta.length(), 0.035, 2.4))),
                MeshMaterial3d(lane.clone()),
                Transform::from_translation(center).with_rotation(rotation),
            ));
        }
    }
    avatar::spawn_avatars(&mut commands, &mut meshes, &mut materials);
    commands.spawn((
        PlayerCollider,
        RigidBody::Kinematic,
        Collider::capsule(HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT),
        Transform::from_translation(Vec3::from_array(terrain.hero_spawn(Team::Tide).to_array())),
    ));
}

fn sample_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    look: Res<ShoulderLook>,
    game: Res<Game>,
    settings: Res<settings::ClientSettings>,
    mut input: ResMut<PlayerInput>,
) {
    if !look.captured {
        if look.hud_cursor {
            input.movement = Vec3::ZERO;
            input.held_ground_slots = [false; 4];
            input.placement = None;
        } else {
            *input = PlayerInput::default();
        }
        return;
    }
    let bindings = settings.bindings();
    let pressed = |control| f32::from(u8::from(bindings.get(control).pressed(&keys)));
    input.facing = look.heading() * Vec3::NEG_Z;
    input.movement = look.heading()
        * Vec3::new(
            pressed(Control::Right) - pressed(Control::Left),
            0.0,
            pressed(Control::Back) - pressed(Control::Forward),
        );
    input.placement = None;
    let mut casts = [None; 4];
    for (index, ability) in game
        .0
        .hero
        .definition
        .abilities
        .iter()
        .take(casts.len())
        .enumerate()
    {
        let slot = bindings.get(Control::Ability(index));
        let id = ability.id;
        let pressed = slot.just_pressed(&keys);
        if !id.uses_ground_target() {
            casts[index] = pressed.then_some(id);
            continue;
        }
        input.held_ground_slots[index] |= pressed;
        if input.held_ground_slots[index] && !slot.pressed(&keys) {
            input.held_ground_slots[index] = false;
            casts[index] = Some(id);
        } else if input.held_ground_slots[index] {
            input.placement = Some(id);
        }
    }
    let upgrades = [KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4];
    for (key, ability) in upgrades.into_iter().zip(&game.0.hero.definition.abilities) {
        if keys.just_pressed(key) {
            input.pending.push(MatchCommand::RankUp {
                ability: ability.id,
            });
        }
    }
    let mouse_attack = mouse.just_pressed(MouseButton::Left);
    let keyboard_attack = bindings.get(Control::Attack).just_pressed(&keys);
    if !mouse_attack && !keyboard_attack && casts.iter().all(Option::is_none) {
        return;
    }

    let target = aim_at_reticle(&game.0, &look);
    input.pending.push(MatchCommand::AimAt {
        point: target.point.to_array(),
    });
    if keyboard_attack || mouse_attack {
        input.pending.push(MatchCommand::BasicAttack);
    }
    for ability in casts.into_iter().flatten() {
        input.pending.push(MatchCommand::Cast { ability });
    }
}

fn present_placement(
    game: Res<Game>,
    input: Res<PlayerInput>,
    look: Res<ShoulderLook>,
    mut gizmos: Gizmos,
) {
    let Some(ability) = input.placement.filter(|_| look.captured) else {
        return;
    };
    let aim = aim_at_reticle(&game.0, &look).point;
    let Some(preview) = game.0.preview_placement(ability, aim) else {
        return;
    };
    let center = Vec3::from_array(preview.center.to_array());
    let tint = if preview.ready {
        Color::srgb(0.52, 0.89, 1.0)
    } else {
        Color::srgb(0.99, 0.41, 0.24)
    };
    let bridge = game.0.shortcut_active();
    let terrain = Terrain::gale_reach();
    let mut last = None;
    for index in 0..=48 {
        let angle = index as f32 * std::f32::consts::TAU / 48.0;
        let point = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * preview.radius;
        let from = point + Vec3::Y * 0.85;
        let end = point - Vec3::Y * 0.85;
        let hit = terrain
            .sphere_cast_in_match(from.to_array(), end.to_array(), 0.01, bridge)
            .map(|fraction| from.lerp(end, fraction) + Vec3::Y * 0.04);
        if let (Some(start), Some(end)) = (last, hit) {
            gizmos.line(start, end, tint);
        }
        last = hit;
    }
    gizmos.line(center + Vec3::Y * 0.035, center + Vec3::Y * 0.25, tint);
}

fn aim_at_reticle(game: &MatchState, look: &ShoulderLook) -> crosswinds_sim::AimContact {
    let origin = Vec3::from_array(game.hero.position.to_array());
    let camera = look.camera(origin, game.shortcut_active());
    game.aim_contact(
        camera.translation.to_array(),
        (camera.translation + *camera.forward() * 55.0).to_array(),
    )
}

fn positions(game: &MatchState) -> PreviousPositions {
    PreviousPositions {
        hero: Vec3::from_array(game.hero.position.to_array()),
        enemy: Vec3::from_array(game.enemy.position.to_array()),
    }
}

fn tick(
    time: Res<Time<Fixed>>,
    mut game: ResMut<Game>,
    mut input: ResMut<PlayerInput>,
    mut previous: ResMut<PreviousPositions>,
    mut collider: Query<&mut Transform, With<PlayerCollider>>,
    mut screen: ResMut<NextState<Screen>>,
) {
    *previous = positions(&game.0);
    game.0.tick(time.delta_secs());
    if game.0.outcome != MatchOutcome::InProgress {
        screen.set(Screen::Results);
        return;
    }
    game.0.apply_command(MatchCommand::Move {
        direction: input.movement.to_array(),
    });
    game.0.apply_command(MatchCommand::Face {
        direction: input.facing.to_array(),
    });
    for command in input.pending.drain(..) {
        game.0.apply_command(command);
    }
    if let Ok(mut transform) = collider.single_mut() {
        transform.translation = Vec3::from_array(game.0.hero.position.to_array());
    }
}

fn show_match_hud(mut hud: Query<&mut Visibility, With<MatchHud>>) {
    for mut visibility in &mut hud {
        *visibility = Visibility::Visible;
    }
}

fn hide_match_hud(mut hud: Query<&mut Visibility, With<MatchHud>>) {
    for mut visibility in &mut hud {
        *visibility = Visibility::Hidden;
    }
}

fn present_actors(
    time: Res<Time<Fixed>>,
    game: Res<Game>,
    previous: Res<PreviousPositions>,
    look: Res<ShoulderLook>,
    mut actors: Query<(&Actor, &avatar::Avatar, &mut Transform, &mut Visibility)>,
    mut standing_rotations: Local<[Quat; 2]>,
) {
    let current = positions(&game.0);
    let alpha = time.overstep_fraction();
    let seconds_before_tick = time
        .timestep()
        .saturating_sub(time.overstep())
        .as_secs_f32();
    let hero = previous.hero.lerp(current.hero, alpha);
    let enemy = previous.enemy.lerp(current.enemy, alpha);
    for (actor, avatar, mut transform, mut visibility) in &mut actors {
        let (state, index, position) = match actor {
            Actor::Player => (&game.0.hero, 0, hero),
            Actor::Enemy => (&game.0.enemy, 1, enemy),
        };
        visibility.set_if_neq(if avatar.0 == state.definition.id {
            Visibility::Inherited
        } else {
            Visibility::Hidden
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
            transform.rotation = standing_rotations[index]
                * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * fall);
            transform.translation.y -= 0.75 * fall;
            continue;
        }
        match actor {
            Actor::Player => {
                let windup = state.attack_pose(seconds_before_tick);
                transform.rotation = look.heading() * Quat::from_rotation_z(-windup * 0.35);
            }
            Actor::Enemy => {
                transform.look_to(Vec3::from_array(state.facing.to_array()), Vec3::Y);
            }
        }
        standing_rotations[index] = transform.rotation;
    }
}

fn coast_camera(terrain: &Terrain) -> Transform {
    let home = Vec3::from_array(terrain.core_position(Team::Tide).to_array());
    let heading = (-home).normalize();
    Transform::from_translation(home - heading * 13.0 + Vec3::new(0.0, 19.0, -18.0))
        .looking_at(home + heading * 26.0, Vec3::Y)
}

fn present_camera(
    screen: Res<State<Screen>>,
    time: Res<Time<Fixed>>,
    game: Res<Game>,
    previous: Res<PreviousPositions>,
    look: Res<ShoulderLook>,
    mut camera: Query<&mut Transform, With<CameraRig>>,
) {
    let Ok(mut transform) = camera.single_mut() else {
        return;
    };
    match screen.get() {
        Screen::Title | Screen::TitleSettings | Screen::Heroes => {
            *transform = coast_camera(Terrain::gale_reach());
        }
        Screen::Playing | Screen::Results => {
            let current = Vec3::from_array(game.0.hero.position.to_array());
            let hero = previous.hero.lerp(current, time.overstep_fraction());
            *transform = look.camera(hero, game.0.shortcut_active());
        }
        Screen::Paused | Screen::PauseSettings => {}
    }
}

fn spawn_towers(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    terrain: &Terrain,
) {
    let stone = materials.add(Color::srgb(0.12, 0.17, 0.20));
    let brass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.47, 0.31, 0.16),
        metallic: 0.5,
        perceptual_roughness: 0.52,
        ..default()
    });
    let lens = |team| {
        let (r, g, b) = match team {
            Team::Tide => (0.10, 0.70, 0.95),
            Team::Gale => (0.95, 0.24, 0.10),
        };
        StandardMaterial {
            base_color: Color::srgb(r, g, b),
            emissive: LinearRgba::rgb(r * 1.5, g * 1.5, b * 1.5),
            ..default()
        }
    };
    let tide = materials.add(lens(Team::Tide));
    let gale = materials.add(lens(Team::Gale));
    let base = meshes.add(Cylinder::new(0.7, 0.25));
    let column = meshes.add(Cuboid::new(0.58, 0.95, 0.58));
    let rim = meshes.add(Cylinder::new(0.58, 0.12));
    let prism = meshes.add(Cuboid::new(0.43, 0.43, 0.43));
    for (index, site) in terrain.towers.iter().enumerate() {
        let color = if site.team == Team::Tide {
            &tide
        } else {
            &gale
        };
        commands
            .spawn((
                TowerVisual(index),
                Transform::from_translation(Vec3::from_array(site.position)),
                Visibility::Inherited,
            ))
            .with_children(|tower| {
                for (mesh, material, height) in [
                    (&base, &stone, 0.125),
                    (&column, &stone, 0.68),
                    (&rim, &brass, 1.15),
                    (&rim, &brass, 0.29),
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
                        0.58,
                        0.78,
                        0.0,
                    )),
                ));
            });
    }
}

fn present_towers(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut visuals: Query<(&TowerVisual, &mut Visibility)>,
    mut gizmos: Gizmos,
) {
    for (index, mut visibility) in &mut visuals {
        let tower = &game.0.towers()[index.0];
        let alive = tower.health > 0.0;
        visibility.set_if_neq(if alive {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if !alive || *screen.get() != Screen::Playing {
            continue;
        }
        if let Some((target, buildup)) = tower.attack_telegraph() {
            gizmos.line(
                Vec3::from_array(tower.muzzle().to_array()),
                Vec3::from_array(target.to_array()),
                Color::srgba(1.0, 0.48 + 0.36 * buildup, 0.18, 0.24 + 0.66 * buildup),
            );
        }
        let range = tower.attack_range();
        let distance = tower.position.distance(game.0.hero.position);
        if tower.team != game.0.hero.team && distance < range + 2.5 {
            let center = Vec3::from_array(tower.position.to_array())
                - Vec3::Y * (crosswinds_sim::TOWER_RADIUS - 0.05);
            let fade = ((range + 2.5 - distance) / 2.5).clamp(0.0, 1.0);
            gizmos.circle(
                Isometry3d::new(center, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                range,
                Color::srgba(1.0, 0.52, 0.18, 0.68 * fade),
            );
        }
    }
}

fn present_zones(game: Res<Game>, mut gizmos: Gizmos) {
    for wave in game.0.shockwaves() {
        let center = Vec3::from_array(wave.origin.to_array()).with_y(0.12);
        let intensity = 1.0 - wave.radius / wave.max_radius;
        let bright = Color::srgba(1.0, 0.72, 0.34, 0.45 + 0.55 * intensity);
        let trace = Color::srgba(1.0, 0.28, 0.07, 0.55 * intensity);
        for (radius, color) in [
            (wave.radius, bright),
            ((wave.radius - 0.40).max(0.0), trace),
        ] {
            let contour = |segment: usize| {
                let angle = segment as f32 * std::f32::consts::TAU / 40.0;
                center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius
            };
            for segment in 0..40 {
                gizmos.line(contour(segment), contour(segment + 1), color);
            }
        }
    }
    for zone in game.0.zones() {
        let center = Vec3::from_array(zone.center.to_array()) + Vec3::Y * 0.09;
        let storm = zone.kind == crosswinds_sim::ZoneKind::Storm;
        let tint = if storm {
            Color::srgb(0.78, 0.45, 1.0)
        } else {
            Color::srgb(0.28, 0.90, 1.0)
        };
        let ring = |segment: usize| {
            let angle = segment as f32 * std::f32::consts::TAU / 36.0;
            center + Vec3::new(angle.cos(), 0.0, angle.sin()) * zone.radius
        };
        for i in 0..36 {
            gizmos.line(ring(i), ring(i + 1), tint);
        }
        if storm {
            let angle = game.0.time * 3.0;
            for offset in [0.0, 2.1, 4.2] {
                let spoke = Vec3::new((angle + offset).cos(), 0.0, (angle + offset).sin());
                gizmos.line(
                    center + spoke * zone.radius * 0.35,
                    center + spoke * zone.radius,
                    tint,
                );
            }
        }
    }
}

fn present_bridge(
    game: Res<Game>,
    mut meshes: Query<&mut Visibility, With<ShortcutDeck>>,
    mut gizmos: Gizmos,
) {
    let site = &Terrain::gale_reach().anchor;
    let anchor = Vec3::from_array(site.position) + Vec3::Y * 0.075;
    let open = game.0.anchor.is_open();
    let color = if open {
        Color::srgb(0.25, 0.85, 1.0)
    } else {
        Color::srgb(1.0, 0.65, 0.25)
    };
    let ring = |segment| {
        let angle = segment as f32 * std::f32::consts::TAU / 24.0;
        anchor + Vec3::new(angle.cos(), 0.0, angle.sin()) * site.radius
    };
    for i in 0..24 {
        gizmos.line(ring(i), ring(i + 1), color);
    }
    for mut visible in &mut meshes {
        visible.set_if_neq(if game.0.shortcut_active() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod input_tests {
    use std::time::Duration;

    use bevy::{
        input::{
            ButtonState, InputPlugin,
            keyboard::{Key, KeyboardInput},
            mouse::MouseButtonInput,
        },
        time::TimeUpdateStrategy,
        window::{CursorGrabMode, CursorOptions, PrimaryWindow},
    };

    use super::*;

    #[test]
    fn match_input_uses_rebound_movement_and_ability_keys() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        let mut settings = settings::ClientSettings::default();
        settings.rebind(
            Control::Forward,
            bindings::KeyBinding::from_key(KeyCode::KeyE).unwrap(),
        );
        settings.rebind(
            Control::Ability(0),
            bindings::KeyBinding::from_key(KeyCode::KeyQ).unwrap(),
        );
        app.insert_resource(look)
            .insert_resource(settings)
            .insert_resource(Game(MatchState::new(HeroId::Sable)))
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyE);
        keys.press(KeyCode::KeyQ);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert!(input.movement.x > 0.99);
        assert!(input.pending.iter().any(|command| matches!(
            command,
            MatchCommand::Cast {
                ability: AbilityId::SablePiercingShot
            }
        )));
    }

    #[test]
    fn ground_skill_waits_for_release_while_the_preview_is_held() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        app.insert_resource(look)
            .insert_resource(Game(MatchState::new(HeroId::Ione)))
            .init_resource::<settings::ClientSettings>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit2);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.placement, Some(AbilityId::IoneGroundSlow));
        assert!(input.pending.is_empty());

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::Digit2);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.placement, None);
        assert!(matches!(
            input.pending.as_slice(),
            [
                MatchCommand::AimAt { .. },
                MatchCommand::Cast {
                    ability: AbilityId::IoneGroundSlow
                }
            ]
        ));
    }

    #[test]
    fn focused_match_accepts_first_click_and_both_number_rows() {
        let game = MatchState::new(HeroId::Sable);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                17,
            )))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<settings::ClientSettings>()
            .init_resource::<ShoulderLook>()
            .init_resource::<PlayerInput>()
            .init_resource::<NextState<Screen>>()
            .add_systems(
                PreUpdate,
                (shoulder::update_look, sample_input)
                    .chain()
                    .after(InputSystems),
            )
            .add_systems(FixedUpdate, tick);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution: (1280, 720).into(),
                    ..default()
                },
                CursorOptions::default(),
                PrimaryWindow,
            ))
            .id();
        app.update();
        let game_window = app.world().get::<Window>(window).unwrap();
        assert_eq!(
            game_window.physical_cursor_position(),
            Some(Vec2::new(640.0, 360.0))
        );
        assert_eq!(
            app.world().get::<CursorOptions>(window).unwrap().grab_mode,
            if cfg!(windows) {
                CursorGrabMode::Confined
            } else {
                CursorGrabMode::Locked
            }
        );

        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window,
        });
        app.update();
        assert!(
            app.world()
                .resource::<Game>()
                .0
                .attack_windup_fraction()
                .is_some()
        );
        for (key_code, label, ability) in [
            (KeyCode::Digit1, "1", AbilityId::SablePiercingShot),
            (KeyCode::Numpad2, "2", AbilityId::SableSidestep),
        ] {
            for _ in 0..40 {
                app.update();
            }
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: Key::Character(label.into()),
                state: ButtonState::Pressed,
                text: Some(label.into()),
                repeat: false,
                window,
            });
            app.update();
            let view = app.world().resource::<Game>().0.cast_view(0.0).unwrap();
            assert_eq!(view.ability, ability);
            assert!(view.windup);
        }
        for _ in 0..25 {
            app.update();
        }
        let game = &app.world().resource::<Game>().0;
        assert!(
            game.hero
                .abilities()
                .take(2)
                .all(|(_, state)| state.cooldown > 0.0)
        );

        {
            let mut game_window = app.world_mut().get_mut::<Window>(window).unwrap();
            game_window.focused = false;
            game_window.set_physical_cursor_position(None);
        }
        app.update();
        assert!(
            app.world()
                .get::<Window>(window)
                .unwrap()
                .physical_cursor_position()
                .is_none()
        );
        assert!(app.world().get::<CursorOptions>(window).unwrap().visible);
        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        app.update();
        assert_eq!(
            app.world()
                .get::<Window>(window)
                .unwrap()
                .physical_cursor_position(),
            Some(Vec2::new(640.0, 360.0))
        );
    }
}
