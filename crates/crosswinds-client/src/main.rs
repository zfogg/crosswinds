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
mod input;
mod match_simulation;
mod presentation;
mod world;
use input::*;
use match_simulation::*;
use presentation::*;
use world::*;
mod art_textures;
mod avatar;
mod background;
mod bindings;
mod campaign_api;
mod campaign_identity;
mod capture_file;
mod cast_visual;
mod cel_shading;
mod core_foliage;
mod deaths;
mod debug_view;
mod devices;
mod fireball;
mod frame_pacing;
mod impact_flash;
mod impact_marks;
mod impacts;
mod ladder;
mod loading;
mod minion_visual;
mod movable_terrain;
mod net;
mod ocean_fft;
mod party_voice;
mod party_voice_audio;
mod player_avatar;
mod player_context;
mod practice;
mod recording;
mod renderer;
mod reticle;
mod role_camera;
mod scenery;
mod screenshots;
mod script;
mod settings;
mod shadow_query;
mod shoreline;
mod shoulder;
mod shutdown;
mod social;
mod sound;
mod spectator;
mod status_visual;
mod storm_bridge;
mod structure_markings;
mod too_small;
mod ui;
mod ultimate_visual;
pub(crate) use ui::campaign_account_ui;
pub(crate) use ui::campaign_queue;
pub(crate) use ui::debrief;
#[cfg(debug_assertions)]
pub(crate) use ui::debug_menu;
pub(crate) use ui::dropdown;
pub(crate) use ui::hero_picker;
pub(crate) use ui::hud;
pub(crate) use ui::hud_input;
pub(crate) use ui::menu;
pub(crate) use ui::minimap;
pub(crate) use ui::modal;
pub(crate) use ui::scoreboard;
pub(crate) use ui::settings_menu;
pub(crate) use ui::spectator_hud;
pub(crate) use ui::team_hud;
pub(crate) use ui::ui_style;
pub(crate) use ui::view_transition;
mod delivery_banner_visual;
mod kestral_visual;
mod passive_effects;
mod priority_stamp_visual;
mod water;
mod wind_ribbon_visual;
mod zone_visual;
use bindings::Control;
use menu::{LiveMatch, Screen};
use shoulder::ShoulderLook;

#[path = "../../logging.rs"]
mod logging;
#[path = "../../play_telemetry.rs"]
mod play_telemetry;
#[path = "../../telemetry_config.rs"]
mod telemetry_config;

fn main() -> AppExit {
    let telemetry = telemetry_config::Telemetry::start("crosswinds-client");
    let shutdown = shutdown::ShutdownHandle::new(move || drop(telemetry));
    logging::init();
    match run(shutdown.clone()) {
        Ok(exit) => exit,
        Err(error) => {
            play_telemetry::ScriptRun::new("client", &gotel::opentelemetry::Context::current())
                .fail("script.configuration");
            let _ = error.print();
            AppExit::from_code(error.exit_code() as u8)
        }
    }
}

fn run(shutdown: shutdown::ShutdownHandle) -> Result<AppExit, clap::Error> {
    let args = screenshots::cli().get_matches();
    if args.get_flag("script-list-builtins") {
        script::print_builtins();
        return Ok(AppExit::Success);
    }
    let list_monitors = args.get_flag("list-monitors");
    let list_speakers = args.get_flag("list-speakers");
    let list_microphones = args.get_flag("list-microphones");
    if list_monitors || list_speakers || list_microphones {
        if list_monitors {
            let exit = devices::print_monitors_headless();
            if exit != AppExit::Success {
                return Ok(exit);
            }
        }
        if list_speakers {
            let output = devices::format_device_list(&devices::enumerate_speakers());
            if !output.is_empty() {
                println!("{output}");
            }
        }
        if list_microphones {
            let output = devices::format_device_list(&devices::enumerate_microphones());
            if !output.is_empty() {
                println!("{output}");
            }
        }
        return Ok(AppExit::Success);
    }
    let cli_devices = devices::CliDeviceOverrides {
        monitor: args.get_one::<String>("monitor").cloned(),
        speakers: args.get_one::<String>("speakers").cloned(),
        microphone: args.get_one::<String>("microphone").cloned(),
    };
    let random_seed = RandomSeedConfig::from_args(&args);
    let invite = args.get_one::<std::path::PathBuf>("invite").cloned();
    let mut sources = script::batch::sources(&args)?;
    let targeted = !sources.is_empty();
    let batch_arena = cfg!(debug_assertions) && args.get_flag("batch-arena");
    let batch_hero = if cfg!(debug_assertions) {
        args.get_one::<String>("batch-hero")
            .and_then(|slug| HeroId::from_slug(slug))
            .unwrap_or(HeroId::Sable)
    } else {
        HeroId::Sable
    };
    if cfg!(debug_assertions) && args.contains_id("batch-hero") && !targeted {
        return Err(screenshots::cli().error(
            clap::error::ErrorKind::MissingRequiredArgument,
            "--batch-hero requires a scripted player",
        ));
    }
    if batch_arena && !targeted {
        return Err(screenshots::cli().error(
            clap::error::ErrorKind::MissingRequiredArgument,
            "--batch-arena requires a scripted player",
        ));
    }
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
        script::batch::validate_local(&sources, batch_arena, batch_hero, random_seed.configured())?;
    }
    let director = if cfg!(debug_assertions) {
        args.get_one::<String>("director-script")
    } else {
        None
    };
    if director.is_some() && !targeted {
        return Err(screenshots::cli().error(
            clap::error::ErrorKind::MissingRequiredArgument,
            "--director-script requires --script-for-player or --script-file-for-player",
        ));
    }
    let director_mode = director.is_some();
    let script = if let Some(source) = director {
        script::Script::director(source).map_err(|error| {
            screenshots::cli().error(clap::error::ErrorKind::InvalidValue, error)
        })?
    } else if targeted || invite.is_some() {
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
            script::run_headless(script, random_seed)
        } else {
            script::run_headless_batch(local_scripts, random_seed)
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
    let start_spectating = cfg!(debug_assertions) && args.get_flag("spectate");
    let spectate_delay = if cfg!(debug_assertions) {
        args.get_one::<u32>("spectate-delay").copied().unwrap_or(0)
    } else {
        0
    };
    let demo_friends = cfg!(debug_assertions) && args.get_flag("demo-friends");
    let screenshots = screenshots::Screenshots::from_args(args, script.has_screenshots())
        .unwrap_or_else(|error| error.exit());
    let scripted = script.is_automated() || targeted || online_script.is_some();
    let automated = scripted || std::env::var_os("CODEX_THREAD_ID").is_some();
    let startup_priority = background::configure(automated);
    let persist_settings = settings::should_persist_settings(
        scripted,
        screenshots.is_requested() || recordings.is_requested(),
        std::env::var_os("CODEX_THREAD_ID").is_some(),
        std::env::var_os("CROSSWINDS_SETTINGS").is_some(),
    );
    let settings = match settings::ClientSettings::load_with_persistence(persist_settings) {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("{error}");
            return Ok(AppExit::error());
        }
    };
    let game = MatchState::new_with_seed(HeroId::Sable, random_seed.seed_for_match());
    let previous = positions(&game);
    let look = ShoulderLook::for_spawn(game.hero.facing.to_array());
    let mut app = App::new();
    app.insert_resource(shutdown)
        .insert_resource(startup_priority);
    if director_mode {
        app.insert_resource(script::DirectorMode);
    }
    let mut primary_window = settings.window();
    if automated {
        primary_window.focused = false;
    }
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(primary_window),
                ..default()
            })
            .set(renderer::plugin())
            .set(background::task_pools(automated))
            .disable::<bevy::audio::AudioPlugin>()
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
        sound::SoundOutputPlugin,
        dropdown::DropdownPlugin,
        impact_flash::ImpactFlashes,
        impact_marks::ImpactMarks,
    ))
    .add_plugins((
        renderer::PersistentPipelineCache,
        art_textures::ArtTextures,
        zone_visual::ZoneVisuals,
        ultimate_visual::UltimateVisuals,
        status_visual::StatusVisuals,
        scoreboard::Scoreboard,
        team_hud::TeamHud,
        practice::Practice,
    ))
    .add_plugins((
        campaign_account_ui::AccountUi,
        campaign_queue::CampaignQueueMenu,
        ladder::CampaignLadder,
        social::FriendsParty,
        spectator::SpectatorPlugin {
            start_spectating,
            delay_seconds: spectate_delay,
        },
        spectator_hud::SpectatorHud,
        player_context::PlayerContexts,
        ui_style::InterfaceStyle,
        too_small::MinimumViewport,
    ))
    .add_plugins(cel_shading::CelShading)
    .add_plugins(movable_terrain::MovableTerrain)
    .add_plugins((
        wind_ribbon_visual::WindRibbonVisual,
        delivery_banner_visual::DeliveryBannerVisual,
        kestral_visual::KestralVisual,
        passive_effects::PassiveEffects,
        priority_stamp_visual::PriorityStampVisual,
        ui::tooltip::TooltipPlugin,
        ui::skill_panel::SkillPanelPlugin,
    ))
    .add_plugins(bevy::feathers::FeathersPlugins)
    .insert_resource(bevy::feathers::theme::UiTheme(
        bevy::feathers::dark_theme::create_dark_theme(),
    ))
    .add_plugins(ui::arena_hud::ArenaHud)
    .add_plugins(frame_pacing::FramePacing)
    .add_systems(Update, background::restore_after_startup)
    .add_plugins((screenshots, recordings))
    .add_plugins(script)
    .add_plugins(script::console::ScriptConsole)
    .add_plugins(script::batch::LocalScriptPlugin(
        local_scripts,
        batch_arena,
        batch_hero,
        director_mode,
        random_seed.configured(),
    ))
    .add_plugins(action_recording::ActionRecording);
    #[cfg(debug_assertions)]
    app.add_plugins((debug_menu::DebugMenu, script::dashboard::ScriptDashboard));
    if demo_friends {
        app.insert_resource(social::DemoFriends);
    }
    app.add_plugins(net::OnlinePlay {
        invite,
        script: online_script,
    })
    .insert_resource(settings)
    .insert_resource(cli_devices)
    .init_resource::<devices::AudioDevices>()
    .init_resource::<settings::DisplayNotice>()
    .init_resource::<settings::DisplaySync>()
    .init_resource::<settings::WindowChrome>()
    .insert_resource(ClearColor(Color::BLACK))
    .insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.77, 0.83, 1.0),
        brightness: 360.0,
        ..default()
    })
    .insert_resource(random_seed)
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
            .after(too_small::measure)
            .run_if(too_small::fits)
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
            cast_visual::present_ultimate_lights,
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
        (settings::select_display_mode, settings::apply_display_mode)
            .chain()
            .after(loading::StartupWindowReveal),
    )
    .add_systems(
        Last,
        (
            settings::enforce_display_limits,
            settings::remember_window_state,
            settings::flush,
        )
            .chain(),
    )
    .add_systems(
        OnEnter(Screen::Playing),
        (
            show_match_hud,
            shoulder::capture_cursor.run_if(too_small::fits),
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
