use bevy::prelude::*;
use avian3d::prelude::*;
use crosswinds_sim::{AbilityId, HeroId, MatchState};

mod settings;

#[derive(Resource)] struct Game(MatchState);
#[derive(Component)] struct Hero;
#[derive(Component)] struct CameraRig;
#[derive(Component)] struct HudText;

fn main() {
    let settings = settings::ClientSettings::load();
    App::new().add_plugins((DefaultPlugins.set(WindowPlugin { primary_window: Some(settings.window()), ..default() }), PhysicsPlugins::default()))
        .insert_resource(settings)
        .insert_resource(Game(MatchState::new(HeroId::Sable)))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .add_systems(Startup, setup)
        .add_systems(Update, (input, follow_camera, update_hud))
        .add_systems(Update, (settings::select_display_mode, settings::apply_display_mode).chain())
        .add_systems(FixedUpdate, tick)
        .run();
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.spawn((CameraRig, Camera3d::default(), Transform::from_xyz(-8.0, 12.0, 13.0).looking_at(Vec3::new(-8.0, 0.0, 0.0), Vec3::Y)));
    commands.spawn((DirectionalLight { illuminance: 18_000.0, shadows_enabled: true, ..default() }, Transform::from_xyz(-6.0, 12.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y)));
    let island = materials.add(Color::srgb(0.07, 0.16, 0.22));
    commands.spawn((RigidBody::Static, Collider::cuboid(42.0, 1.0, 20.0), Mesh3d(meshes.add(Cuboid::new(42.0, 1.0, 20.0))), MeshMaterial3d(island.clone()), Transform::from_xyz(0.0, -0.5, 0.0)));
    let lane = materials.add(Color::srgb(0.12, 0.28, 0.34));
    for z in [-7.0, 0.0, 7.0] {
        let width = if z == 0.0 { 28.0 } else { 42.0 };
        commands.spawn((Mesh3d(meshes.add(Cuboid::new(width, 0.04, 3.8))), MeshMaterial3d(lane.clone()), Transform::from_xyz(0.0, 0.03, z)));
    }
    let hero_mat = materials.add(Color::srgb(0.05, 0.65, 0.9));
    commands.spawn((Hero, RigidBody::Kinematic, Collider::capsule(0.65, 1.4), Mesh3d(meshes.add(Capsule3d::new(0.65, 1.4))), MeshMaterial3d(hero_mat), Transform::from_xyz(-8.0, 1.0, 0.0)));
    let enemy_mat = materials.add(Color::srgb(0.9, 0.18, 0.25));
    commands.spawn((Mesh3d(meshes.add(Capsule3d::new(0.65, 1.4))), MeshMaterial3d(enemy_mat), Transform::from_xyz(8.0, 1.0, 0.0)));
    // Hero silhouettes are data-driven: adding a hero to the simulation roster automatically
    // gives the client a readable selection marker without another hard-coded branch.
    for (index, hero) in crosswinds_sim::HeroDefinition::roster().into_iter().enumerate() {
        let color = match hero.id {
            HeroId::Brann => Color::srgb(0.85, 0.45, 0.12),
            HeroId::Sable => Color::srgb(0.05, 0.65, 0.9),
            HeroId::Ione => Color::srgb(0.55, 0.25, 0.95),
        };
        commands.spawn((Mesh3d(meshes.add(Cylinder::new(0.45, 0.12))), MeshMaterial3d(materials.add(color)), Transform::from_xyz(-8.0 + index as f32 * 3.0, 0.08, -9.0)));
    }
    commands.spawn((Text::new("CROSSWINDS // GALE REACH"), TextFont { font_size: 22.0, ..default() }, TextColor(Color::srgb(0.7, 0.9, 1.0)), Node { position_type: PositionType::Absolute, top: Val::Px(18.0), left: Val::Px(24.0), ..default() }));
    commands.spawn((Text::new("Loading match telemetry..."), HudText, TextFont { font_size: 16.0, ..default() }, TextColor(Color::WHITE), Node { position_type: PositionType::Absolute, bottom: Val::Px(22.0), left: Val::Px(24.0), ..default() }));
}

fn input(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<Game>) { let mut dir = Vec3::ZERO; if keys.pressed(KeyCode::KeyW) { dir.z -= 1.0; } if keys.pressed(KeyCode::KeyS) { dir.z += 1.0; } if keys.pressed(KeyCode::KeyA) { dir.x -= 1.0; } if keys.pressed(KeyCode::KeyD) { dir.x += 1.0; } if dir.length_squared() > 0.0 { game.0.hero.position += dir.normalize() * 0.12; } if keys.just_pressed(KeyCode::Space) { game.0.attack(); } if keys.just_pressed(KeyCode::Digit1) { game.0.cast(AbilityId::SablePiercingShot); } if keys.just_pressed(KeyCode::Digit2) { game.0.cast(AbilityId::SableSidestep); } if keys.just_pressed(KeyCode::Digit3) { game.0.cast(AbilityId::SableSnaringLine); } if keys.just_pressed(KeyCode::Digit4) { game.0.cast(AbilityId::SableVolley); } }
fn tick(time: Res<Time<Fixed>>, mut game: ResMut<Game>) { game.0.tick(time.delta_secs()); }
fn follow_camera(mut hero: Query<&mut Transform, With<Hero>>, mut camera: Query<&mut Transform, (With<CameraRig>, Without<Hero>)>, game: Res<Game>) {
    if let Ok(mut t) = hero.single_mut() { t.translation = game.0.hero.position; }
    if let Ok(mut t) = camera.single_mut() { let target = game.0.hero.position; t.translation = target + Vec3::new(0.0, 11.0, 14.0); t.look_at(target + Vec3::new(0.0, 0.8, 0.0), Vec3::Y); }
}
fn update_hud(mut labels: Query<&mut Text, With<HudText>>, game: Res<Game>) { let Ok(mut label) = labels.single_mut() else { return; }; let hero = &game.0.hero; **label = format!("{}  HP {:03.0}/{:03.0}  MANA {:03.0}/{:03.0}  LVL {} (+{})  CD {:.1}s  ANCHOR {} {:.1}s  CORES {:03.0}/{:03.0}  [WASD] move [SPACE] attack [1-4] abilities", hero.definition.name, hero.health, hero.definition.health, hero.mana, hero.definition.mana, hero.level, hero.skill_points, hero.ability_cooldown, if game.0.anchor_open { "OPEN" } else { "CLOSED" }, game.0.anchor_timer, game.0.tide_core, game.0.gale_core); }

