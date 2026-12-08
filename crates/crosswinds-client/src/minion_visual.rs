use bevy::{
    asset::RenderAssetUsages, ecs::hierarchy::ChildSpawnerCommands, light::NotShadowCaster,
    mesh::PrimitiveTopology, platform::collections::HashMap, prelude::*,
};
use crosswinds_sim::{
    Combatant, MINION_MODEL_LIFT, MinionKind, SimEvent, Team, minion_geometry as geometry,
};
use gotel::{
    opentelemetry::{
        KeyValue,
        logs::{LogRecord, Logger, LoggerProvider, Severity},
        trace::TraceContextExt,
    },
    process::Span,
};

use crate::{
    Game,
    art_textures::{PropTextures, load_prop_texture},
    deaths::{DeathLog, MINION_FALL_SECONDS},
    menu::LiveMatch,
    presentation_time, tick, tick_event_time,
};

pub(crate) struct MinionVisuals;

const HIT_SECONDS: f32 = 0.22;
const SLASH_SECONDS: f32 = 0.15;
const ARCHER_BOW_CENTER: Vec3 = Vec3::new(0.0, 0.26, -0.04);
const ARCHER_BOW_TILT: f32 = 0.50;
const ARCHER_BOW_RADIUS: f32 = 0.2625;
const ASSET_SPAN: &str = "minion.visuals.prepare";

impl Plugin for MinionVisuals {
    fn build(&self, app: &mut App) {
        app.init_resource::<MinionCombatCues>()
            .add_systems(Startup, build_assets)
            .add_systems(OnEnter(LiveMatch), clear_hits)
            .add_systems(
                FixedUpdate,
                record_hits.after(tick).run_if(in_state(LiveMatch)),
            )
            .add_systems(Update, (present_minions, animate_combat).chain());
    }
}

#[derive(Resource)]
struct MinionAssets {
    hull: Handle<Mesh>,
    fin: Handle<Mesh>,
    shield: Handle<Mesh>,
    halo: Handle<Mesh>,
    bow: Handle<Mesh>,
    crystal: Handle<Mesh>,
    striker: Handle<Mesh>,
    focus: Handle<Mesh>,
    bolt: Handle<Mesh>,
    spark: Handle<Mesh>,
    slash: Handle<Mesh>,
    warning_ring: Handle<Mesh>,
    armor: [Handle<StandardMaterial>; 3],
    string: Handle<StandardMaterial>,
    slash_glow: Handle<StandardMaterial>,
    hot_armor: Handle<StandardMaterial>,
    alarm: Handle<StandardMaterial>,
    brass: Handle<StandardMaterial>,
    lenses: [Handle<StandardMaterial>; 2],
}

fn armor_index(kind: MinionKind) -> usize {
    match kind {
        MinionKind::Warrior => 0,
        MinionKind::Mage => 1,
        MinionKind::Archer => 2,
    }
}

fn ranged_muzzle(kind: MinionKind) -> Vec3 {
    match kind {
        MinionKind::Mage => geometry::MAGE_ORB_CENTER,
        MinionKind::Archer => {
            ARCHER_BOW_CENTER
                + Quat::from_rotation_x(ARCHER_BOW_TILT) * (Vec3::NEG_Z * ARCHER_BOW_RADIUS)
        }
        MinionKind::Warrior => unreachable!("warriors do not fire projectiles"),
    }
}

#[derive(Component)]
struct MinionModel {
    id: u32,
    kind: MinionKind,
    fall_rotation: Option<Quat>,
    animating: bool,
    alert: bool,
}

#[derive(Component)]
struct MinionHull;

#[derive(Component)]
struct MinionShield(f32);

#[derive(Component)]
struct MinionStriker;

#[derive(Component)]
struct MinionEye(usize);

#[derive(Component)]
struct MinionSpark(f32);

#[derive(Component)]
enum MinionEffect {
    Slash,
    Bolt,
}

#[derive(Component)]
struct MinionWarning;

#[derive(Clone, Copy)]
struct StrikeCue {
    at: f32,
    landed: bool,
    destination: Vec3,
}

#[derive(Default)]
struct CombatCue {
    hits: Vec<f32>,
    swing: Option<StrikeCue>,
}

impl CombatCue {
    fn latest_visible_hit(&self, time: f32) -> Option<f32> {
        self.hits
            .iter()
            .copied()
            .filter(|&at| at <= time)
            .max_by(f32::total_cmp)
    }
}

#[derive(Resource, Default)]
struct MinionCombatCues(HashMap<u32, CombatCue>);

type ModelParts<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Visibility,
        Option<&'static MinionShield>,
        Has<MinionStriker>,
        Option<&'static MinionSpark>,
        Option<&'static MinionEffect>,
        Has<MinionHull>,
        Has<MinionWarning>,
        Option<&'static MinionEye>,
        &'static mut MeshMaterial3d<StandardMaterial>,
    ),
    With<Mesh3d>,
>;

fn build_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    textures: Res<PropTextures>,
) {
    let started = std::time::Instant::now();
    let span = Span::start(ASSET_SPAN);
    let mut fallback_count = 0_i64;
    let armor = [
        include_bytes!("../../../assets/textures/minion_warrior.png").as_slice(),
        include_bytes!("../../../assets/textures/minion_mage.png").as_slice(),
        include_bytes!("../../../assets/textures/minion_archer.png").as_slice(),
    ]
    .map(|bytes| {
        let image = load_prop_texture(&mut images, bytes).unwrap_or_else(|_| {
            fallback_count += 1;
            textures.shell.clone()
        });
        materials.add(StandardMaterial {
            base_color_texture: Some(image),
            metallic: 0.16,
            perceptual_roughness: 0.52,
            ..default()
        })
    });
    let lens = |[r, g, b]: [f32; 3]| StandardMaterial {
        base_color: Color::srgb(r, g, b),
        emissive: LinearRgba::rgb(r * 2.0, g * 2.0, b * 2.0),
        ..default()
    };
    let mut slash = Vec::new();
    for segment in 0..8 {
        let edge = |index, outer| {
            let t = index as f32 / 8.0;
            let angle = (t - 0.5) * 1.75;
            let taper = (std::f32::consts::PI * t).sin().max(0.0);
            let radius = if outer { 0.82 } else { 0.82 - 0.11 * taper };
            [radius * angle.sin(), 0.0, -radius * angle.cos()]
        };
        let a = edge(segment, false);
        let b = edge(segment, true);
        let c = edge(segment + 1, true);
        let d = edge(segment + 1, false);
        slash.extend([a, b, c, a, c, d]);
    }
    commands.insert_resource(MinionAssets {
        hull: meshes.add(Sphere::new(0.5).mesh().uv(32, 20)),
        fin: meshes.add(Sphere::new(0.5).mesh().uv(16, 10)),
        shield: meshes.add(
            Cylinder::new(geometry::SHIELD_RADIUS, geometry::SHIELD_DEPTH)
                .mesh()
                .resolution(8),
        ),
        halo: meshes.add(
            Torus::new(0.20, 0.235)
                .mesh()
                .major_resolution(32)
                .minor_resolution(8),
        ),
        bow: meshes.add(
            Torus::new(ARCHER_BOW_RADIUS - 0.0275, ARCHER_BOW_RADIUS + 0.0275)
                .mesh()
                .angle_range(-std::f32::consts::PI..=0.0)
                .major_resolution(22)
                .minor_resolution(8),
        ),
        crystal: meshes.add(Cuboid::from_size(Vec3::splat(geometry::EYE_EDGE))),
        striker: meshes.add(Cuboid::new(0.22, 0.13, 0.46)),
        focus: meshes.add(Sphere::new(geometry::MAGE_ORB_RADIUS).mesh().uv(24, 14)),
        bolt: meshes.add(Cuboid::from_size(Vec3::ONE)),
        spark: meshes.add(Cuboid::new(0.06, 0.24, 0.06)),
        slash: meshes.add(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; slash.len()])
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, slash),
        ),
        warning_ring: meshes.add(Annulus::new(0.62, 0.68).mesh().resolution(30)),
        armor,
        string: materials.add(StandardMaterial {
            base_color: Color::srgb(0.97, 0.84, 0.57),
            perceptual_roughness: 0.8,
            ..default()
        }),
        slash_glow: materials.add(StandardMaterial {
            base_color: Color::srgb(0.75, 0.94, 1.0),
            emissive: LinearRgba::rgb(1.4, 2.9, 3.5),
            cull_mode: None,
            unlit: true,
            ..default()
        }),
        hot_armor: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.69, 0.32),
            emissive: LinearRgba::rgb(2.5, 0.62, 0.08),
            ..default()
        }),
        alarm: materials.add(lens([1.0, 0.83, 0.14])),
        brass: materials.add(StandardMaterial {
            base_color_texture: Some(textures.brass.clone()),
            metallic: 0.12,
            perceptual_roughness: 0.45,
            ..default()
        }),
        lenses: [
            materials.add(lens([0.07, 0.77, 0.98])),
            materials.add(lens([1.0, 0.25, 0.08])),
        ],
    });
    record_asset_preparation(
        span,
        started.elapsed().as_secs_f64() * 1000.0,
        fallback_count,
    );
}

fn record_asset_preparation(span: Span, duration_ms: f64, fallback_count: i64) {
    let outcome = if fallback_count == 0 {
        "ready"
    } else {
        "fallback"
    };
    span.attribute("minion.texture_fallbacks", fallback_count);
    if let Some(meter) = gotel::process::meter("crosswinds") {
        meter
            .f64_histogram("minion.visuals.prepare.duration")
            .with_unit("ms")
            .build()
            .record(duration_ms, &[KeyValue::new("outcome", outcome)]);
    }
    if let Some(app) = gotel::process::application() {
        let context = span.context();
        let span_ref = context.span();
        let trace = span_ref.span_context();
        let logger = app.logger_provider().logger("crosswinds");
        let mut record = logger.create_log_record();
        record.set_event_name(ASSET_SPAN);
        record.set_timestamp(std::time::SystemTime::now());
        record.set_severity_number(if fallback_count == 0 {
            Severity::Info
        } else {
            Severity::Warn
        });
        record.set_body("Minion visual assets prepared".into());
        record.add_attribute("outcome", outcome);
        record.add_attribute("minion.texture_fallbacks", fallback_count);
        record.add_attribute("duration_ms", duration_ms);
        record.set_trace_context(trace.trace_id(), trace.span_id(), Some(trace.trace_flags()));
        logger.emit(record);
    }
    span.finish(outcome, None);
}

fn spawn_role_parts(
    body: &mut ChildSpawnerCommands,
    kind: MinionKind,
    assets: &MinionAssets,
    team: usize,
) {
    let mut part = |mesh: &Handle<Mesh>, paint: &Handle<StandardMaterial>, pose| {
        body.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(paint.clone()), pose));
    };
    match kind {
        MinionKind::Warrior => {
            // Broad armor and a pair of shields frame the animated central blade.
            for side in [-1.0, 1.0] {
                body.spawn((
                    MinionShield(side),
                    Mesh3d(assets.shield.clone()),
                    MeshMaterial3d(assets.brass.clone()),
                    Transform::from_translation(geometry::shield_center(side))
                        .with_scale(geometry::SHIELD_SCALE),
                ));
            }
        }
        MinionKind::Mage => {
            let orb = ranged_muzzle(kind);
            part(
                &assets.focus,
                &assets.lenses[team],
                Transform::from_translation(orb),
            );
            for tilt in [-0.68, 0.68] {
                part(
                    &assets.halo,
                    &assets.brass,
                    Transform::from_translation(orb).with_rotation(Quat::from_rotation_z(tilt)),
                );
            }
            part(
                &assets.shield,
                &assets.brass,
                Transform::from_xyz(0.0, 0.30, 0.0).with_scale(Vec3::new(0.67, 1.0, 0.67)),
            );
        }
        MinionKind::Archer => {
            for side in [-1.0, 1.0] {
                part(
                    &assets.fin,
                    &assets.brass,
                    Transform::from_translation(geometry::archer_fin_center(side))
                        .with_rotation(Quat::from_rotation_y(side * geometry::ARCHER_FIN_YAW))
                        .with_scale(geometry::ARCHER_FIN_SIZE),
                );
            }
            let tilt = Quat::from_rotation_x(ARCHER_BOW_TILT);
            let bow = Transform::from_translation(ARCHER_BOW_CENTER).with_rotation(tilt);
            part(&assets.bow, &assets.brass, bow);
            part(
                &assets.bolt,
                &assets.string,
                bow.with_scale(Vec3::new(2.0 * ARCHER_BOW_RADIUS, 0.016, 0.016)),
            );
            part(
                &assets.bolt,
                &assets.string,
                Transform::from_translation(ARCHER_BOW_CENTER + tilt * (Vec3::NEG_Z * 0.20))
                    .with_rotation(tilt)
                    .with_scale(Vec3::new(0.026, 0.026, 0.45)),
            );
        }
    }
}

fn present_minions(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    assets: Res<MinionAssets>,
    deaths: Res<DeathLog>,
    mut models: Query<(Entity, &mut MinionModel, &mut Transform)>,
) {
    let units = game.0.minions();
    let time = presentation_time(game.0.time, &fixed);
    let mut missing: bevy::platform::collections::HashMap<_, _> =
        units.iter().map(|unit| (unit.id(), unit)).collect();
    let position = |unit: &crosswinds_sim::Minion| {
        let interpolated = unit
            .previous_position()
            .lerp(unit.position, fixed.overstep_fraction());
        Vec3::from_array(interpolated.to_array())
            + Vec3::Y * (MINION_MODEL_LIFT + 0.021 * (time * 9.0 + unit.id() as f32).sin())
    };
    for (entity, mut model, mut transform) in &mut models {
        let Some(unit) = missing.remove(&model.id) else {
            if let Some((impact, started)) = deaths.minion_death(model.id) {
                let fall = ((time - started) / MINION_FALL_SECONDS).clamp(0.0, 1.0);
                let from = *model.fall_rotation.get_or_insert(transform.rotation);
                transform.translation = impact + Vec3::Y * (MINION_MODEL_LIFT - 0.42 * fall * fall);
                transform.rotation = from * Quat::from_rotation_z(fall * 2.4);
                transform.scale = Vec3::splat(geometry::SCALE * (1.0 - 0.8 * fall.powi(3)));
            } else {
                commands.entity(entity).despawn();
            }
            continue;
        };
        if model.fall_rotation.is_some() {
            model.fall_rotation = None;
            transform.scale = Vec3::splat(geometry::SCALE);
        }
        transform.translation = position(unit);
        let rotation = |forward| {
            Transform::IDENTITY
                .looking_to(Vec3::from_array(forward), Vec3::Y)
                .rotation
        };
        transform.rotation = rotation(unit.previous_facing().to_array())
            .slerp(rotation(unit.facing.to_array()), fixed.overstep_fraction());
    }
    for unit in units.iter().filter(|unit| missing.contains_key(&unit.id())) {
        let team_index = match unit.team {
            Team::Tide => 0,
            Team::Gale => 1,
        };
        commands
            .spawn((
                MinionModel {
                    id: unit.id(),
                    kind: unit.kind,
                    fall_rotation: None,
                    animating: true,
                    alert: false,
                },
                Transform::from_translation(position(unit))
                    .looking_to(Vec3::from_array(unit.facing.to_array()), Vec3::Y)
                    .with_scale(Vec3::splat(geometry::SCALE)),
                Visibility::Inherited,
            ))
            .with_children(|body| {
                body.spawn((
                    MinionHull,
                    Mesh3d(assets.hull.clone()),
                    MeshMaterial3d(assets.armor[armor_index(unit.kind)].clone()),
                    Transform::from_scale(geometry::hull_size(unit.kind)),
                ));
                body.spawn((
                    MinionEye(team_index),
                    NotShadowCaster,
                    Mesh3d(assets.crystal.clone()),
                    MeshMaterial3d(assets.lenses[team_index].clone()),
                    Transform::from_translation(geometry::EYE_CENTER)
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)),
                ));
                let stern = if unit.kind == MinionKind::Mage {
                    0.19
                } else {
                    0.28
                };
                body.spawn((
                    NotShadowCaster,
                    Mesh3d(assets.crystal.clone()),
                    MeshMaterial3d(assets.lenses[team_index].clone()),
                    Transform::from_xyz(0.0, 0.07, stern).with_scale(Vec3::new(0.86, 0.22, 0.45)),
                ));
                spawn_role_parts(body, unit.kind, &assets, team_index);
                if unit.kind == MinionKind::Warrior {
                    body.spawn((
                        MinionStriker,
                        NotShadowCaster,
                        Mesh3d(assets.striker.clone()),
                        MeshMaterial3d(assets.brass.clone()),
                        Transform::from_xyz(0.0, 0.0, -0.27),
                    ));
                    body.spawn((
                        MinionEffect::Slash,
                        NotShadowCaster,
                        Mesh3d(assets.slash.clone()),
                        MeshMaterial3d(assets.slash_glow.clone()),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                    ));
                } else {
                    let mage = unit.kind == MinionKind::Mage;
                    body.spawn((
                        MinionEffect::Bolt,
                        NotShadowCaster,
                        Mesh3d(if mage {
                            assets.focus.clone()
                        } else {
                            assets.bolt.clone()
                        }),
                        MeshMaterial3d(assets.lenses[team_index].clone()),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                    ));
                }
                body.spawn((
                    MinionWarning,
                    NotShadowCaster,
                    Mesh3d(assets.warning_ring.clone()),
                    MeshMaterial3d(assets.alarm.clone()),
                    Transform::from_xyz(0.0, -0.43 / geometry::SCALE, 0.0)
                        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                        .with_scale(Vec3::splat(1.0 / geometry::SCALE)),
                    Visibility::Hidden,
                ));
                for angle in [0.1_f32, 1.36, 2.62, 3.88, 5.14] {
                    body.spawn((
                        MinionSpark(angle),
                        NotShadowCaster,
                        Mesh3d(assets.spark.clone()),
                        MeshMaterial3d(assets.hot_armor.clone()),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                    ));
                }
            });
    }
}

fn clear_hits(game: Res<Game>, mut hits: ResMut<MinionCombatCues>) {
    if game.0.time == 0.0 {
        hits.0.clear();
    }
}

fn record_hits(game: Res<Game>, fixed: Res<Time<Fixed>>, mut hits: ResMut<MinionCombatCues>) {
    let now = game.0.time;
    let dt = fixed.timestep().as_secs_f32();
    hits.0.retain(|_, cue| {
        cue.hits.retain(|at| now - at < HIT_SECONDS + dt);
        !cue.hits.is_empty()
            || cue
                .swing
                .is_some_and(|swing| now - swing.at < SLASH_SECONDS + dt)
    });
    for event in &game.0.events {
        match *event {
            SimEvent::MinionStrike {
                id,
                landed,
                tick_fraction,
                position,
            } => {
                let at = tick_event_time(now, dt, tick_fraction);
                hits.0.entry(id).or_default().swing = Some(StrikeCue {
                    at,
                    landed,
                    destination: Vec3::from_array(position.to_array())
                        + Vec3::Y * MINION_MODEL_LIFT,
                });
            }
            SimEvent::Damage(damage) if damage.amount > 0.0 => {
                if let Combatant::Minion { id, .. } = damage.target {
                    hits.0.entry(id).or_default().hits.push(tick_event_time(
                        now,
                        dt,
                        damage.tick_fraction,
                    ));
                }
            }
            _ => {}
        }
    }
}

fn animate_combat(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    hits: Res<MinionCombatCues>,
    assets: Res<MinionAssets>,
    mut models: Query<(&mut MinionModel, &Children, &Transform), Without<Mesh3d>>,
    mut parts: ModelParts,
) {
    let time = presentation_time(game.0.time, &fixed);
    let before_tick = game.0.time - time;
    for (mut model, children, root) in &mut models {
        let pulse = |at: Option<f32>, duration: f32| {
            at.map_or(0.0, |at| {
                let age = time - at;
                if age < 0.0 {
                    0.0
                } else {
                    (1.0 - age / duration).clamp(0.0, 1.0)
                }
            })
        };
        let cue = hits.0.get(&model.id);
        let hit = pulse(
            cue.and_then(|cue| cue.latest_visible_hit(time)),
            HIT_SECONDS,
        );
        let swing = cue.and_then(|cue| cue.swing);
        let released = pulse(swing.map(|swing| swing.at), SLASH_SECONDS);
        let landed = swing.is_some_and(|swing| swing.landed);
        let contact = if landed { released } else { 0.0 };
        let unit = game.0.minion(model.id);
        let pose = unit.map_or(0.0, |unit| unit.attack_pose(before_tick));
        let alert = unit.is_some_and(|unit| unit.focused_hero().is_some());
        let animating = pose != 0.0 || released > 0.0 || hit > 0.0;
        if !animating && !model.animating && alert == model.alert {
            continue;
        }
        model.animating = animating;
        model.alert = alert;
        // The release cue covers the final swing even if the attacker died in the trade.
        let attack = if unit.is_some() { pose } else { released };
        let bracing = (-attack).max(0.0);
        let thrust = attack.max(0.0);
        let recoil = hit * (hit * std::f32::consts::TAU).cos();
        for child in children.iter() {
            let Ok((
                mut pose,
                mut visibility,
                shield,
                striker,
                spark,
                effect,
                hull,
                warning,
                eye,
                mut material,
            )) = parts.get_mut(child)
            else {
                continue;
            };
            if warning {
                *visibility = if alert {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
            if let Some(shield) = shield {
                let side = shield.0;
                pose.rotation =
                    Quat::from_rotation_y(
                        side * (geometry::SHIELD_YAW + bracing * 0.8 - thrust * 0.34),
                    ) * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2 + recoil * 0.24);
                pose.translation.z = geometry::shield_center(side).z - thrust * 0.13;
            }
            if striker {
                pose.translation.z = -0.27 - 0.53 * thrust + 0.22 * bracing;
                pose.rotation = Quat::from_rotation_x(-0.72 * bracing + 0.12 * thrust);
                pose.scale = Vec3::new(
                    1.0 + 0.3 * contact,
                    1.0 + 0.4 * contact,
                    0.43 + 0.57 * thrust,
                );
            }
            if matches!(effect, Some(MinionEffect::Slash)) {
                *visibility = if released > 0.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                let progress = 1.0 - released;
                let width = if landed { 1.0 } else { 0.66 };
                pose.translation =
                    Vec3::new(0.0, 0.12 + progress * 0.14, -progress * 0.20) / geometry::SCALE;
                pose.rotation = Quat::from_rotation_y(-0.64 + progress * 1.55)
                    * Quat::from_rotation_z(0.31 - progress * 0.62);
                pose.scale = Vec3::new(width * released.sqrt(), 1.0, 1.08 + 0.24 * progress)
                    / geometry::SCALE;
            }
            if matches!(effect, Some(MinionEffect::Bolt)) {
                *visibility = Visibility::Hidden;
                if let Some(shot) = swing.filter(|shot| shot.landed && released > 0.0) {
                    let muzzle = ranged_muzzle(model.kind);
                    let destination = (root.rotation.inverse()
                        * (shot.destination - root.translation))
                        / root.scale;
                    let flight = destination - muzzle;
                    pose.translation = muzzle + flight * (1.0 - released);
                    pose.rotation =
                        Quat::from_rotation_arc(Vec3::Z, flight.try_normalize().unwrap_or(Vec3::Z));
                    pose.scale = if model.kind == MinionKind::Mage {
                        Vec3::splat(0.68 + 0.7 * released)
                    } else {
                        Vec3::new(0.055, 0.055, 0.52)
                    };
                    *visibility = Visibility::Inherited;
                }
            }
            if let Some(spark) = spark {
                *visibility = if hit > 0.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                let phase = 1.0 - hit;
                let direction = Vec3::new(spark.0.cos(), 0.0, spark.0.sin());
                pose.translation =
                    direction * (0.29 + phase * 0.54) + Vec3::Y * (0.15 + phase * 0.31);
                pose.rotation = Quat::from_rotation_arc(Vec3::Y, (direction + Vec3::Y).normalize());
                pose.scale = Vec3::new(hit, hit * 1.55, hit);
            }
            if hull {
                pose.translation = Vec3::new(
                    0.09 * recoil,
                    0.10 * recoil,
                    0.14 * hit + 0.13 * bracing - 0.15 * thrust,
                );
                pose.rotation = Quat::from_rotation_x(0.32 * bracing - 0.22 * thrust)
                    * Quat::from_rotation_z(0.58 * recoil);
                let wanted = if hit > 0.15 {
                    &assets.hot_armor
                } else {
                    &assets.armor[armor_index(model.kind)]
                };
                if material.0 != *wanted {
                    material.0 = wanted.clone();
                }
            }
            if let Some(eye) = eye {
                let wanted = if alert {
                    &assets.alarm
                } else {
                    &assets.lenses[eye.0]
                };
                if material.0 != *wanted {
                    material.0 = wanted.clone();
                }
                pose.scale = Vec3::splat(1.0 + 0.75 * bracing + 0.35 * contact);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upcoming_impact_does_not_hide_a_visible_hit_reaction() {
        let cue = CombatCue {
            hits: vec![1.0, 1.09, 1.07],
            swing: Some(StrikeCue {
                at: 1.08,
                landed: true,
                destination: Vec3::ZERO,
            }),
        };
        assert_eq!(cue.latest_visible_hit(1.05), Some(1.0));
        assert_eq!(cue.latest_visible_hit(1.08), Some(1.07));
        assert_eq!(cue.latest_visible_hit(1.10), Some(1.09));
    }
}
