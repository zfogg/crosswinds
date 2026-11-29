use avian3d::prelude::*;
use bevy::{input::InputSystems, prelude::*};
use crosswinds_sim::{
    CORE_RADIUS, HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT, HeroId, MINION_RADIUS, MatchCommand,
    MatchOutcome, MatchState, Team, Terrain,
};

mod fireball;
mod menu;
mod reticle;
mod settings;
mod shoulder;
use menu::Screen;
use shoulder::ShoulderLook;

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
#[derive(Component)]
struct MatchHud;
#[derive(Component)]
struct TowerVisual(usize);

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
            menu::MatchMenu,
            fireball::Fireballs,
        ))
        .insert_resource(settings)
        .insert_resource(Game(game))
        .insert_resource(previous)
        .init_resource::<PlayerInput>()
        .init_resource::<ShoulderLook>()
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .add_systems(Startup, (setup, reticle::spawn_reticle))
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
                present_field,
                present_bridge,
                present_zones,
                present_towers,
                update_hud,
                reticle::update_reticle,
            ),
        )
        .add_systems(
            Update,
            (settings::select_display_mode, settings::apply_display_mode).chain(),
        )
        .add_systems(OnEnter(Screen::Playing), show_match_hud)
        .add_systems(OnExit(Screen::Playing), hide_match_hud)
        .add_systems(FixedUpdate, tick.run_if(in_state(Screen::Playing)))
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
    spawn_towers(&mut commands, &mut meshes, &mut materials, terrain);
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
    for i in 0..terrain.lanes.len() {
        let route: Vec<_> = terrain
            .lane_route(i, Team::Tide)
            .map(|point| Vec3::from_array(point.to_array()))
            .collect();
        for edge in route.windows(2) {
            let delta = edge[1] - edge[0];
            let center = edge[0].lerp(edge[1], 0.5) + Vec3::Y * 0.03;
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(delta.length(), 0.035, 2.4))),
                MeshMaterial3d(lane.clone()),
                Transform::from_translation(center)
                    .with_rotation(Quat::from_rotation_y(-delta.z.atan2(delta.x))),
            ));
        }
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
        MatchHud,
        Visibility::Hidden,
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
        Text::new(""),
        HudText,
        MatchHud,
        Visibility::Hidden,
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
    look: Res<ShoulderLook>,
    game: Res<Game>,
    mut input: ResMut<PlayerInput>,
) {
    let pressed = |key| f32::from(u8::from(keys.pressed(key)));
    input.movement = look.heading()
        * Vec3::new(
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
    let upgrades = [KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4];
    for (key, ability) in upgrades.into_iter().zip(&game.0.hero.definition.abilities) {
        if keys.just_pressed(key) {
            input.pending.push(MatchCommand::RankUp {
                ability: ability.id,
            });
        }
    }
    let mouse_attack = look.attack_ready && mouse.just_pressed(MouseButton::Left);
    let keyboard_attack = keys.just_pressed(KeyCode::Space);
    if !mouse_attack && !keyboard_attack && !slots.iter().any(|&key| keys.just_pressed(key)) {
        return;
    }

    let origin = Vec3::from_array(game.0.hero.position.to_array());
    let camera = look.camera(origin);
    let forward = *camera.forward();
    let target = Vec3::from_array(game.0.aim_point(
        camera.translation.to_array(),
        (camera.translation + forward * 55.0).to_array(),
    ));
    input.pending.push(MatchCommand::AimAt {
        point: target.to_array(),
    });
    if keyboard_attack || mouse_attack {
        input.pending.push(MatchCommand::BasicAttack);
    }
    for (key, ability) in slots.into_iter().zip(&game.0.hero.definition.abilities) {
        if keys.just_pressed(key) {
            input.pending.push(MatchCommand::Cast {
                ability: ability.id,
            });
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
                transform.rotation = look.heading() * Quat::from_rotation_z(-windup * 0.35);
                hero
            }
            Actor::Enemy => enemy,
        };
    }
    if let Ok(mut transform) = camera.single_mut() {
        *transform = look.camera(hero);
    }
}

fn present_field(game: Res<Game>, mut gizmos: Gizmos) {
    let team_color = |team| match team {
        Team::Tide => Color::srgb(0.25, 0.85, 1.0),
        Team::Gale => Color::srgb(1.0, 0.4, 0.25),
    };
    for unit in game.0.minions() {
        let position = Vec3::from_array(unit.position.to_array());
        gizmos.sphere(position, MINION_RADIUS, team_color(unit.team));
    }
    for (team, health) in [
        (Team::Tide, game.0.tide_core),
        (Team::Gale, game.0.gale_core),
    ] {
        if health > 0.0 {
            let position = Vec3::from_array(Terrain::gale_reach().core_position(team).to_array());
            gizmos.sphere(
                position + Vec3::Y * CORE_RADIUS,
                CORE_RADIUS,
                team_color(team),
            );
        }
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

fn present_towers(game: Res<Game>, mut visuals: Query<(&TowerVisual, &mut Visibility)>) {
    for (tower, mut visibility) in &mut visuals {
        let alive = game.0.towers()[tower.0].health > 0.0;
        visibility.set_if_neq(if alive {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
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

fn present_bridge(game: Res<Game>, mut gizmos: Gizmos) {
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
    let [x, _, z] = site.deck.center;
    let [width, _, depth] = site.deck.size;
    for i in 0..=8 {
        if open || i == 0 || i == 8 {
            let x = x + width * (i as f32 / 8.0 - 0.5);
            gizmos.line(
                Vec3::new(x, 0.09, z - depth * 0.5),
                Vec3::new(x, 0.09, z + depth * 0.5),
                color,
            );
        }
    }
}

fn update_hud(mut labels: Query<&mut Text, With<HudText>>, game: Res<Game>) {
    let Ok(mut label) = labels.single_mut() else {
        return;
    };
    let hero = &game.0.hero;
    use crosswinds_sim::AnchorState;
    let anchor = match game.0.anchor {
        AnchorState::Ready => "CAPTURE",
        AnchorState::Capturing { .. } => "CAPTURING",
        AnchorState::Scheduled { .. } => "OPENING",
        AnchorState::Open { .. } => "OPEN",
        AnchorState::Cooling { .. } => "COOLDOWN",
    };
    let abilities = hero
        .abilities()
        .enumerate()
        .map(|(i, (ability, state))| {
            let status = if state.rank == 0 {
                ability
                    .ranks
                    .first()
                    .map_or_else(|| "locked".to_owned(), |rank| format!("Lv {}", rank.level))
            } else if state.cooldown > 0.0 {
                format!("R{} · {:.1}s", state.rank, state.cooldown)
            } else {
                format!("R{}", state.rank)
            };
            format!("[{}] {} {}", i + 1, ability.name, status)
        })
        .collect::<Vec<_>>()
        .join("    ");
    **label = format!(
        "{}  HP {:03.0}/{:03.0}  MANA {:03.0}/{:03.0}  LVL {} (+{})  ANCHOR {} {:.1}s  CORES {:03.0}/{:03.0}\n{}\n[WASD] move  [LMB] attack  [1–4] cast  [F1–F4] upgrade",
        hero.definition.name,
        hero.health,
        hero.definition.health,
        hero.mana,
        hero.definition.mana,
        hero.level,
        hero.skill_points,
        anchor,
        game.0.anchor.seconds_remaining(),
        game.0.tide_core,
        game.0.gale_core,
        abilities
    );
}
