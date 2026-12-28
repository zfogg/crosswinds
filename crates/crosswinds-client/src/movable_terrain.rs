use bevy::{
    audio::{AudioSink, AudioSinkPlayback, Volume},
    prelude::*,
};
use crosswinds_sim::{PushSurface, PushableKind, ScreenPhase};
use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};
use std::{sync::OnceLock, time::SystemTime};

use crate::{Game, menu::LiveMatch};

pub(crate) struct MovableTerrain;

#[derive(Component)]
struct TrackModel(u32);

#[derive(Component)]
struct SlideDust {
    phase: f32,
}

#[derive(Component)]
struct ScreenHinge {
    wall_id: u32,
    side: f32,
    base_yaw: f32,
    height: f32,
}

#[derive(Component)]
struct ScreenCenter {
    wall_id: u32,
    size: Vec3,
}

#[derive(Component)]
pub(crate) struct WallModel {
    index: usize,
    pub(crate) id: u32,
    dynamic: bool,
    kind: PushableKind,
    surface: PushSurface,
    rail: Option<([f32; 3], [f32; 3], f32)>,
    size: [f32; 3],
    actual: Vec3,
    glow: f32,
    lit: bool,
    latched: bool,
    cooling: bool,
    screen_phase: Option<ScreenPhase>,
    screen_openness: f32,
    latch_sound: Handle<AudioSource>,
    body: Handle<StandardMaterial>,
    accent: Handle<StandardMaterial>,
}

impl Plugin for MovableTerrain {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(LiveMatch), spawn)
            .add_systems(
                Update,
                (reconcile, present, animate_dust, animate_screen_hinges)
                    .chain()
                    .run_if(in_state(LiveMatch)),
            )
            .add_systems(OnExit(LiveMatch), despawn);
    }
}

fn surface_audio(surface: PushSurface) -> &'static [u8] {
    match surface {
        PushSurface::Stone => include_bytes!("../../../assets/audio/terrain-slide-stone.ogg"),
        PushSurface::Dirt => include_bytes!("../../../assets/audio/terrain-slide-dirt.ogg"),
        PushSurface::Wood => include_bytes!("../../../assets/audio/terrain-slide-wood.ogg"),
    }
}

fn record_slide(surface: PushSurface, kind: PushableKind, moving: bool) {
    static TRANSITIONS: OnceLock<Counter<u64>> = OnceLock::new();
    let surface = match surface {
        PushSurface::Stone => "stone",
        PushSurface::Dirt => "dirt",
        PushSurface::Wood => "wood",
    };
    let outcome = if moving { "started" } else { "stopped" };
    let kind = match kind {
        PushableKind::Stone => "stone",
        PushableKind::Planter => "planter",
        PushableKind::CourierCart => "courier_cart",
        PushableKind::CargoCrate => "cargo_crate",
        PushableKind::HollowLog => "hollow_log",
        PushableKind::FoldingScreen => "folding_screen",
    };
    if let Some(meter) = gotel::process::meter("crosswinds") {
        TRANSITIONS
            .get_or_init(|| meter.u64_counter("terrain.slide_transitions").build())
            .add(
                1,
                &[
                    KeyValue::new("terrain.surface", surface),
                    KeyValue::new("terrain.kind", kind),
                    KeyValue::new("outcome", outcome),
                ],
            );
    }
    let operation = gotel::process::Span::at(
        "terrain.slide_presentation",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("terrain.surface", surface);
    operation.attribute("terrain.kind", kind);
    operation.finish(outcome, None);
}

fn record_latch(latched: bool) {
    static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
    let state = if latched { "latched" } else { "released" };
    if let Some(meter) = gotel::process::meter("crosswinds") {
        CHANGES
            .get_or_init(|| meter.u64_counter("terrain.gate_latches").build())
            .add(1, &[KeyValue::new("state", state)]);
    }
    let operation = gotel::process::Span::at(
        "terrain.gate_latch",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("state", state);
    let _guard = operation.context().attach();
    info!(name: "terrain.gate_latch", state, "terrain.gate_latch");
    operation.finish(state, None);
}

fn gate_colors(latched: bool, cooling: bool, lit: bool) -> (Color, LinearRgba) {
    let intensity = if lit { 1.5 } else { 0.45 };
    if cooling {
        (
            Color::srgb(0.95, 0.12, 0.10),
            LinearRgba::rgb(intensity, intensity * 0.04, intensity * 0.025),
        )
    } else if latched {
        (
            Color::srgb(0.25, 0.95, 0.68),
            LinearRgba::rgb(intensity * 0.08, intensity, intensity * 0.44),
        )
    } else {
        (
            Color::srgb(0.95, 0.67, 0.24),
            LinearRgba::rgb(intensity, intensity * 0.4, intensity * 0.055),
        )
    }
}

fn record_cooldown(state: &'static str) {
    static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        CHANGES
            .get_or_init(|| meter.u64_counter("terrain.gate_cooldowns").build())
            .add(1, &[KeyValue::new("state", state)]);
    }
    let operation = gotel::process::Span::at(
        "terrain.gate_cooldown",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("state", state);
    let _guard = operation.context().attach();
    info!(name: "terrain.gate_cooldown", state, "terrain.gate_cooldown");
    operation.finish(state, None);
}

fn record_dynamic_cover(state: &'static str) {
    static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        CHANGES
            .get_or_init(|| meter.u64_counter("terrain.dynamic_cover_changes").build())
            .add(1, &[KeyValue::new("state", state)]);
    }
    let operation = gotel::process::Span::at(
        "terrain.dynamic_cover",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("state", state);
    let _guard = operation.context().attach();
    info!(name: "terrain.dynamic_cover", state, "terrain.dynamic_cover");
    operation.finish(state, None);
}

fn spawn(
    mut commands: Commands,
    game: Res<Game>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sounds: ResMut<Assets<AudioSource>>,
    textures: Option<Res<crate::art_textures::PropTextures>>,
) {
    spawn_walls(
        &mut commands,
        &game,
        &mut meshes,
        &mut materials,
        &mut sounds,
        textures.as_deref(),
        &std::collections::HashSet::new(),
    );
}

fn spawn_walls(
    commands: &mut Commands,
    game: &Game,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    sounds: &mut Assets<AudioSource>,
    textures: Option<&crate::art_textures::PropTextures>,
    skip_ids: &std::collections::HashSet<u32>,
) {
    if game
        .0
        .pushable_walls()
        .iter()
        .all(|wall| skip_ids.contains(&wall.id()))
    {
        return;
    }
    let cube = meshes.add(Cuboid::from_size(Vec3::ONE));
    let round = meshes.add(Sphere::new(0.5).mesh().uv(12, 8));
    let wheel = meshes.add(Cylinder::new(0.5, 0.16).mesh().resolution(16));
    let log_mesh = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(20));
    let log_end = materials.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.07, 0.04),
        perceptual_roughness: 1.0,
        ..default()
    });
    let foliage = materials.add(StandardMaterial {
        base_color: Color::srgb(0.23, 0.62, 0.38),
        perceptual_roughness: 0.9,
        ..default()
    });
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.49, 0.25, 0.12),
        perceptual_roughness: 0.9,
        ..default()
    });
    let dust_mesh = meshes.add(Sphere::new(0.5).mesh().uv(8, 6));
    let dust_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.76, 0.68, 0.53, 0.45),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let stone = StandardMaterial {
        base_color: Color::srgb(0.66, 0.80, 0.94),
        base_color_texture: textures.map(|textures| textures.stone.clone()),
        perceptual_roughness: 0.8,
        ..default()
    };
    let latch_sound = sounds.add(AudioSource {
        bytes: include_bytes!("../../../assets/audio/gate-latch.ogg")
            .as_slice()
            .into(),
    });
    let dynamic_ids: Vec<_> = game.0.dynamic_pushables().map(|frame| frame.id).collect();
    for (index, wall) in game.0.pushable_walls().iter().enumerate() {
        if skip_ids.contains(&wall.id()) {
            continue;
        }
        let bounds = wall.bounds();
        let size = Vec3::from_array(bounds.size);
        let (color, emissive) = gate_colors(wall.is_latched(), wall.is_cooling_down(), false);
        let mut body_material = stone.clone();
        if !matches!(
            wall.kind(),
            PushableKind::Stone | PushableKind::FoldingScreen
        ) {
            body_material.base_color_texture = None;
        }
        match wall.kind() {
            PushableKind::Planter => body_material.base_color = Color::srgb(0.66, 0.46, 0.36),
            PushableKind::CourierCart => body_material.base_color = Color::srgb(0.54, 0.30, 0.16),
            PushableKind::CargoCrate => body_material.base_color = Color::srgb(0.58, 0.37, 0.20),
            PushableKind::HollowLog => body_material.base_color = Color::srgb(0.41, 0.25, 0.14),
            PushableKind::FoldingScreen => body_material.base_color = Color::srgb(0.30, 0.68, 0.66),
            PushableKind::Stone => {}
        }
        if wall.is_cooling_down() {
            body_material.base_color = Color::srgb(0.95, 0.16, 0.12);
            body_material.emissive = LinearRgba::rgb(0.12, 0.01, 0.005);
        }
        let body = materials.add(body_material);
        let trim = materials.add(StandardMaterial {
            base_color: color,
            base_color_texture: textures.map(|textures| textures.brass.clone()),
            emissive,
            metallic: 0.45,
            ..default()
        });
        let sound = sounds.add(AudioSource {
            bytes: surface_audio(wall.surface()).into(),
        });
        if let Some((origin, direction, distance)) = wall.opening_rail() {
            let direction = Vec3::from_array(direction);
            let origin = Vec3::from_array(origin);
            commands
                .spawn((
                    Name::new("Gate guide rails"),
                    TrackModel(wall.id()),
                    Transform::from_translation(
                        origin + direction * (distance * 0.5) - Vec3::Y * (size.y * 0.5 - 0.05),
                    )
                    .with_rotation(Quat::from_rotation_y(-direction.z.atan2(direction.x))),
                    Visibility::Inherited,
                ))
                .with_children(|rail| {
                    for side in [-1.0, 1.0] {
                        rail.spawn((
                            Mesh3d(cube.clone()),
                            MeshMaterial3d(trim.clone()),
                            Transform::from_xyz(0.0, 0.0, side * (size.z * 0.5 + 0.16))
                                .with_scale(Vec3::new(distance + size.x, 0.10, 0.16)),
                        ));
                    }
                });
        }
        commands
            .spawn((
                Name::new(match wall.kind() {
                    PushableKind::Stone => "Movable stone cover",
                    PushableKind::Planter => "Movable planter",
                    PushableKind::CourierCart => "Movable courier cart",
                    PushableKind::CargoCrate => "Movable cargo crate",
                    PushableKind::HollowLog => "Movable hollow log",
                    PushableKind::FoldingScreen => "Folding courier screen",
                }),
                AudioPlayer::new(sound),
                PlaybackSettings::LOOP.with_volume(Volume::SILENT),
                WallModel {
                    index,
                    id: wall.id(),
                    dynamic: dynamic_ids.contains(&wall.id()),
                    kind: wall.kind(),
                    surface: wall.surface(),
                    rail: wall.opening_rail(),
                    size: bounds.size,
                    actual: bounds.center.into(),
                    glow: 0.0,
                    lit: false,
                    latched: wall.is_latched(),
                    cooling: wall.is_cooling_down(),
                    screen_phase: wall.folding_screen().map(|screen| screen.phase),
                    screen_openness: wall.folding_screen().map_or(0.0, |screen| screen.openness),
                    latch_sound: latch_sound.clone(),
                    body: body.clone(),
                    accent: trim.clone(),
                },
                crate::cel_shading::CelShadeRoot,
                Transform::from_translation(bounds.center.into()),
                Visibility::Inherited,
            ))
            .with_children(|parent| {
                if wall.kind() == PushableKind::FoldingScreen {
                    let along_x = size.x > size.z;
                    let width = size.x.max(size.z);
                    let depth = size.x.min(size.z);
                    let yaw = if along_x {
                        0.0
                    } else {
                        -std::f32::consts::FRAC_PI_2
                    };
                    parent
                        .spawn((
                            ScreenCenter {
                                wall_id: wall.id(),
                                size: Vec3::new(width / 3.0, size.y, depth),
                            },
                            Mesh3d(cube.clone()),
                            MeshMaterial3d(body.clone()),
                            Transform::from_rotation(Quat::from_rotation_y(yaw))
                                .with_scale(Vec3::new(width / 3.0, size.y, depth)),
                        ))
                        .with_children(|panel| {
                            for face in [-1.0_f32, 1.0] {
                                panel.spawn((
                                    Mesh3d(cube.clone()),
                                    MeshMaterial3d(trim.clone()),
                                    Transform::from_xyz(0.0, 0.08, face * 0.56)
                                        .with_rotation(Quat::from_rotation_z(
                                            std::f32::consts::FRAC_PI_4,
                                        ))
                                        .with_scale(Vec3::new(0.28, 0.11, 0.12)),
                                ));
                                for y in [-0.36, 0.36] {
                                    panel.spawn((
                                        Mesh3d(cube.clone()),
                                        MeshMaterial3d(trim.clone()),
                                        Transform::from_xyz(0.0, y, face * 0.55)
                                            .with_scale(Vec3::new(0.97, 0.035, 0.10)),
                                    ));
                                }
                            }
                        });
                    for side in [-1.0_f32, 1.0] {
                        let position = if along_x {
                            Vec3::new(side * width / 6.0, 0.0, 0.0)
                        } else {
                            Vec3::new(0.0, 0.0, side * width / 6.0)
                        };
                        parent
                            .spawn((
                                ScreenHinge {
                                    wall_id: wall.id(),
                                    side,
                                    base_yaw: yaw,
                                    height: size.y,
                                },
                                Transform::from_translation(position),
                                Visibility::Inherited,
                            ))
                            .with_children(|hinge| {
                                hinge.spawn((
                                    Mesh3d(cube.clone()),
                                    MeshMaterial3d(body.clone()),
                                    Transform::from_xyz(side * width / 6.0, 0.0, 0.0)
                                        .with_scale(Vec3::new(width / 3.0, size.y, depth)),
                                ));
                                for y in [-0.36, 0.36] {
                                    hinge.spawn((
                                        Mesh3d(cube.clone()),
                                        MeshMaterial3d(trim.clone()),
                                        Transform::from_xyz(side * width / 6.0, size.y * y, 0.0)
                                            .with_scale(Vec3::new(
                                                width / 3.0 + 0.03,
                                                0.08,
                                                depth + 0.05,
                                            )),
                                    ));
                                }
                                for face in [-1.0_f32, 1.0] {
                                    hinge.spawn((
                                        Mesh3d(cube.clone()),
                                        MeshMaterial3d(trim.clone()),
                                        Transform::from_xyz(
                                            side * width / 6.0,
                                            0.0,
                                            face * (depth * 0.5 + 0.02),
                                        )
                                        .with_rotation(Quat::from_rotation_z(
                                            std::f32::consts::FRAC_PI_4,
                                        ))
                                        .with_scale(Vec3::new(0.16, 0.16, 0.045)),
                                    ));
                                }
                                hinge.spawn((
                                    Mesh3d(cube.clone()),
                                    MeshMaterial3d(trim.clone()),
                                    Transform::from_xyz(side * width / 3.0, -size.y * 0.49, 0.0)
                                        .with_scale(Vec3::new(0.22, 0.12, depth + 0.32)),
                                ));
                            });
                    }
                } else if wall.kind() == PushableKind::HollowLog {
                    parent.spawn((
                        Mesh3d(log_mesh.clone()),
                        MeshMaterial3d(body.clone()),
                        Transform::from_rotation(Quat::from_rotation_z(
                            std::f32::consts::FRAC_PI_2,
                        ))
                        .with_scale(Vec3::new(size.y, size.x, size.z)),
                    ));
                    for end in [-1.0, 1.0] {
                        parent.spawn((
                            Mesh3d(wheel.clone()),
                            MeshMaterial3d(log_end.clone()),
                            Transform::from_xyz(end * (size.x * 0.5 + 0.01), 0.0, 0.0)
                                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                                .with_scale(Vec3::new(size.y * 0.60, 0.12, size.z * 0.60)),
                        ));
                    }
                } else {
                    parent.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(body.clone()),
                        Transform::from_scale(size),
                    ));
                }
                match wall.kind() {
                    PushableKind::Planter => {
                        for (x, z, scale) in
                            [(-0.65, 0.0, 0.8), (0.0, 0.15, 1.0), (0.65, -0.1, 0.75)]
                        {
                            parent.spawn((
                                Mesh3d(round.clone()),
                                MeshMaterial3d(foliage.clone()),
                                Transform::from_xyz(x, size.y * 0.55, z)
                                    .with_scale(Vec3::splat(scale)),
                            ));
                        }
                    }
                    PushableKind::CourierCart => {
                        for x in [-0.72, 0.72] {
                            for z in [-0.7, 0.7] {
                                parent.spawn((
                                    Mesh3d(wheel.clone()),
                                    MeshMaterial3d(wood.clone()),
                                    Transform::from_xyz(x, -size.y * 0.28, z)
                                        .with_rotation(Quat::from_rotation_x(
                                            std::f32::consts::FRAC_PI_2,
                                        ))
                                        .with_scale(Vec3::splat(0.7)),
                                ));
                            }
                        }
                    }
                    PushableKind::CargoCrate => {
                        for sx in [-0.46, 0.46] {
                            for sz in [-0.46, 0.46] {
                                parent.spawn((
                                    Mesh3d(cube.clone()),
                                    MeshMaterial3d(wood.clone()),
                                    Transform::from_xyz(sx * size.x, 0.0, sz * size.z)
                                        .with_scale(Vec3::new(0.14, size.y + 0.04, 0.14)),
                                ));
                            }
                        }
                    }
                    PushableKind::HollowLog => {
                        for x in [-0.55, 0.1, 0.65] {
                            parent.spawn((
                                Mesh3d(round.clone()),
                                MeshMaterial3d(foliage.clone()),
                                Transform::from_xyz(x, size.y * 0.5, 0.0)
                                    .with_scale(Vec3::new(0.35, 0.2, 0.4)),
                            ));
                        }
                    }
                    PushableKind::Stone => {}
                    PushableKind::FoldingScreen => {}
                }
                if wall.kind() != PushableKind::FoldingScreen {
                    for y in [-0.35, 0.35] {
                        parent.spawn((
                            Mesh3d(cube.clone()),
                            MeshMaterial3d(trim.clone()),
                            Transform::from_xyz(0.0, size.y * y, 0.0).with_scale(Vec3::new(
                                size.x + 0.04,
                                0.08,
                                size.z + 0.04,
                            )),
                        ));
                    }
                }
                for index in 0..4 {
                    parent.spawn((
                        SlideDust {
                            phase: index as f32 * 1.57,
                        },
                        Mesh3d(dust_mesh.clone()),
                        MeshMaterial3d(dust_material.clone()),
                        Transform::from_xyz(
                            0.0,
                            -size.y * 0.45,
                            (index as f32 - 1.5) * size.z * 0.22,
                        )
                        .with_scale(Vec3::splat(0.1)),
                        Visibility::Hidden,
                    ));
                }
                if let Some(direction) = wall.opening_direction() {
                    let direction = Vec3::from_array(direction);
                    parent
                        .spawn((
                            Transform::from_xyz(0.0, size.y * 0.5 + 0.08, 0.0).with_rotation(
                                Quat::from_rotation_y(-direction.z.atan2(direction.x)),
                            ),
                            Visibility::Inherited,
                        ))
                        .with_children(|arrow| {
                            for (x, z, angle, length) in [
                                (-0.10, 0.0, 0.0, 1.35),
                                (0.38, -0.25, -0.65, 0.75),
                                (0.38, 0.25, 0.65, 0.75),
                            ] {
                                arrow.spawn((
                                    Mesh3d(cube.clone()),
                                    MeshMaterial3d(trim.clone()),
                                    Transform::from_xyz(x, 0.0, z)
                                        .with_rotation(Quat::from_rotation_y(angle))
                                        .with_scale(Vec3::new(length, 0.09, 0.10)),
                                ));
                            }
                        });
                }
            });
    }
}

fn present(
    mut commands: Commands,
    game: Res<Game>,
    time: Res<Time>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    settings: Option<Res<crate::settings::ClientSettings>>,
    mut models: Query<(
        &mut WallModel,
        &mut Transform,
        Option<&mut AudioSink>,
        &mut Visibility,
    )>,
) {
    for (mut model, mut transform, sink, mut visibility) in &mut models {
        if let Some(wall) = game.0.pushable_walls().get(model.index) {
            let visible =
                wall.folding_screen().is_none() || game.0.can_scout_screen(game.0.hero.team, wall);
            *visibility = if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            let target = Vec3::from_array(wall.bounds().center);
            if target.distance_squared(model.actual) > 0.000001 {
                model.glow = 0.5;
                model.actual = target;
            } else {
                model.glow = (model.glow - time.delta_secs()).max(0.0);
            }
            let lit = model.glow > 0.0;
            let latched = wall.is_latched();
            let cooling = wall.is_cooling_down();
            let latch_changed = latched != model.latched;
            let cooldown_changed = cooling != model.cooling;
            let screen_phase = wall.folding_screen().map(|screen| screen.phase);
            let screen_changed = screen_phase != model.screen_phase;
            if let Some(screen) = wall.folding_screen() {
                let dt = time.delta_secs();
                let blend = if dt > 0.0 {
                    1.0 - (-25.0 * dt).exp()
                } else {
                    1.0
                };
                let current = model.screen_openness;
                model.screen_openness = current + (screen.openness - current) * blend;
            }
            if cooldown_changed {
                record_cooldown(if cooling { "started" } else { "finished" });
            }
            if latch_changed {
                record_latch(latched);
            }
            if visible
                && ((latch_changed && latched)
                    || (screen_changed
                        && matches!(screen_phase, Some(ScreenPhase::Open | ScreenPhase::Folding))))
            {
                let gain = settings.as_ref().map_or(0.0, |settings| {
                    let values = settings.values();
                    if values.effects_muted {
                        0.0
                    } else {
                        settings.master_volume() * values.effects_volume.clamp(0.0, 1.0)
                    }
                });
                let distance = target.distance(game.0.hero.position);
                let volume = gain * 0.65 * (1.0 - distance / 30.0).clamp(0.0, 1.0);
                if volume > 0.0 {
                    commands.spawn((
                        AudioPlayer::new(model.latch_sound.clone()),
                        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
                    ));
                }
            }
            model.screen_phase = screen_phase;
            if lit != model.lit || latch_changed || cooldown_changed {
                if lit != model.lit {
                    record_slide(wall.surface(), wall.kind(), lit);
                }
                model.lit = lit;
                model.latched = latched;
                model.cooling = cooling;
                if cooldown_changed && let Some(mut material) = materials.get_mut(&model.body) {
                    material.base_color = if cooling {
                        Color::srgb(0.95, 0.16, 0.12)
                    } else {
                        Color::srgb(0.66, 0.80, 0.94)
                    };
                    material.emissive = if cooling {
                        LinearRgba::rgb(0.12, 0.01, 0.005)
                    } else {
                        LinearRgba::rgb(0.0, 0.0, 0.0)
                    };
                }
                if let Some(mut material) = materials.get_mut(&model.accent) {
                    let (color, emissive) = gate_colors(latched, cooling, lit);
                    material.base_color = color;
                    material.emissive = emissive;
                }
            }
            if let Some(mut sink) = sink {
                let gain = settings.as_ref().map_or(0.0, |settings| {
                    let values = settings.values();
                    if values.effects_muted {
                        0.0
                    } else {
                        settings.master_volume() * values.effects_volume.clamp(0.0, 1.0)
                    }
                });
                let distance = target.distance(game.0.hero.position);
                let target_volume = if visible && lit {
                    gain * 0.30 * (1.0 - distance / 30.0).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let blend = (time.delta_secs() * 5.0).min(1.0);
                let current = sink.volume().to_linear();
                sink.set_volume(Volume::Linear(current + (target_volume - current) * blend));
            }
            transform.translation = transform
                .translation
                .lerp(target, (time.delta_secs() * 16.0).min(1.0));
            if wall.kind() == PushableKind::FoldingScreen {
                let size = Vec3::from_array(wall.bounds().size);
                let original = Vec3::from_array(model.size);
                let desired_scale = size / original;
                transform.scale = transform
                    .scale
                    .lerp(desired_scale, (time.delta_secs() * 8.0).min(1.0));
            }
        }
    }
}

fn animate_dust(
    time: Res<Time>,
    models: Query<&WallModel>,
    mut dust: Query<(&SlideDust, &ChildOf, &mut Transform, &mut Visibility)>,
) {
    for (particle, parent, mut transform, mut visibility) in &mut dust {
        if let Ok(model) = models.get(parent.parent()) {
            *visibility = if model.lit {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            let t = (time.elapsed_secs() * 1.7 + particle.phase).fract();
            transform.translation.y = -model.size[1] * 0.45 + t * 0.5;
            transform.scale = Vec3::splat(0.08 + (1.0 - t) * 0.12);
        }
    }
}

fn animate_screen_hinges(
    models: Query<&WallModel>,
    mut hinges: Query<(&ScreenHinge, &mut Transform)>,
    mut centers: Query<(&ScreenCenter, &mut Transform), Without<ScreenHinge>>,
) {
    for (hinge, mut transform) in &mut hinges {
        let Some(model) = models
            .iter()
            .find(|model| model.id == hinge.wall_id && model.screen_phase.is_some())
        else {
            continue;
        };
        let progress = model.screen_openness.clamp(0.0, 1.0);
        let eased = progress * progress * (3.0 - 2.0 * progress);
        let angle = hinge.base_yaw + hinge.side * (1.0 - eased) * std::f32::consts::FRAC_PI_2;
        transform.rotation = Quat::from_rotation_y(angle);
        transform.scale.y = eased.max(0.001);
        transform.translation.y = -hinge.height * 0.5 * (1.0 - eased);
    }
    for (center, mut transform) in &mut centers {
        let Some(model) = models
            .iter()
            .find(|model| model.id == center.wall_id && model.screen_phase.is_some())
        else {
            continue;
        };
        let progress = model.screen_openness.clamp(0.0, 1.0);
        let eased = progress * progress * (3.0 - 2.0 * progress);
        transform.scale = Vec3::new(
            center.size.x,
            center.size.y * eased.max(0.001),
            center.size.z,
        );
        transform.translation.y = -center.size.y * 0.5 * (1.0 - eased);
    }
}

// OnlineLoading can begin before the baseline replaces the local map, and
// dynamic screens can spawn or fold mid-match. Reconcile incrementally by wall
// id so surviving walls preserve their cooldown/slide state, audio, and decals.
fn reconcile(
    mut commands: Commands,
    game: Res<Game>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sounds: ResMut<Assets<AudioSource>>,
    textures: Option<Res<crate::art_textures::PropTextures>>,
    mut models: Query<(Entity, &mut WallModel)>,
    tracks: Query<(Entity, &TrackModel)>,
) {
    let walls = game.0.pushable_walls();
    if models.iter().count() == walls.len()
        && models.iter().all(|(_, model)| {
            walls.get(model.index).is_some_and(|wall| {
                wall.id() == model.id
                    && wall.kind() == model.kind
                    && wall.surface() == model.surface
                    && wall.opening_rail() == model.rail
                    && (wall.kind() == PushableKind::FoldingScreen
                        || wall.bounds().size == model.size)
            })
        })
    {
        return;
    }
    let mut surviving = std::collections::HashSet::new();
    let mut removed_ids = std::collections::HashSet::new();
    for (entity, mut model) in &mut models {
        let matching = walls.iter().enumerate().find(|(_, wall)| {
            wall.id() == model.id
                && wall.kind() == model.kind
                && wall.surface() == model.surface
                && wall.opening_rail() == model.rail
                && (wall.kind() == PushableKind::FoldingScreen || wall.bounds().size == model.size)
        });
        if let Some((index, _)) = matching {
            model.index = index;
            surviving.insert(model.id);
        } else {
            if model.dynamic && !walls.iter().any(|wall| wall.id() == model.id) {
                record_dynamic_cover("removed");
            }
            if model.cooling {
                record_cooldown("cancelled");
            }
            if model.lit {
                record_slide(model.surface, model.kind, false);
            }
            removed_ids.insert(model.id);
            commands.entity(entity).despawn();
        }
    }
    for (entity, track) in &tracks {
        if removed_ids.contains(&track.0) {
            commands.entity(entity).despawn();
        }
    }
    for frame in game.0.dynamic_pushables() {
        if !surviving.contains(&frame.id) {
            record_dynamic_cover("created");
        }
    }
    spawn_walls(
        &mut commands,
        &game,
        &mut meshes,
        &mut materials,
        &mut sounds,
        textures.as_deref(),
        &surviving,
    );
}

fn despawn(
    mut commands: Commands,
    models: Query<(Entity, Option<&WallModel>), Or<(With<WallModel>, With<TrackModel>)>>,
) {
    for (entity, model) in &models {
        if let Some(model) = model {
            if model.lit {
                record_slide(model.surface, model.kind, false);
            }
            if model.cooling {
                record_cooldown("cancelled");
            }
            if model.dynamic {
                record_dynamic_cover("cancelled");
            }
        }
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::{HeroId, MatchState};

    #[test]
    fn all_surface_sounds_are_distinct_and_decodable() {
        use bevy::audio::Decodable;
        let samples: Vec<_> = [PushSurface::Stone, PushSurface::Dirt, PushSurface::Wood]
            .into_iter()
            .map(|surface| surface_audio(surface))
            .collect();
        assert_ne!(samples[0], samples[1]);
        assert_ne!(samples[1], samples[2]);
        for bytes in samples {
            let sound = AudioSource {
                bytes: bytes.into(),
            };
            assert!(sound.decoder().any(|sample| sample != 0.0));
        }
        let latch = AudioSource {
            bytes: include_bytes!("../../../assets/audio/gate-latch.ogg")
                .as_slice()
                .into(),
        };
        assert!(latch.decoder().any(|sample| sample != 0.0));
    }

    #[test]
    fn authoritative_latch_changes_color_and_plays_one_nearby_click() {
        let mut game = MatchState::new(HeroId::Sable);
        let wall_count = game.pushable_walls().len();
        let gate_states = |first: bool| {
            let mut states = vec![false; wall_count];
            states[0] = first;
            states
        };
        game.hero.position = Vec3::new(-158.0, -1.0, 19.0);
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<AudioSource>>()
            .init_resource::<crate::settings::ClientSettings>()
            .insert_resource(Game(game))
            .add_systems(Update, (reconcile, present, animate_dust).chain());
        app.update();
        assert!(
            app.world_mut()
                .resource_mut::<Game>()
                .0
                .set_replica_gate_states(&gate_states(true), &gate_states(false))
        );
        app.update();
        let world = app.world_mut();
        let mut walls = world.query::<&WallModel>();
        let model = walls.iter(world).find(|wall| wall.index == 0).unwrap();
        assert!(model.latched);
        let accent = model.accent.clone();
        assert_eq!(
            world
                .resource::<Assets<StandardMaterial>>()
                .get(&accent)
                .unwrap()
                .base_color,
            Color::srgb(0.25, 0.95, 0.68)
        );
        let mut players = world.query::<&AudioPlayer>();
        assert_eq!(
            players.iter(world).count(),
            wall_count + 1,
            "slide loops and one latch click"
        );
        app.update();
        let world = app.world_mut();
        let mut players = world.query::<&AudioPlayer>();
        assert_eq!(
            players.iter(world).count(),
            wall_count + 1,
            "a repeated snapshot must not replay the click"
        );
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_gate_states(&gate_states(false), &gate_states(true))
        );
        app.update();
        let world = app.world_mut();
        let mut walls = world.query::<&WallModel>();
        let wall = walls.iter(world).find(|wall| wall.index == 0).unwrap();
        assert!(wall.cooling);
        let accent = wall.accent.clone();
        let body = wall.body.clone();
        assert_eq!(
            world
                .resource::<Assets<StandardMaterial>>()
                .get(&body)
                .unwrap()
                .base_color,
            Color::srgb(0.95, 0.16, 0.12)
        );
        assert_eq!(
            world
                .resource::<Assets<StandardMaterial>>()
                .get(&accent)
                .unwrap()
                .base_color,
            Color::srgb(0.95, 0.12, 0.10)
        );
        let mut players = world.query::<&AudioPlayer>();
        assert_eq!(
            players.iter(world).count(),
            wall_count + 1,
            "cooldown must not replay the latch click"
        );
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_gate_states(&gate_states(false), &gate_states(false))
        );
        app.update();
        let world = app.world_mut();
        assert_eq!(
            world
                .resource::<Assets<StandardMaterial>>()
                .get(&body)
                .unwrap()
                .base_color,
            Color::srgb(0.66, 0.80, 0.94)
        );
        assert_eq!(
            world
                .resource::<Assets<StandardMaterial>>()
                .get(&accent)
                .unwrap()
                .base_color,
            Color::srgb(0.95, 0.67, 0.24)
        );
    }

    #[test]
    fn latch_click_respects_distance_and_effects_mute() {
        for (position, muted) in [
            (Vec3::new(-100.0, -1.0, 19.0), false),
            (Vec3::new(-158.0, -1.0, 19.0), true),
        ] {
            let mut game = MatchState::new(HeroId::Sable);
            let wall_count = game.pushable_walls().len();
            let mut latched = vec![false; wall_count];
            latched[0] = true;
            let cooldowns = vec![false; wall_count];
            game.hero.position = position;
            let mut settings = crate::settings::ClientSettings::default();
            settings.change(|values| values.effects_muted = muted);
            let mut app = App::new();
            app.init_resource::<Time>()
                .init_resource::<Assets<Mesh>>()
                .init_resource::<Assets<StandardMaterial>>()
                .init_resource::<Assets<AudioSource>>()
                .insert_resource(settings)
                .insert_resource(Game(game))
                .add_systems(Update, (reconcile, present, animate_dust).chain());
            app.update();
            assert!(
                app.world_mut()
                    .resource_mut::<Game>()
                    .0
                    .set_replica_gate_states(&latched, &cooldowns)
            );
            app.update();
            let world = app.world_mut();
            let mut players = world.query::<&AudioPlayer>();
            assert_eq!(
                players.iter(world).count(),
                wall_count,
                "only the silent slide loops should exist"
            );
        }
    }

    #[test]
    fn initially_latched_wall_is_green_without_playing_a_click() {
        let mut game = MatchState::new(HeroId::Sable);
        let wall_count = game.pushable_walls().len();
        let mut latched = vec![false; wall_count];
        latched[0] = true;
        let cooldowns = vec![false; wall_count];
        game.hero.position = Vec3::new(-158.0, -1.0, 19.0);
        assert!(game.set_replica_gate_states(&latched, &cooldowns));
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<AudioSource>>()
            .init_resource::<crate::settings::ClientSettings>()
            .insert_resource(Game(game))
            .add_systems(Update, (reconcile, present, animate_dust).chain());
        app.update();
        let world = app.world_mut();
        let mut walls = world.query::<&WallModel>();
        let accent = walls
            .iter(world)
            .find(|wall| wall.index == 0)
            .unwrap()
            .accent
            .clone();
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&accent)
            .unwrap();
        assert_eq!(material.base_color, Color::srgb(0.25, 0.95, 0.68));
        assert!(material.emissive.green > material.emissive.red);
        let mut players = world.query::<&AudioPlayer>();
        assert_eq!(players.iter(world).count(), wall_count);
    }

    #[test]
    fn baseline_map_changes_rebuild_the_wall_model_and_movement_lights_it() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<AudioSource>>()
            .insert_resource(Game(MatchState::new(HeroId::Sable)))
            .add_systems(Update, (reconcile, present, animate_dust).chain());
        app.update();
        let world = app.world_mut();
        let expected_rails = world
            .resource::<Game>()
            .0
            .pushable_walls()
            .iter()
            .filter(|wall| wall.opening_rail().is_some())
            .count();
        let mut query = world.query::<&WallModel>();
        let campaign_size = query.iter(world).find(|wall| wall.index == 0).unwrap().size;
        let mut tracks = world.query::<&TrackModel>();
        assert_eq!(tracks.iter(world).count(), expected_rails);
        let mut audio = world.query::<(&WallModel, &AudioPlayer)>();
        let gate_audio = audio
            .iter(world)
            .find(|(wall, _)| wall.index == 0)
            .unwrap()
            .1
            .0
            .clone();
        assert_eq!(
            world
                .resource::<Assets<AudioSource>>()
                .get(&gate_audio)
                .unwrap()
                .bytes
                .as_ref(),
            surface_audio(PushSurface::Stone)
        );
        world.resource_mut::<Game>().0 = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        let model = query.iter(world).find(|model| model.index == 0).unwrap();
        assert_ne!(model.size, campaign_size);
        assert_eq!(model.size, [3.0, 3.0, 3.0]);
        let mut tracks = world.query::<&TrackModel>();
        assert_eq!(tracks.iter(world).count(), 0);
        let mut audio = world.query::<&AudioPlayer>();
        let stone = audio.iter(world).next().unwrap().0.clone();
        assert_eq!(
            world
                .resource::<Assets<AudioSource>>()
                .get(&stone)
                .unwrap()
                .bytes
                .as_ref(),
            surface_audio(PushSurface::Stone)
        );
        let mut moved: Vec<_> = world
            .resource::<Game>()
            .0
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds().center)
            .collect();
        moved[0][0] += 0.2;
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_pushable_walls(&moved)
        );
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        assert!(
            query
                .iter(world)
                .find(|model| model.index == 0)
                .unwrap()
                .lit
        );
    }

    #[test]
    fn dynamic_cover_models_follow_authoritative_creation_and_removal() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-client");
            crate::logging::init();
            telemetry
        });
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<AudioSource>>()
            .insert_resource(Game(MatchState::arena_practice_with_seed(HeroId::Sable, 0)))
            .add_systems(Update, (reconcile, present, animate_dust).chain());
        app.update();
        let world = app.world_mut();
        let index = world
            .resource_mut::<Game>()
            .0
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 6.0],
                    size: [2.0, 2.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        let id = world.resource::<Game>().0.pushable_walls()[index].id();
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        assert!(
            query
                .iter(world)
                .any(|model| model.id == id && model.dynamic)
        );
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_dynamic_pushables(&[])
        );
        let replacement = world
            .resource_mut::<Game>()
            .0
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 6.0],
                    size: [2.0, 2.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        let replacement_id = world.resource::<Game>().0.pushable_walls()[replacement].id();
        assert_ne!(id, replacement_id);
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        assert!(!query.iter(world).any(|model| model.id == id));
        assert!(
            query
                .iter(world)
                .any(|model| model.id == replacement_id && model.dynamic)
        );
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_dynamic_pushables(&[])
        );
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        assert!(!query.iter(world).any(|model| model.id == replacement_id));
        world
            .resource_mut::<Game>()
            .0
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 6.0],
                    size: [2.0, 2.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        app.update();
        app.add_systems(Update, despawn);
        app.update();
    }

    #[test]
    fn screen_hinges_follow_replicated_unfolding_and_folding() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        let mut frames: Vec<_> = game.dynamic_pushables().collect();
        let positions: Vec<_> = game
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds().center)
            .collect();
        let flags = vec![false; positions.len()];
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<AudioSource>>()
            .insert_resource(Game(game))
            .add_systems(Update, (reconcile, present, animate_screen_hinges).chain());
        app.update();
        let world = app.world_mut();
        let mut hinges = world.query::<(&ScreenHinge, &Transform)>();
        let folded = hinges
            .iter(world)
            .find(|(hinge, _)| hinge.side > 0.0)
            .unwrap()
            .1
            .rotation;
        frames[0].screen.as_mut().unwrap().openness = 0.5;
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_pushable_snapshot(&frames, &positions, &flags, &flags)
        );
        app.update();
        let world = app.world_mut();
        let mut hinges = world.query::<(&ScreenHinge, &Transform)>();
        let half = hinges
            .iter(world)
            .find(|(hinge, _)| hinge.side > 0.0)
            .unwrap()
            .1
            .rotation;
        assert!(folded.dot(half).abs() < 0.99);
        frames[0].screen.as_mut().unwrap().openness = 1.0;
        frames[0].screen.as_mut().unwrap().phase = crosswinds_sim::ScreenPhase::Open;
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_pushable_snapshot(&frames, &positions, &flags, &flags)
        );
        app.update();
        let world = app.world_mut();
        let mut hinges = world.query::<(&ScreenHinge, &Transform)>();
        let open = hinges
            .iter(world)
            .find(|(hinge, _)| hinge.side > 0.0)
            .unwrap()
            .1
            .rotation;
        assert!(half.dot(open).abs() < 0.99);
        frames[0].screen.as_mut().unwrap().openness = 0.5;
        frames[0].screen.as_mut().unwrap().phase = crosswinds_sim::ScreenPhase::Folding;
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_pushable_snapshot(&frames, &positions, &flags, &flags)
        );
        app.update();
        let world = app.world_mut();
        let mut hinges = world.query::<(&ScreenHinge, &Transform)>();
        let closing = hinges
            .iter(world)
            .find(|(hinge, _)| hinge.side > 0.0)
            .unwrap()
            .1
            .rotation;
        assert!(half.dot(closing).abs() > 0.9999);
    }
}
