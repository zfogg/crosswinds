use bevy::{
    input::InputSystems,
    pbr::{DistanceFog, FogFalloff},
    post_process::bloom::Bloom,
    prelude::*,
};
use crosswinds_sim::{
    AbilityId, HERO_RESPAWN_SECONDS, HeroId, MATCH_TICK_HZ, MatchCommand, MatchOutcome, MatchState,
    Player, SimEvent, Team, Terrain,
};

mod action_recording;
mod art_textures;
mod avatar;
mod bindings;
mod campaign_account_ui;
mod campaign_api;
mod campaign_identity;
mod campaign_queue;
mod capture_file;
mod cast_visual;
mod cel_shading;
mod core_foliage;
mod deaths;
mod debrief;
#[cfg(debug_assertions)]
mod debug_menu;
mod debug_view;
mod fireball;
mod frame_pacing;
mod hero_picker;
mod hud;
mod hud_input;
mod impacts;
mod loading;
mod menu;
mod minimap;
mod minion_visual;
mod modal;
mod net;
mod ocean_fft;
mod practice;
mod recording;
mod renderer;
mod reticle;
mod role_camera;
mod scenery;
mod scoreboard;
mod screenshots;
mod script;
mod settings;
mod settings_menu;
mod shadow_query;
mod shoreline;
mod shoulder;
mod sound;
mod status_visual;
mod storm_bridge;
mod structure_markings;
mod team_hud;
mod ui;
mod ui_style;
mod view_transition;
mod water;
mod zone_visual;
use bindings::Control;
use menu::{LiveMatch, Screen};
use shoulder::ShoulderLook;

#[derive(Resource)]
struct Game(MatchState);

#[derive(Resource, Default)]
struct PlayerInput {
    movement: Vec3,
    facing: Vec3,
    pending: Vec<MatchCommand>,
    held_ground_slots: [bool; 4],
    selected_cast: Option<usize>,
    placement: Option<AbilityId>,
}

#[derive(Resource)]
struct PreviousPositions {
    hero: Vec3,
    enemy: Vec3,
}

#[derive(Clone, Copy, Component, Eq, PartialEq, Hash)]
enum Actor {
    Player,
    Enemy,
    Remote(crosswinds_sim::HeroInstanceId),
}

#[derive(Component)]
struct CameraRig;
#[derive(Component)]
struct MatchHud;
#[derive(Component)]
struct TowerVisual(usize, scenery::MapLayer);

#[path = "../../logging.rs"]
mod logging;
#[path = "../../play_telemetry.rs"]
mod play_telemetry;
#[path = "../../telemetry_config.rs"]
mod telemetry_config;

fn main() -> AppExit {
    let _telemetry = telemetry_config::Telemetry::start("crosswinds-client");
    logging::init();
    match run() {
        Ok(exit) => exit,
        Err(error) => {
            play_telemetry::ScriptRun::new("client", &gotel::opentelemetry::Context::current())
                .fail("script.configuration");
            let _ = error.print();
            AppExit::from_code(error.exit_code() as u8)
        }
    }
}

fn run() -> Result<AppExit, clap::Error> {
    let args = screenshots::cli().get_matches();
    if args.get_flag("script-list-builtins") {
        script::print_builtins();
        return Ok(AppExit::Success);
    }
    let invite = args.get_one::<std::path::PathBuf>("invite").cloned();
    let mut sources = script::batch::sources(&args)?;
    let targeted = !sources.is_empty();
    if (targeted || invite.is_some())
        && let Some(primary) = script::primary_source(&args)?
    {
        sources.insert(0, (0, primary));
    }
    let online_script = if invite.is_some() && !sources.is_empty() {
        if !cfg!(debug_assertions) {
            return Err(screenshots::cli().error(
                clap::error::ErrorKind::InvalidValue,
                "Online scripts require a debug client",
            ));
        }
        Some(std::mem::take(&mut sources))
    } else {
        None
    };
    if targeted && invite.is_none() {
        script::batch::validate_local(&sources)?;
    }
    let script = if targeted || invite.is_some() {
        script::Script::empty()
    } else {
        script::Script::from_args(&args)?
    };
    let local_scripts = if targeted && invite.is_none() {
        sources
    } else {
        Vec::new()
    };
    let recordings = recording::Recordings::from_args(&args).unwrap_or_else(|error| error.exit());
    if args.get_flag("headless") {
        if script.has_recording() {
            screenshots::cli()
                .error(
                    clap::error::ErrorKind::ArgumentConflict,
                    "recording commands require a rendered match",
                )
                .exit();
        }
        let result = if local_scripts.is_empty() {
            script::run_headless(script)
        } else {
            script::run_headless_batch(local_scripts)
        };
        return Ok(match result {
            Ok(game) => {
                println!("Script passed at {:.3}s", game.time);
                AppExit::Success
            }
            Err(error) => {
                eprintln!("{error}");
                AppExit::error()
            }
        });
    }
    let screenshots = screenshots::Screenshots::from_args(args, script.has_screenshots())
        .unwrap_or_else(|error| error.exit());
    let settings = settings::ClientSettings::load();
    let game = MatchState::new(HeroId::Sable);
    let previous = positions(&game);
    let look = ShoulderLook::for_spawn(game.hero.facing.to_array());
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(settings.window()),
                ..default()
            })
            .set(renderer::plugin())
            .disable::<bevy::log::LogPlugin>(),
        scenery::MapArt,
        storm_bridge::StormBridge,
        water::GaleWater,
        avatar::HeroArt,
        menu::MatchMenu,
        loading::LoadGaleReach,
        settings_menu::SettingsMenu,
        hud::CombatHud,
        impacts::DamageReadouts,
        minimap::Minimap,
        fireball::Fireballs,
        deaths::DeathFeedback,
        debug_view::DebugViews,
        minion_visual::MinionVisuals,
    ))
    .add_plugins((
        art_textures::ArtTextures,
        zone_visual::ZoneVisuals,
        status_visual::StatusVisuals,
        scoreboard::Scoreboard,
        team_hud::TeamHud,
        practice::Practice,
    ))
    .add_plugins(cel_shading::CelShading)
    .add_plugins(bevy::feathers::FeathersPlugins)
    .insert_resource(bevy::feathers::theme::UiTheme(
        bevy::feathers::dark_theme::create_dark_theme(),
    ))
    .add_plugins((campaign_queue::CampaignQueueMenu, ui_style::InterfaceStyle))
    .add_plugins(ui::arena_hud::ArenaHud)
    .add_plugins(frame_pacing::FramePacing)
    .add_plugins((screenshots, recordings))
    .add_plugins(script)
    .add_plugins(script::console::ScriptConsole)
    .add_plugins(script::batch::LocalScriptPlugin(local_scripts))
    .add_plugins(action_recording::ActionRecording);
    #[cfg(debug_assertions)]
    app.add_plugins((debug_menu::DebugMenu, script::dashboard::ScriptDashboard));
    app.add_plugins(net::OnlinePlay {
        invite,
        script: online_script,
    })
    .insert_resource(settings)
    .insert_resource(ClearColor(HORIZON))
    .insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.77, 0.83, 1.0),
        brightness: 360.0,
        ..default()
    })
    .insert_resource(Game(game))
    .insert_resource(previous)
    .init_resource::<PlayerInput>()
    .init_resource::<shoulder::CameraShake>()
    .init_resource::<cast_visual::ReticleShadow>()
    .insert_resource(look)
    .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
    .add_systems(
        Startup,
        (
            setup,
            reticle::spawn_reticle,
            cast_visual::spawn_arrow,
            cast_visual::spawn_glows,
            sound::load,
        ),
    )
    .add_systems(OnExit(Screen::Playing), clear_cast_target)
    .add_systems(
        PreUpdate,
        (shoulder::update_look, sample_input)
            .chain()
            .after(InputSystems)
            .run_if(script::can_tick)
            .run_if(script::frame_controls)
            .run_if(view_transition::accepts_input)
            .run_if(action_recording::accepting_live_input)
            .run_if(loading::match_frame_ready)
            .run_if(in_state(Screen::Playing)),
    )
    .add_systems(
        Update,
        (
            present_actors.after(shoulder::apply_shake),
            present_camera,
            present_shockwaves,
            cast_visual::present.run_if(in_state(LiveMatch)),
            cast_visual::position_arrow,
            cast_visual::update_reticle_shadow.after(cast_visual::position_arrow),
            cast_visual::present_glows,
            present_towers,
            avatar::animate_joints,
            scenery::animate_cores,
            core_foliage::animate,
            structure_markings::place_arena_healing_mark,
            reticle::update_reticle,
            sound::mix_ambience,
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
            .run_if(script::can_tick)
            .run_if(loading::match_frame_ready)
            .run_if(in_state(LiveMatch)),
    );
    Ok(app.run())
}

const COAST_HAZE_DENSITY: f32 = 0.00155;
const ARENA_HAZE_DENSITY: f32 = 0.00265;

const HORIZON: Color = Color::srgb(0.77, 0.70, 0.79);

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    textures: Res<art_textures::PropTextures>,
) {
    let terrain = Terrain::gale_reach();
    commands.spawn((
        CameraRig,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            far: 2_800.0,
            ..default()
        }),
        view_transition::ViewFrame::default(),
        scenery::storm_sky(&mut images),
        Bloom {
            intensity: 0.11,
            ..Bloom::NATURAL
        },
        DistanceFog {
            color: HORIZON,
            falloff: FogFalloff::ExponentialSquared {
                density: COAST_HAZE_DENSITY,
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
    let campaign_props = scenery::map_props(&mut commands, scenery::MapLayer::Campaign);
    let arena_props = scenery::map_props(&mut commands, scenery::MapLayer::Arena);
    let map_props = [
        (terrain, campaign_props, scenery::MapLayer::Campaign),
        (
            Terrain::the_bellring(),
            arena_props,
            scenery::MapLayer::Arena,
        ),
    ];
    spawn_towers(
        &mut commands,
        &mut meshes,
        &mut materials,
        &textures,
        map_props,
    );
    scenery::build_cores(
        &mut commands,
        &mut meshes,
        &mut materials,
        &textures,
        map_props,
    );
    core_foliage::build(
        &mut commands,
        &mut meshes,
        &mut materials,
        &mut images,
        terrain,
        campaign_props,
    );
    scenery::build_coast(
        &mut commands,
        &mut meshes,
        &mut materials,
        terrain,
        campaign_props,
    );
    shoreline::build(&mut commands, &mut meshes, &mut materials, map_props);
}

fn clear_cast_target(mut input: ResMut<PlayerInput>) {
    input.selected_cast = None;
    input.held_ground_slots = [false; 4];
    input.placement = None;
}

fn sample_input(
    (keys, mouse): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    look: Res<ShoulderLook>,
    game: Res<Game>,
    settings: Res<settings::ClientSettings>,
    mut input: ResMut<PlayerInput>,
    (seats, device): (
        Option<Res<script::ScriptSeats>>,
        Option<Res<script::ScriptDevice>>,
    ),
    (previous, fixed): (Res<PreviousPositions>, Res<Time<Fixed>>),
) {
    let (keys, mouse) = device
        .as_deref()
        .filter(|device| device.fixed)
        .map_or((&*keys, &*mouse), |device| (&device.keys, &device.mouse));
    if !look.captured {
        input.movement = Vec3::ZERO;
        input.held_ground_slots = [false; 4];
        input.selected_cast = None;
        input.placement = None;
        input.pending.retain(|command| {
            look.cursor_mode == hud_input::CursorMode::CombatHud
                && matches!(command, MatchCommand::RankUp { .. })
        });
        return;
    }
    let bindings = settings.bindings();
    let pressed = |control| f32::from(u8::from(bindings.get(control).pressed(keys)));
    input.facing = look.heading() * Vec3::NEG_Z;
    input.movement = look.heading()
        * Vec3::new(
            pressed(Control::Right) - pressed(Control::Left),
            0.0,
            pressed(Control::Back) - pressed(Control::Forward),
        );
    input.placement = None;
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    if look.orbiting() {
        // Keep the marker visible while a held key is inspected from orbit, but
        // cancel if it is released there so a later click cannot cast it.
        if let Some(index) = input.selected_cast {
            if bindings.get(Control::Ability(index)).pressed(keys) {
                input.placement = Some(hero.definition.abilities[index].id);
            } else {
                input.selected_cast = None;
                input.held_ground_slots = [false; 4];
            }
        }
        return;
    }
    let mut casts = [None; 4];
    let cancel = mouse.just_pressed(MouseButton::Right);
    let confirm = mouse.just_pressed(MouseButton::Left);
    if cancel {
        input.selected_cast = None;
        input.held_ground_slots = [false; 4];
    }
    for (index, ability) in hero
        .definition
        .abilities
        .iter()
        .take(casts.len())
        .enumerate()
    {
        let slot = bindings.get(Control::Ability(index));
        if slot.reserved_for_role_camera(keys) {
            input.held_ground_slots[index] = false;
            if input.selected_cast == Some(index) {
                input.selected_cast = None;
            }
            continue;
        }
        if slot.just_pressed(keys) && !cancel {
            input.selected_cast = Some(index);
            input.held_ground_slots = [false; 4];
            input.held_ground_slots[index] = true;
            if settings.values().cast_mode == settings::CastMode::Instant {
                casts[index] = Some(ability.id);
                input.selected_cast = None;
                input.held_ground_slots[index] = false;
            }
        }
    }
    let mut confirmed_cast = false;
    if let Some(index) = input.selected_cast {
        let slot = bindings.get(Control::Ability(index));
        let quick_release = settings.values().cast_mode == settings::CastMode::Quick
            && input.held_ground_slots[index]
            && !slot.pressed(keys);
        if confirm || quick_release {
            casts[index] = Some(hero.definition.abilities[index].id);
            input.selected_cast = None;
            input.held_ground_slots[index] = false;
            confirmed_cast = confirm;
        } else {
            input.placement = Some(hero.definition.abilities[index].id);
        }
    }
    for (slot, ability) in hero.definition.abilities.iter().enumerate() {
        if bindings.get(Control::Rank(slot)).just_pressed(keys) {
            input.pending.push(MatchCommand::RankUp {
                ability: ability.id,
            });
        }
    }
    let mouse_attack = mouse.just_pressed(MouseButton::Left) && !confirmed_cast && !cancel;
    let keyboard_attack = bindings.get(Control::Attack).just_pressed(keys);
    let position = if device.as_ref().is_some_and(|device| device.fixed) {
        Vec3::from_array(hero.position.to_array())
    } else {
        camera_subject_position(&game.0, hero, &previous, fixed.overstep_fraction())
    };
    let target = aim_at_position(&game.0, position, &look);
    // Keep one current aim sample ahead of queued actions until the next game tick.
    input.pending.retain(|command| {
        !matches!(
            command,
            MatchCommand::Aim { .. } | MatchCommand::AimAt { .. }
        )
    });
    input.pending.insert(
        0,
        MatchCommand::AimAt {
            point: target.point.to_array(),
        },
    );
    for ability in casts.into_iter().flatten() {
        input.pending.push(MatchCommand::Cast { ability });
    }
    if keyboard_attack || mouse_attack {
        input.pending.push(MatchCommand::BasicAttack);
    }
}

fn aim_at_reticle(game: &MatchState, look: &ShoulderLook) -> crosswinds_sim::AimContact {
    let origin = Vec3::from_array(game.hero.position.to_array());
    aim_at_position(game, origin, look)
}

fn aim_at_position(
    game: &MatchState,
    origin: Vec3,
    look: &ShoulderLook,
) -> crosswinds_sim::AimContact {
    let camera = look.aim_camera(game.terrain(), origin, game.shortcut_active());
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

fn tick_event_time(match_time: f32, timestep: f32, tick_fraction: f32) -> f32 {
    match_time - timestep * (1.0 - tick_fraction)
}

fn presentation_time(match_time: f32, fixed: &Time<Fixed>) -> f32 {
    match_time
        - fixed
            .timestep()
            .saturating_sub(fixed.overstep())
            .as_secs_f32()
}

type TickReplay<'w> = (
    Option<ResMut<'w, action_recording::History>>,
    Option<ResMut<'w, ShoulderLook>>,
    Option<ResMut<'w, script::ScriptInput>>,
);

type TickAutomation<'w> = (
    Option<ResMut<'w, script::batch::LocalScripts>>,
    Option<ResMut<'w, screenshots::CapturePlan>>,
    Option<ResMut<'w, recording::Recorder>>,
    Option<ResMut<'w, Time<Fixed>>>,
    MessageWriter<'w, AppExit>,
);

fn tick(
    (mut game, mut input, mut previous): (
        ResMut<Game>,
        ResMut<PlayerInput>,
        ResMut<PreviousPositions>,
    ),
    (screen, mut next): (Res<State<Screen>>, ResMut<NextState<Screen>>),
    online: Option<Res<net::Online>>,
    seats: Option<Res<script::ScriptSeats>>,
    (mut history, mut look, mut script): TickReplay,
    (mut batch, mut captures, mut recorder, mut fixed, mut exit): TickAutomation,
    mut transcript: Option<ResMut<script::console::Transcript>>,
) {
    if online.is_some_and(|session| session.round.is_some()) {
        return;
    }
    if let Some(script) = &mut script {
        script.consume_step();
    }
    let time_before = game.0.time;
    *previous = positions(&game.0);
    let replay = history
        .as_mut()
        .and_then(|history| history.next_frame(transcript.as_deref_mut()));
    let replaying = history.as_ref().is_some_and(|history| history.replaying);
    let mut leaving_match = false;
    let previous_outcome = game.0.outcome;
    if let Some(batch) = batch.as_deref_mut().filter(|batch| batch.active()) {
        let before = batch.speed;
        let disposition = batch.step(
            &mut game.0,
            &mut input,
            *screen.get() == Screen::Playing,
            look.as_deref_mut(),
            captures.as_deref_mut(),
            transcript.as_deref_mut(),
        );
        if (before != batch.speed
            || disposition.is_some()
            || captures
                .as_deref()
                .is_some_and(screenshots::CapturePlan::script_captures_pending))
            && let Some(fixed) = &mut fixed
        {
            let overstep = fixed.overstep();
            fixed.discard_overstep(overstep);
        }
        match disposition {
            Some(crosswinds_sim::script::ScriptExit::Match) => {
                leaving_match = true;
                next.set(Screen::Title);
            }
            Some(crosswinds_sim::script::ScriptExit::Crosswinds) => {
                if batch.failure.is_some() {
                    exit.write(AppExit::error());
                } else {
                    next.set_if_different(Screen::Exiting);
                }
                leaving_match = true;
            }
            _ => {}
        }
    } else if let Some(frame) = replay {
        if let Some(look) = &mut look {
            **look = frame.look;
        }
        input.pending.clear();
        game.0.step(frame.commands);
    } else if replaying {
        return;
    } else if *screen.get() == Screen::Playing {
        let movement = MatchCommand::Move {
            direction: input.movement.to_array(),
        };
        let facing = MatchCommand::Face {
            direction: input.facing.to_array(),
        };
        let primary = game.0.hero.instance;
        let actor = seats
            .as_ref()
            .map_or(primary, |seats| seats.controlled(&game.0).instance);
        let commands: Vec<_> = [movement, facing]
            .into_iter()
            .chain(input.pending.drain(..))
            .collect();
        if let (Some(history), Some(look)) = (&mut history, &look) {
            history.capture(
                &game.0,
                look,
                &commands,
                script.as_ref().is_some_and(|script| script.active),
            );
        }
        let background = seats.as_ref().and_then(|seats| seats.background.as_ref());
        if actor == primary && background.is_none() {
            game.0.step(commands);
        } else {
            let background = background.into_iter().flat_map(|(id, input)| {
                [
                    (
                        *id,
                        MatchCommand::Move {
                            direction: input.movement.to_array(),
                        },
                    ),
                    (
                        *id,
                        MatchCommand::Face {
                            direction: input.facing.to_array(),
                        },
                    ),
                ]
            });
            game.0.step_campaign(
                commands
                    .into_iter()
                    .map(|command| (actor, command))
                    .chain(background),
            );
        }
    } else {
        input.pending.clear();
        if let (Some(history), Some(look)) = (&mut history, &look) {
            history.capture(
                &game.0,
                look,
                &[],
                script.as_ref().is_some_and(|script| script.active),
            );
        }
        game.0.step([]);
    }
    if game.0.time > time_before
        && let Some(recorder) = &mut recorder
        && recorder.after_tick(
            time_before == 0.0,
            replaying
                || script.as_ref().is_some_and(|script| script.active)
                || batch.as_ref().is_some_and(|batch| batch.pending()),
        )
        && let Some(fixed) = &mut fixed
    {
        let overstep = fixed.overstep();
        // Preserve the fractional tick so capture doesn't lose clock time when
        // rendering keeps up. Whole catch-up ticks need their own render pass.
        let remainder = overstep.as_nanos() % fixed.timestep().as_nanos();
        fixed.discard_overstep(overstep - std::time::Duration::from_nanos(remainder as u64));
    }
    if !replaying && let Some(history) = &mut history {
        history.observe(&game.0);
    }
    let observe_game = !replaying && gotel::process::application().is_some();
    for event in &game.0.events {
        if observe_game {
            play_telemetry::match_event(event, game.0.time, gotel::opentelemetry::Context::current);
        }
        if let SimEvent::HeroRespawned(team) = event {
            if *team == game.0.hero.team {
                previous.hero = Vec3::from_array(game.0.hero.position.to_array());
            } else {
                previous.enemy = Vec3::from_array(game.0.enemy.position.to_array());
            }
        }
    }
    if observe_game && previous_outcome != game.0.outcome {
        play_telemetry::result(
            game.0.outcome,
            game.0.time,
            &gotel::opentelemetry::Context::current(),
        );
    }
    if !leaving_match && game.0.outcome != MatchOutcome::InProgress {
        next.set(Screen::Results);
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
    (time, game): (Res<Time<Fixed>>, Res<Game>),
    previous: Res<PreviousPositions>,
    look: Res<ShoulderLook>,
    camera: Query<&Transform, (With<CameraRig>, Without<Actor>)>,
    online: Option<Res<net::Online>>,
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
        let hide_avatar = avatar.0 != state.definition.id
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
                let windup = state.attack_pose(seconds_before_tick);
                let (heading, lean) = game.0.cast_view(seconds_before_tick).map_or(
                    (look.heading(), windup * 0.35),
                    |cast| {
                        let aim = Vec3::from_array(cast.direction.to_array()).with_y(0.0);
                        let heading = aim.try_normalize().map_or(look.heading(), |aim| {
                            Transform::IDENTITY.looking_to(aim, Vec3::Y).rotation
                        });
                        (look.heading().slerp(heading, cast.pose), 0.24 * cast.pose)
                    },
                );
                transform.rotation = heading * Quat::from_rotation_z(-lean);
            }
            Actor::Enemy => {
                let facing = Vec3::from_array(state.facing.to_array());
                if let Some(windup) = game.0.basic_windup(state.team, seconds_before_tick) {
                    let aim = Vec3::from_array(windup.direction.to_array()).with_y(0.0);
                    let heading = aim.try_normalize().unwrap_or(facing);
                    transform.look_to(heading, Vec3::Y);
                    transform.rotate_local_z(-0.25 * windup.progress);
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
                transform.rotate_local_z(
                    -0.25
                        * cast.map_or_else(
                            || state.attack_pose(seconds_before_tick),
                            |cast| cast.pose,
                        ),
                );
            }
        }
        standing_rotations.insert(actor, transform.rotation);
    }
}

fn render_hero_position(hero: &(impl crosswinds_sim::Player + ?Sized), alpha: f32) -> Vec3 {
    let old = Vec3::from_array(hero.previous_position().to_array());
    let current = Vec3::from_array(hero.position().to_array());
    if old.distance_squared(current) < 9.0 {
        old.lerp(current, alpha)
    } else {
        current
    }
}

fn camera_subject_position(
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

fn coast_camera(terrain: &Terrain) -> Transform {
    let court = Vec3::from_array(terrain.anchor().position);
    Transform::from_translation(court + Vec3::new(-57.0, 121.0, 105.0))
        .looking_at(court + Vec3::new(15.0, 0.0, -18.0), Vec3::Y)
}

fn present_camera(
    view: role_camera::CameraView,
    time: Res<Time<Fixed>>,
    game: Res<Game>,
    previous: Res<PreviousPositions>,
    look: Res<ShoulderLook>,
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
            let viewed_look = view
                .seats
                .as_ref()
                .map(|seats| seats.look_for(&game.0, viewed, &look))
                .or_else(|| {
                    (viewed.instance_id() != game.0.hero.instance)
                        .then(|| ShoulderLook::for_spawn(viewed.facing().to_array()))
                });
            *transform = viewed_look.as_ref().unwrap_or(&look).camera(
                game.0.terrain(),
                position,
                game.0.shortcut_active(),
            );
        }
    }
}

fn spawn_towers(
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

fn present_towers(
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

fn present_shockwaves(game: Res<Game>, mut gizmos: Gizmos) {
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
    fn the_window_cursor_releases_for_alt_and_tab_and_recaptures_afterward() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
            .init_resource::<settings::ClientSettings>()
            .init_resource::<ShoulderLook>()
            .add_message::<bevy::input::mouse::MouseWheel>()
            .insert_resource(Game(MatchState::new(HeroId::Sable)))
            .add_systems(Update, shoulder::update_look);
        let window = app
            .world_mut()
            .spawn((Window::default(), CursorOptions::default(), PrimaryWindow))
            .id();
        for (pressed, expected) in [
            (&[][..], hud_input::CursorMode::Aim),
            (&[KeyCode::AltLeft][..], hud_input::CursorMode::CombatHud),
            (
                &[KeyCode::AltLeft, KeyCode::Tab][..],
                hud_input::CursorMode::Scoreboard,
            ),
            (&[][..], hud_input::CursorMode::Aim),
        ] {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            for &key in pressed {
                keys.press(key);
            }
            app.update();
            assert_eq!(app.world().resource::<ShoulderLook>().cursor_mode, expected);
            let cursor = app.world().get::<CursorOptions>(window).unwrap();
            assert_eq!(cursor.visible, expected.is_hud());
            assert_eq!(cursor.grab_mode == CursorGrabMode::None, expected.is_hud());
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::AltLeft);
        let shop = app.world_mut().spawn(hud_input::MatchModal::ItemShop).id();
        app.update();
        assert_eq!(
            app.world().resource::<ShoulderLook>().cursor_mode,
            hud_input::CursorMode::Menu
        );
        assert!(app.world().get::<CursorOptions>(window).unwrap().visible);
        app.world_mut().despawn(shop);
        app.update();
        assert_eq!(
            app.world().resource::<ShoulderLook>().cursor_mode,
            hud_input::CursorMode::CombatHud
        );
    }

    #[test]
    fn combat_cursor_freezes_the_full_camera_pose_and_resumes_following_on_release() {
        let game = MatchState::new(HeroId::Sable);
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<ShoulderLook>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, present_camera);
        let camera = app.world_mut().spawn((CameraRig, Transform::IDENTITY)).id();
        app.update();
        let before = *app.world().get::<Transform>(camera).unwrap();
        app.world_mut().resource_mut::<ShoulderLook>().cursor_mode =
            hud_input::CursorMode::CombatHud;
        let game = &mut app.world_mut().resource_mut::<Game>().0;
        game.hero.position += Vec3::Z * 24.0;
        let arrived = positions(game);
        app.insert_resource(arrived);
        app.update();
        assert_eq!(*app.world().get::<Transform>(camera).unwrap(), before);
        app.world_mut().resource_mut::<ShoulderLook>().cursor_mode = hud_input::CursorMode::Aim;
        app.update();
        assert_ne!(*app.world().get::<Transform>(camera).unwrap(), before);
    }

    #[test]
    fn holding_each_role_chord_moves_the_camera_until_either_key_is_released() {
        use crosswinds_sim::TeamRole;

        let game = MatchState::squad_practice(HeroId::Sable);
        let team = game.hero.team;
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<ShoulderLook>()
            .init_resource::<script::ScriptSeats>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, present_camera);
        let camera = app.world_mut().spawn((CameraRig, Transform::IDENTITY)).id();
        app.update();
        let local = *app.world().get::<Transform>(camera).unwrap();
        for (key, role) in [
            (KeyCode::F1, TeamRole::Top),
            (KeyCode::F2, TeamRole::Jungler),
            (KeyCode::F3, TeamRole::Mid),
            (KeyCode::F4, TeamRole::Support),
            (KeyCode::F5, TeamRole::Adc),
        ] {
            for (modifier, released) in [
                (KeyCode::ControlLeft, key),
                (KeyCode::ControlRight, KeyCode::ControlRight),
            ] {
                app.world_mut().resource_mut::<ShoulderLook>().cursor_mode =
                    if modifier == KeyCode::ControlRight {
                        hud_input::CursorMode::CombatHud
                    } else {
                        hud_input::CursorMode::Aim
                    };
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.reset_all();
                keys.press(key);
                app.update();
                assert_eq!(*app.world().get::<Transform>(camera).unwrap(), local);
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(modifier);
                app.update();

                let game = &app.world().resource::<Game>().0;
                let hero = game.hero_instance(role.hero(team)).unwrap();
                let expected = if role == TeamRole::Top {
                    local
                } else {
                    ShoulderLook::for_spawn(hero.facing.to_array()).camera(
                        game.terrain(),
                        render_hero_position(hero, 0.0),
                        game.shortcut_active(),
                    )
                };
                assert_eq!(
                    *app.world().get::<Transform>(camera).unwrap(),
                    expected,
                    "{role:?}"
                );

                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .release(released);
                app.update();
                assert_eq!(*app.world().get::<Transform>(camera).unwrap(), local);
            }
        }
    }

    #[test]
    fn a_stormway_wall_pulls_the_camera_in_without_blocking_the_view_with_the_hero() {
        let mut game = MatchState::new(HeroId::Sable);
        let near_wall = Vec3::new(-12.0, 1.0, 2.35);
        game.hero.position = near_wall.to_array().into();
        let pivot = near_wall + Vec3::Y * shoulder::CAMERA_FOCUS_HEIGHT;
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .insert_resource(ShoulderLook::for_spawn(Vec3::Z.to_array()))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (present_camera, present_actors).chain());
        let camera = app.world_mut().spawn((CameraRig, Transform::IDENTITY)).id();
        let player = app
            .world_mut()
            .spawn((
                Actor::Player,
                avatar::Avatar(HeroId::Sable),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        let enemy = app
            .world_mut()
            .spawn((
                Actor::Enemy,
                avatar::Avatar(HeroId::Sable),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        app.update();
        let near_camera = app.world().get::<Transform>(camera).unwrap().translation;
        assert!(pivot.distance(near_camera) < 1.0, "camera at {near_camera}");
        assert!(
            Terrain::gale_reach()
                .sphere_cast(pivot.to_array(), near_camera.to_array(), 0.22)
                .is_none()
        );
        assert_eq!(
            app.world().get::<Visibility>(player),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(enemy),
            Some(&Visibility::Inherited)
        );

        *app.world_mut().resource_mut::<ShoulderLook>() =
            ShoulderLook::for_spawn(Vec3::NEG_Z.to_array());
        app.update();
        let clear_camera = app.world().get::<Transform>(camera).unwrap().translation;
        assert!(
            pivot.distance(clear_camera) > 4.5,
            "camera at {clear_camera}"
        );
        assert_eq!(
            app.world().get::<Visibility>(player),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn respawn_starts_a_new_interpolation_sample_at_spawn() {
        let map = Terrain::gale_reach();
        let mut game = MatchState::new(HeroId::Sable);
        game.hero.position = Vec3::Y;
        game.hero.health = 0.0;
        let mut app = App::new();
        app.insert_resource(positions(&game))
            .insert_resource(Game(game))
            .insert_resource(State::new(Screen::Playing))
            .init_resource::<PlayerInput>()
            .init_resource::<NextState<Screen>>()
            .add_systems(FixedUpdate, tick);
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<PreviousPositions>().hero, Vec3::Y);
        for _ in 0..3 * MATCH_TICK_HZ {
            app.world_mut().run_schedule(FixedUpdate);
        }
        let spawn = Vec3::from_array(map.hero_spawn(Team::Tide).to_array());
        assert_eq!(
            app.world().resource::<Game>().0.hero.position.to_array(),
            spawn.to_array()
        );
        assert_eq!(app.world().resource::<PreviousPositions>().hero, spawn);
    }

    #[test]
    fn match_input_uses_rebound_movement_cast_and_rank_keys() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        let mut settings = settings::ClientSettings::default();
        settings.change(|values| values.cast_mode = settings::CastMode::Instant);
        settings.rebind(
            Control::Forward,
            bindings::KeyBinding::from_key(KeyCode::KeyE).unwrap(),
        );
        settings.rebind(
            Control::Ability(0),
            bindings::KeyBinding::from_key(KeyCode::KeyQ).unwrap(),
        );
        settings.rebind(
            Control::Rank(1),
            bindings::KeyBinding::from_key(KeyCode::F5).unwrap(),
        );
        let game = MatchState::new(HeroId::Sable);
        app.insert_resource(look)
            .insert_resource(settings)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyE);
        keys.press(KeyCode::KeyQ);
        keys.press(KeyCode::F5);
        keys.press(KeyCode::F2);
        keys.press(KeyCode::F3);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert!(input.movement.x > 0.99);
        assert!(input.pending.iter().any(|command| matches!(
            command,
            MatchCommand::Cast {
                ability: AbilityId::SablePiercingShot
            }
        )));
        let upgrades: Vec<_> = input
            .pending
            .iter()
            .filter_map(|command| match *command {
                MatchCommand::RankUp { ability } => Some(ability),
                _ => None,
            })
            .collect();
        assert_eq!(
            upgrades,
            [AbilityId::SableSidestep, AbilityId::SableSnaringLine]
        );

        app.world_mut()
            .resource_mut::<PlayerInput>()
            .pending
            .clear();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::F2);
        keys.press(KeyCode::F5);
        app.update();
        assert!(
            app.world()
                .resource::<PlayerInput>()
                .pending
                .iter()
                .all(|command| matches!(command, MatchCommand::AimAt { .. }))
        );
    }

    #[test]
    fn ground_skill_waits_for_release_while_the_preview_is_held() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        let game = MatchState::new(HeroId::Ione);
        let mut settings = settings::ClientSettings::default();
        settings.rebind(
            Control::Ability(1),
            bindings::KeyBinding::from_key(KeyCode::F5).unwrap(),
        );
        app.insert_resource(look)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .insert_resource(settings)
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F5);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.placement, Some(AbilityId::IoneGroundSlow));
        assert!(
            input
                .pending
                .iter()
                .all(|command| matches!(command, MatchCommand::AimAt { .. }))
        );

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.placement, None);
        assert!(
            input
                .pending
                .iter()
                .all(|command| matches!(command, MatchCommand::AimAt { .. }))
        );

        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::F5);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::F5);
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
    fn casting_modes_confirm_cancel_and_fire_on_the_correct_input() {
        for mode in [
            settings::CastMode::Regular,
            settings::CastMode::Quick,
            settings::CastMode::Instant,
        ] {
            let mut app = App::new();
            let mut look = ShoulderLook::default();
            look.captured = true;
            let game = MatchState::new(HeroId::Sable);
            let mut settings = settings::ClientSettings::default();
            settings.change(|values| values.cast_mode = mode);
            app.insert_resource(look)
                .insert_resource(positions(&game))
                .insert_resource(Game(game))
                .init_resource::<Time<Fixed>>()
                .insert_resource(settings)
                .init_resource::<PlayerInput>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .add_systems(Update, sample_input);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Digit1);
            app.update();
            let casts = |app: &App| {
                app.world()
                    .resource::<PlayerInput>()
                    .pending
                    .iter()
                    .filter(|command| matches!(command, MatchCommand::Cast { .. }))
                    .count()
            };
            assert_eq!(
                casts(&app),
                usize::from(mode == settings::CastMode::Instant)
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::Digit1);
            app.update();
            assert_eq!(
                casts(&app),
                usize::from(mode != settings::CastMode::Regular)
            );
            if mode == settings::CastMode::Regular {
                app.world_mut()
                    .resource_mut::<ButtonInput<MouseButton>>()
                    .press(MouseButton::Left);
                app.update();
                assert_eq!(casts(&app), 1);
                assert!(
                    !app.world()
                        .resource::<PlayerInput>()
                        .pending
                        .iter()
                        .any(|command| matches!(command, MatchCommand::BasicAttack))
                );
            }
        }
    }

    #[test]
    fn releasing_a_quick_cast_in_orbit_cancels_the_selection() {
        let mut look = ShoulderLook::default();
        look.captured = true;
        let game = MatchState::new(HeroId::Sable);
        let mut app = App::new();
        app.insert_resource(look)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .init_resource::<settings::ClientSettings>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ShoulderLook>()
            .set_test_orbit(true);
        app.update();
        assert!(app.world().resource::<PlayerInput>().placement.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::Digit1);
        app.update();
        assert!(
            app.world()
                .resource::<PlayerInput>()
                .selected_cast
                .is_none()
        );
        app.world_mut()
            .resource_mut::<ShoulderLook>()
            .set_test_orbit(false);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert!(
            !input
                .pending
                .iter()
                .any(|command| matches!(command, MatchCommand::Cast { .. }))
        );
        assert!(
            input
                .pending
                .iter()
                .any(|command| matches!(command, MatchCommand::BasicAttack))
        );
    }

    #[test]
    fn right_click_cancels_a_held_quick_cast_without_casting_on_release() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        let game = MatchState::new(HeroId::Sable);
        app.insert_resource(look)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .init_resource::<settings::ClientSettings>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        assert!(app.world().resource::<PlayerInput>().placement.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::Digit1);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert!(input.placement.is_none());
        assert!(
            input
                .pending
                .iter()
                .all(|command| !matches!(command, MatchCommand::Cast { .. }))
        );
    }

    #[test]
    fn quick_cast_click_confirms_once_and_simultaneous_cancel_wins() {
        for cancel in [false, true] {
            let mut app = App::new();
            let mut look = ShoulderLook::default();
            look.captured = true;
            let game = MatchState::new(HeroId::Sable);
            app.insert_resource(look)
                .insert_resource(positions(&game))
                .insert_resource(Game(game))
                .init_resource::<Time<Fixed>>()
                .init_resource::<settings::ClientSettings>()
                .init_resource::<PlayerInput>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .add_systems(Update, sample_input);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Digit1);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            if cancel {
                mouse.press(MouseButton::Right);
            }
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::Digit1);
            app.update();
            let input = app.world().resource::<PlayerInput>();
            assert!(input.placement.is_none());
            assert_eq!(
                input
                    .pending
                    .iter()
                    .filter(|command| matches!(command, MatchCommand::Cast { .. }))
                    .count(),
                usize::from(!cancel)
            );
            assert!(
                !input
                    .pending
                    .iter()
                    .any(|command| matches!(command, MatchCommand::BasicAttack))
            );
        }
    }

    #[test]
    #[ignore = "requires a running local Spaniel collector"]
    fn cancelled_cast_emits_telemetry_from_the_simulation() {
        let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-client");
        let mut game = MatchState::new(HeroId::Sable);
        let ability = AbilityId::SablePiercingShot;
        assert!(game.cast(ability));
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        game.hero.health = 0.0;
        game.tick(1.0 / 60.0);
        assert!(
            game.events
                .contains(&crosswinds_sim::SimEvent::AbilityCanceled(ability))
        );
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        drop(telemetry);
    }

    #[test]
    fn focused_match_accepts_first_click_and_both_number_rows() {
        let game = MatchState::new(HeroId::Sable);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                17,
            )))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .insert_resource(State::new(Screen::Playing))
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
                .basic_windup(Team::Tide, 0.0)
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
            assert_eq!(
                app.world().resource::<PlayerInput>().placement,
                Some(ability)
            );
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: Key::Character(label.into()),
                state: ButtonState::Released,
                text: None,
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
