use avian3d::prelude::*;
use bevy::{input::InputSystems, prelude::*, window::PrimaryWindow};
use crosswinds_sim::{
    HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT, HeroId, MatchCommand, MatchState, Terrain,
};

mod reticle;
mod settings;

#[derive(Resource)]
struct Game(MatchState);

#[derive(Resource, Default)]
struct PlayerInput {
    movement: Vec3,
    pending: Vec<MatchCommand>,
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
struct HudText;

fn main() {
    let settings = settings::ClientSettings::load();
    let game = MatchState::new(HeroId::Sable);
    let previous = positions(&game);
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(settings.window()),
                ..default()
            }),
            PhysicsPlugins::default(),
        ))
        .insert_resource(settings)
        .insert_resource(Game(game))
        .insert_resource(previous)
        .init_resource::<PlayerInput>()
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .add_systems(Startup, (setup, reticle::spawn_reticle))
        .add_systems(PreUpdate, sample_input.after(InputSystems))
        .add_systems(
            Update,
            (
                present_actors,
                present_bolts,
                update_hud,
                reticle::update_reticle,
            ),
        )
        .add_systems(
            Update,
            (settings::select_display_mode, settings::apply_display_mode).chain(),
        )
        .add_systems(FixedUpdate, tick)
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        CameraRig,
        Camera3d::default(),
        Transform::from_xyz(-8.0, 12.0, 13.0).looking_at(Vec3::new(-8.0, 0.0, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 18_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 12.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let island = materials.add(Color::srgb(0.07, 0.16, 0.22));
    let cover = materials.add(Color::srgb(0.23, 0.29, 0.32));
    let terrain = Terrain::gale_reach();
    for (solid, material) in std::iter::once((&terrain.ground, &island))
        .chain(terrain.cover.iter().map(|solid| (solid, &cover)))
    {
        let [width, height, depth] = solid.size;
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(width, height, depth),
            Mesh3d(meshes.add(Cuboid::new(width, height, depth))),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(Vec3::from_array(solid.center)),
        ));
    }
    let lane = materials.add(Color::srgb(0.12, 0.28, 0.34));
    for z in [-7.0, 0.0, 7.0] {
        let width = if z == 0.0 { 28.0 } else { 42.0 };
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(width, 0.04, 3.8))),
            MeshMaterial3d(lane.clone()),
            Transform::from_xyz(0.0, 0.03, z),
        ));
    }
    let hero_mat = materials.add(Color::srgb(0.05, 0.65, 0.9));
    commands.spawn((
        Actor::Player,
        Mesh3d(meshes.add(Capsule3d::new(0.65, 1.4))),
        MeshMaterial3d(hero_mat),
        Transform::from_xyz(-8.0, 1.0, 0.0),
    ));
    commands.spawn((
        PlayerCollider,
        RigidBody::Kinematic,
        Collider::capsule(HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT),
        Transform::from_xyz(-8.0, 1.0, 0.0),
    ));
    let enemy_mat = materials.add(Color::srgb(0.9, 0.18, 0.25));
    commands.spawn((
        Actor::Enemy,
        Mesh3d(meshes.add(Capsule3d::new(0.65, 1.4))),
        MeshMaterial3d(enemy_mat),
        Transform::from_xyz(8.0, 1.0, 0.0),
    ));
    // Hero silhouettes are data-driven: adding a hero to the simulation roster automatically
    // gives the client a readable selection marker without another hard-coded branch.
    for (index, hero) in crosswinds_sim::HeroDefinition::roster().iter().enumerate() {
        let color = match hero.id {
            HeroId::Brann => Color::srgb(0.85, 0.45, 0.12),
            HeroId::Sable => Color::srgb(0.05, 0.65, 0.9),
            HeroId::Ione => Color::srgb(0.55, 0.25, 0.95),
        };
        commands.spawn((
            Mesh3d(meshes.add(Cylinder::new(0.45, 0.12))),
            MeshMaterial3d(materials.add(color)),
            Transform::from_xyz(-8.0 + index as f32 * 3.0, 0.08, -9.0),
        ));
    }
    commands.spawn((
        Text::new("CROSSWINDS // GALE REACH"),
        TextFont {
            font_size: bevy::text::FontSize::Px(22.0),
            ..default()
        },
        TextColor(Color::srgb(0.7, 0.9, 1.0)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(18.0),
            left: Val::Px(24.0),
            ..default()
        },
    ));
    commands.spawn((
        Text::new("Loading match telemetry..."),
        HudText,
        TextFont {
            font_size: bevy::text::FontSize::Px(16.0),
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(22.0),
            left: Val::Px(24.0),
            ..default()
        },
    ));
}

fn sample_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<CameraRig>>,
    game: Res<Game>,
    mut input: ResMut<PlayerInput>,
) {
    let pressed = |key| f32::from(u8::from(keys.pressed(key)));
    input.movement = Vec3::new(
        pressed(KeyCode::KeyD) - pressed(KeyCode::KeyA),
        0.0,
        pressed(KeyCode::KeyS) - pressed(KeyCode::KeyW),
    );
    let slots = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
    ];
    let mouse_attack = mouse.just_pressed(MouseButton::Left);
    let keyboard_attack = keys.just_pressed(KeyCode::Space);
    if !mouse_attack && !keyboard_attack && !slots.iter().any(|&key| keys.just_pressed(key)) {
        return;
    }

    let origin = Vec3::from_array(game.0.hero.position.to_array());
    let mut has_aim = false;
    if let (Ok(window), Ok((camera, transform))) = (window.single(), camera.single())
        && let Some((_, direction)) = reticle::cursor_aim(window, camera, transform, origin)
    {
        has_aim = true;
        input.pending.push(MatchCommand::Aim {
            direction: direction.to_array(),
        });
    }
    if keyboard_attack || (mouse_attack && has_aim) {
        input.pending.push(MatchCommand::BasicAttack);
    }
    for (key, &(ability, _)) in slots.into_iter().zip(&game.0.hero.definition.abilities) {
        if keys.just_pressed(key) {
            input.pending.push(MatchCommand::Cast { ability });
        }
    }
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
) {
    *previous = positions(&game.0);
    game.0.tick(time.delta_secs());
    game.0.apply_command(MatchCommand::Move {
        direction: input.movement.to_array(),
    });
    for command in input.pending.drain(..) {
        game.0.apply_command(command);
    }
    if let Ok(mut transform) = collider.single_mut() {
        transform.translation = Vec3::from_array(game.0.hero.position.to_array());
    }
}

fn present_actors(
    time: Res<Time<Fixed>>,
    game: Res<Game>,
    previous: Res<PreviousPositions>,
    mut actors: Query<(&Actor, &mut Transform)>,
    mut camera: Query<&mut Transform, (With<CameraRig>, Without<Actor>)>,
) {
    let current = positions(&game.0);
    let alpha = time.overstep_fraction();
    let hero = previous.hero.lerp(current.hero, alpha);
    let enemy = previous.enemy.lerp(current.enemy, alpha);
    for (actor, mut transform) in &mut actors {
        transform.translation = match actor {
            Actor::Player => {
                let windup = game.0.attack_windup_fraction().unwrap_or(0.0);
                transform.rotation = Quat::from_rotation_z(-windup * 0.35);
                hero
            }
            Actor::Enemy => enemy,
        };
    }
    if let Ok(mut transform) = camera.single_mut() {
        let focus = hero + Vec3::Y * 0.8;
        let boom = Vec3::new(0.0, 10.2, 14.0);
        let desired = focus + boom;
        let clearance = Terrain::gale_reach()
            .sphere_cast(focus.to_array(), desired.to_array(), 0.25)
            .map_or(1.0, |hit| (hit - 0.01).max(0.0));
        transform.translation = focus + boom * clearance;
        transform.look_to(-boom, Vec3::Y);
    }
}

fn present_bolts(game: Res<Game>, mut gizmos: Gizmos) {
    for position in game.0.bolt_positions() {
        let center = Vec3::from_array(position.to_array());
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            let radius = axis * 0.16;
            gizmos.line(
                center - radius,
                center + radius,
                Color::srgb(0.4, 0.95, 1.0),
            );
        }
    }
}

fn update_hud(mut labels: Query<&mut Text, With<HudText>>, game: Res<Game>) {
    let Ok(mut label) = labels.single_mut() else {
        return;
    };
    let hero = &game.0.hero;
    **label = format!(
        "{}  HP {:03.0}/{:03.0}  MANA {:03.0}/{:03.0}  LVL {} (+{})  CD {:.1}s  ANCHOR {} {:.1}s  CORES {:03.0}/{:03.0}  [WASD] move [LMB] attack [1-4] abilities",
        hero.definition.name,
        hero.health,
        hero.definition.health,
        hero.mana,
        hero.definition.mana,
        hero.level,
        hero.skill_points,
        hero.ability_cooldown,
        if game.0.anchor_open { "OPEN" } else { "CLOSED" },
        game.0.anchor_timer,
        game.0.tide_core,
        game.0.gale_core
    );
}
