use bevy::{
    audio::{AudioSink, AudioSinkPlayback, Decodable, GlobalVolume, PlaybackMode, Source, Volume},
    prelude::*,
};
use crosswinds_sim::{AbilityId, AttackOutcome, AttackResolution, CombatBody, Combatant, SimEvent};
use gotel::opentelemetry::{Context, trace::SpanKind};

use crate::{
    Game,
    devices::{CliDeviceOverrides, DeviceSelection, open_output_sink},
    menu::Screen,
    settings::ClientSettings,
};

/// Replaces Bevy's default `AudioPlugin` so audio playback routes through the
/// player's selected speaker device (`--speakers` or `settings.ron`) and
/// hot-swaps live when changed in Settings.
pub(crate) struct SoundOutputPlugin;

impl Plugin for SoundOutputPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<AudioSource>()
            .init_resource::<GlobalVolume>()
            .init_resource::<SoundOutput>()
            .add_systems(
                PostUpdate,
                (
                    sync_output_device,
                    play_queued_audio,
                    cleanup_finished_audio,
                )
                    .chain(),
            );
    }
}

#[derive(Resource, Default)]
struct SoundOutput {
    stream: Option<rodio::MixerDeviceSink>,
    initialized: bool,
    active_saved: Option<DeviceSelection>,
    active_cli: Option<String>,
}

fn sync_output_device(
    mut commands: Commands,
    mut output: ResMut<SoundOutput>,
    settings: Option<Res<ClientSettings>>,
    cli_devices: Option<Res<CliDeviceOverrides>>,
    active_sinks: Query<(Entity, &PlaybackSettings), With<AudioSink>>,
) {
    let desired_saved = settings
        .as_deref()
        .and_then(|s| s.values().speakers.clone());
    let desired_cli = cli_devices.as_deref().and_then(|c| c.speakers.clone());
    if output.initialized
        && output.active_saved == desired_saved
        && output.active_cli == desired_cli
    {
        return;
    }
    let switching = output.initialized;
    let source_label = if desired_cli.is_some() {
        "cli"
    } else if desired_saved.is_some() {
        "settings"
    } else {
        "default"
    };
    let (stream, fallback) = match open_output_sink(desired_saved.as_ref(), desired_cli.as_deref())
    {
        Ok((sink, used_fallback)) => (Some(sink), used_fallback),
        Err(error) => {
            warn!("No audio output device available: {error}");
            (None, true)
        }
    };
    output.stream = stream;
    output.initialized = true;
    output.active_saved = desired_saved;
    output.active_cli = desired_cli;

    if switching {
        for (entity, playback) in &active_sinks {
            match playback.mode {
                PlaybackMode::Loop | PlaybackMode::Once | PlaybackMode::Remove => {
                    commands.entity(entity).remove::<AudioSink>();
                }
                PlaybackMode::Despawn => {
                    commands.entity(entity).despawn();
                }
            }
        }
    }

    let span = gotel::process::Span::at(
        "audio.output_configured",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    span.attribute("audio.selection_source", source_label);
    span.attribute("audio.fallback", fallback);
    span.attribute("audio.available", output.stream.is_some());
    span.finish(
        if output.stream.is_some() {
            "ready"
        } else {
            "unavailable"
        },
        None,
    );
}

fn play_queued_audio(
    mut commands: Commands,
    output: Res<SoundOutput>,
    audio_sources: Res<Assets<AudioSource>>,
    global_volume: Res<GlobalVolume>,
    queued: Query<(Entity, &AudioPlayer<AudioSource>, &PlaybackSettings), Without<AudioSink>>,
) {
    let Some(stream) = output.stream.as_ref() else {
        // Without an audio device, drain one-shot entities immediately so they
        // never accumulate over a match, while keeping looping sources queued.
        for (entity, _, settings) in &queued {
            match settings.mode {
                PlaybackMode::Despawn => commands.entity(entity).despawn(),
                PlaybackMode::Remove => {
                    commands
                        .entity(entity)
                        .remove::<(AudioPlayer<AudioSource>, PlaybackSettings)>();
                }
                PlaybackMode::Once | PlaybackMode::Loop => {}
            }
        }
        return;
    };
    let mixer = stream.mixer();
    for (entity, source_handle, settings) in &queued {
        let Some(audio_source) = audio_sources.get(&source_handle.0) else {
            continue;
        };
        let player = rodio::Player::connect_new(mixer);
        let decoder = audio_source.decoder();
        match settings.mode {
            PlaybackMode::Loop => match (settings.start_position, settings.duration) {
                (Some(start), Some(duration)) => {
                    player.append(
                        decoder
                            .skip_duration(start)
                            .take_duration(duration)
                            .repeat_infinite(),
                    );
                }
                (Some(start), None) => {
                    player.append(decoder.skip_duration(start).repeat_infinite());
                }
                (None, Some(duration)) => {
                    player.append(decoder.take_duration(duration).repeat_infinite());
                }
                (None, None) => player.append(decoder.repeat_infinite()),
            },
            PlaybackMode::Once | PlaybackMode::Despawn | PlaybackMode::Remove => {
                match (settings.start_position, settings.duration) {
                    (Some(start), Some(duration)) => {
                        player.append(decoder.skip_duration(start).take_duration(duration));
                    }
                    (Some(start), None) => {
                        player.append(decoder.skip_duration(start));
                    }
                    (None, Some(duration)) => {
                        player.append(decoder.take_duration(duration));
                    }
                    (None, None) => player.append(decoder),
                }
            }
        }
        let mut sink = AudioSink::new(player);
        if settings.muted {
            sink.mute();
        }
        sink.set_speed(settings.speed);
        sink.set_volume(settings.volume * global_volume.volume);
        if settings.paused {
            sink.pause();
        }
        commands.entity(entity).insert(sink);
    }
}

fn cleanup_finished_audio(
    mut commands: Commands,
    playing: Query<(Entity, &AudioSink, &PlaybackSettings), With<AudioPlayer<AudioSource>>>,
) {
    for (entity, sink, settings) in &playing {
        if !sink.empty() {
            continue;
        }
        match settings.mode {
            PlaybackMode::Despawn => commands.entity(entity).despawn(),
            PlaybackMode::Remove => {
                commands
                    .entity(entity)
                    .remove::<(AudioPlayer<AudioSource>, AudioSink, PlaybackSettings)>();
            }
            PlaybackMode::Once | PlaybackMode::Loop => {}
        }
    }
}

const CUE_COUNT: usize = 33;
const BARGE_ARRIVAL: usize = 12;
const SABLE_RHYTHM: usize = 28;

#[derive(Resource)]
pub(crate) struct CombatSounds([Handle<AudioSource>; CUE_COUNT]);

impl CombatSounds {
    pub(crate) fn play_sable_rhythm(&self, commands: &mut Commands, volume: f32) {
        if volume > 0.0 {
            commands.spawn((
                AudioPlayer::new(self.0[SABLE_RHYTHM].clone()),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
            ));
        }
    }
}

#[derive(Resource)]
pub(crate) struct PresenceSounds {
    online: Handle<AudioSource>,
    offline: Handle<AudioSource>,
}

impl PresenceSounds {
    pub(crate) fn play(&self, commands: &mut Commands, online: bool, master: f32) {
        if master > 0.0 {
            let cue = if online { &self.online } else { &self.offline };
            commands.spawn((
                AudioPlayer::new(cue.clone()),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(master * 0.36)),
            ));
        }
    }
}

impl CombatSounds {
    pub(crate) fn play_barge_arrival(&self, commands: &mut Commands, master: f32) {
        if master > 0.0 {
            commands.spawn((
                AudioPlayer::new(self.0[BARGE_ARRIVAL].clone()),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(master * 0.65)),
            ));
        }
    }
}

#[derive(Component)]
pub(crate) struct CoastAmbience;

pub(crate) fn load(mut commands: Commands, mut assets: ResMut<Assets<AudioSource>>) {
    let mut cue = |bytes: &'static [u8]| {
        assets.add(AudioSource {
            bytes: bytes.into(),
        })
    };
    commands.insert_resource(CombatSounds([
        cue(include_bytes!("../../../assets/audio/release.ogg")),
        cue(include_bytes!("../../../assets/audio/hit.ogg")),
        cue(include_bytes!("../../../assets/audio/miss.ogg")),
        cue(include_bytes!("../../../assets/audio/cover.ogg")),
        cue(include_bytes!("../../../assets/audio/ability.ogg")),
        cue(include_bytes!("../../../assets/audio/rank.ogg")),
        cue(include_bytes!("../../../assets/audio/anchor.ogg")),
        cue(include_bytes!("../../../assets/audio/hero-fall.ogg")),
        cue(include_bytes!("../../../assets/audio/minion-break.ogg")),
        cue(include_bytes!("../../../assets/audio/minion-strike.ogg")),
        cue(include_bytes!("../../../assets/audio/cast-charge.ogg")),
        cue(include_bytes!("../../../assets/audio/cast-fizzle.ogg")),
        cue(include_bytes!("../../../assets/audio/bellring-chime.ogg")),
        cue(include_bytes!("../../../assets/audio/brann-charge.ogg")),
        cue(include_bytes!("../../../assets/audio/brann-guard.ogg")),
        cue(include_bytes!("../../../assets/audio/brann-sweep.ogg")),
        cue(include_bytes!("../../../assets/audio/brann-shockwave.ogg")),
        cue(include_bytes!("../../../assets/audio/sable-shot.ogg")),
        cue(include_bytes!("../../../assets/audio/sable-step.ogg")),
        cue(include_bytes!("../../../assets/audio/sable-snare.ogg")),
        cue(include_bytes!("../../../assets/audio/sable-volley.ogg")),
        cue(include_bytes!("../../../assets/audio/ione-orb.ogg")),
        cue(include_bytes!("../../../assets/audio/ione-slow.ogg")),
        cue(include_bytes!("../../../assets/audio/ione-shield.ogg")),
        cue(include_bytes!("../../../assets/audio/ione-storm.ogg")),
        cue(include_bytes!("../../../assets/audio/pip-dash.ogg")),
        cue(include_bytes!("../../../assets/audio/pip-parcel.ogg")),
        cue(include_bytes!(
            "../../../assets/audio/pip-priority-ready.ogg"
        )),
        cue(include_bytes!("../../../assets/audio/sable-rhythm.ogg")),
        cue(include_bytes!("../../../assets/audio/kestral-belay.ogg")),
        cue(include_bytes!("../../../assets/audio/kestral-crosscut.ogg")),
        cue(include_bytes!("../../../assets/audio/kestral-vault.ogg")),
        cue(include_bytes!("../../../assets/audio/kestral-mooring.ogg")),
    ]));
    commands.insert_resource(PresenceSounds {
        online: cue(include_bytes!("../../../assets/audio/friend-online.ogg")),
        offline: cue(include_bytes!("../../../assets/audio/friend-offline.ogg")),
    });
    commands.spawn((
        CoastAmbience,
        AudioPlayer::new(cue(include_bytes!(
            "../../../assets/audio/gale-reach-ambience.ogg"
        ))),
        PlaybackSettings::LOOP.with_volume(Volume::SILENT),
    ));
}

pub(crate) fn mix_ambience(
    time: Res<Time<Real>>,
    settings: Res<ClientSettings>,
    screen: Res<State<Screen>>,
    game: Res<Game>,
    mut ambience: Query<&mut AudioSink, With<CoastAmbience>>,
) {
    let Ok(mut sink) = ambience.single_mut() else {
        return;
    };
    let master = settings.master_volume();
    if master == 0.0 {
        sink.set_volume(Volume::SILENT);
        return;
    }
    let target = if screen.get().match_is_live() {
        if game.0.shortcut_active() { 0.26 } else { 0.19 }
    } else {
        0.085
    } * master;
    let current = sink.volume().to_linear();
    let blend = 1.0 - (-2.0 * time.delta_secs()).exp();
    sink.set_volume(Volume::Linear(current + (target - current) * blend));
}

pub(crate) fn play(
    mut commands: Commands,
    game: Res<Game>,
    sounds: Res<CombatSounds>,
    settings: Res<ClientSettings>,
) {
    let master = settings.master_volume();
    if master == 0.0 {
        return;
    }
    let mut gains = [0.0_f32; CUE_COUNT];
    let player = game.0.hero.combatant();
    let position = Vec3::from_array(game.0.hero.position.to_array());
    for event in &game.0.events {
        let (index, gain) = match event {
            SimEvent::PriorityParcel {
                owner,
                position: origin,
                transition: crosswinds_sim::DeliveryTransition::Ready,
            } => (
                27,
                0.55 * ability_distance_gain(
                    *owner == game.0.hero.instance,
                    origin.distance(game.0.hero.position),
                ),
            ),
            SimEvent::AttackStarted {
                source,
                position: origin,
            } if *source != player => (
                10,
                0.53 * nearby_attack(origin.distance(game.0.hero.position)),
            ),
            SimEvent::AttackReleased {
                source,
                position: origin,
            } => {
                let gain = if *source == player {
                    0.50
                } else {
                    0.46 * nearby_attack(origin.distance(game.0.hero.position))
                };
                (0, gain)
            }
            SimEvent::AttackResolved(attack) => attack_cue(*attack, player, position),
            SimEvent::CastStarted { caster, .. } => {
                let Some(caster) = game.0.hero_instance(*caster) else {
                    continue;
                };
                (
                    10,
                    0.40 * ability_distance_gain(
                        caster.instance == game.0.hero.instance,
                        caster.position.distance(game.0.hero.position),
                    ),
                )
            }
            SimEvent::CastEnded {
                caster,
                ability,
                released: true,
            } => {
                let Some(caster) = game.0.hero_instance(*caster) else {
                    continue;
                };
                (
                    ability_cue(*ability),
                    0.60 * ability_distance_gain(
                        caster.instance == game.0.hero.instance,
                        caster.position.distance(game.0.hero.position),
                    ),
                )
            }
            SimEvent::AbilityCanceled(_) if game.0.hero.health > 0.0 => (11, 0.35),
            SimEvent::AbilityRanked(_) | SimEvent::LevelUp => (5, 0.48),
            SimEvent::AnchorOpened | SimEvent::AnchorClosed => (6, 0.58),
            SimEvent::Death(death) => match death.victim {
                Combatant::Hero { .. } => (7, 0.70),
                Combatant::Minion { .. } => {
                    let distance = (death.position - game.0.hero.position).length();
                    (8, 0.32 * (1.0 - distance / 16.0).max(0.0))
                }
                Combatant::Tower { .. } | Combatant::Barge { .. } => continue,
            },
            SimEvent::MinionStrike {
                position, landed, ..
            } => {
                let distance = position.distance(game.0.hero.position);
                if *landed {
                    (9, 0.56 * (1.0 - distance / 13.0).max(0.0))
                } else {
                    (2, 0.22 * (1.0 - distance / 9.0).max(0.0))
                }
            }
            _ => continue,
        };
        gains[index] = gains[index].max(gain);
    }
    for (cue, gain) in sounds.0.iter().zip(gains) {
        if gain > 0.0 {
            commands.spawn((
                AudioPlayer::new(cue.clone()),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(master * gain)),
            ));
        }
    }
}

fn ability_cue(ability: AbilityId) -> usize {
    13 + ability.meta().sound_cue
}

fn nearby_attack(distance: f32) -> f32 {
    (1.0 - distance / 16.0).max(0.0)
}

fn ability_distance_gain(local: bool, distance: f32) -> f32 {
    if local { 1.0 } else { nearby_attack(distance) }
}

fn attack_cue(attack: AttackResolution, player: Combatant, position: Vec3) -> (usize, f32) {
    let (index, gain) = match attack.outcome {
        AttackOutcome::Hit => (1, 0.58),
        AttackOutcome::Missed => (2, 0.20),
        AttackOutcome::Blocked => (3, 0.35),
    };
    if attack.source == player {
        return (index, gain);
    }
    let distance = position.distance(Vec3::from_array(attack.position.to_array()));
    let nearby = nearby_attack(distance);
    let background = if attack.outcome == AttackOutcome::Missed {
        0.0
    } else {
        0.65 * nearby
    };
    (index, gain * background)
}

#[cfg(test)]
mod tests {
    use bevy::audio::Decodable;

    use super::*;

    #[test]
    fn combat_cues_distinguish_our_shots_from_nearby_and_distant_impacts() {
        let game = crosswinds_sim::MatchState::new(crosswinds_sim::HeroId::Sable);
        let player = game.hero.combatant();
        let enemy = game.enemy.combatant();
        let mut attack = AttackResolution {
            source: player,
            outcome: AttackOutcome::Missed,
            position: crosswinds_sim::Terrain::gale_reach().core_position(game.enemy.team),
        };
        assert_eq!(attack_cue(attack, player, Vec3::ZERO), (2, 0.20));
        attack.source = enemy;
        assert_eq!(attack_cue(attack, player, Vec3::ZERO), (2, 0.0));
        attack.outcome = AttackOutcome::Hit;
        assert_eq!(attack_cue(attack, player, Vec3::ZERO), (1, 0.0));
        let near = Vec3::from_array(attack.position.to_array()) + Vec3::X;
        let (cue, gain) = attack_cue(attack, player, near);
        assert_eq!(cue, 1);
        assert!((0.0..0.58).contains(&gain));
        assert!(gain > 0.0);
    }

    #[test]
    fn ability_cues_fade_with_distance_but_local_cues_keep_their_volume() {
        assert_eq!(ability_distance_gain(true, 100.0), 1.0);
        assert_eq!(ability_distance_gain(false, 0.0), 1.0);
        assert_eq!(ability_distance_gain(false, 8.0), 0.5);
        assert_eq!(ability_distance_gain(false, 16.0), 0.0);
    }

    #[test]
    fn cast_events_spawn_the_expected_audio_only_for_nearby_casters() {
        let mut game = crosswinds_sim::MatchState::new(crosswinds_sim::HeroId::Sable);
        game.enemy.position = game.hero.position + Vec3::X * 8.0;
        let caster = game.enemy.instance;
        let ability = crosswinds_sim::AbilityId::SablePiercingShot;
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .init_resource::<ClientSettings>()
            .insert_resource(Game(game))
            .add_systems(Startup, load)
            .add_systems(Update, play);
        app.update();
        app.world_mut().resource_mut::<Game>().0.events = vec![
            SimEvent::CastStarted { caster, ability },
            SimEvent::CastEnded {
                caster,
                ability,
                released: true,
            },
        ];
        app.update();
        let expected = {
            let sounds = app.world().resource::<CombatSounds>();
            [sounds.0[10].id(), sounds.0[ability_cue(ability)].id()]
        };
        let mut cues = app
            .world_mut()
            .query_filtered::<(&AudioPlayer, &PlaybackSettings), Without<CoastAmbience>>();
        let played: Vec<_> = cues
            .iter(app.world())
            .map(|(player, settings)| (player.0.id(), settings.volume.to_linear()))
            .collect();
        assert_eq!(played.len(), 2);
        assert!(
            played
                .iter()
                .any(|(id, gain)| *id == expected[0] && *gain > 0.0)
        );
        assert!(
            played
                .iter()
                .any(|(id, gain)| *id == expected[1] && *gain > 0.0)
        );
        let mut entities = app
            .world_mut()
            .query_filtered::<Entity, (With<AudioPlayer>, Without<CoastAmbience>)>();
        let entities: Vec<_> = entities.iter(app.world()).collect();
        for entity in entities {
            app.world_mut().despawn(entity);
        }
        {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.0.enemy.position = game.0.hero.position + Vec3::X * 20.0;
        }
        app.update();
        assert_eq!(cues.iter(app.world()).count(), 0);
    }

    #[test]
    fn every_ability_maps_to_an_in_bounds_cue_and_kestral_has_distinct_cues() {
        for hero in crosswinds_sim::HeroDefinition::roster() {
            for ability in &hero.abilities {
                assert!(
                    ability_cue(ability.id) < CUE_COUNT,
                    "{:?} mapped out of bounds",
                    ability.id
                );
            }
        }
        let kestral_cues = [
            ability_cue(AbilityId::KestralBelayLine),
            ability_cue(AbilityId::KestralCrossCut),
            ability_cue(AbilityId::KestralLeewardVault),
            ability_cue(AbilityId::KestralTempestMooring),
        ];
        assert_eq!(kestral_cues, [29, 30, 31, 32]);
    }

    #[test]
    fn shipped_cues_decode_without_an_asset_directory() {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .add_systems(Startup, load);
        app.update();
        let sounds = app.world().resource::<CombatSounds>();
        let presence = app.world().resource::<PresenceSounds>();
        let assets = app.world().resource::<Assets<AudioSource>>();
        for cue in sounds.0.iter().chain([&presence.online, &presence.offline]) {
            assert!(
                assets
                    .get(cue)
                    .unwrap()
                    .decoder()
                    .any(|sample| sample != 0.0)
            );
        }
        let mut ambience = app
            .world_mut()
            .query_filtered::<&AudioPlayer, With<CoastAmbience>>();
        let ambience = ambience.single(app.world()).unwrap();
        let asset = app
            .world()
            .resource::<Assets<AudioSource>>()
            .get(&ambience.0)
            .unwrap();
        assert!(
            asset
                .decoder()
                .take(48_000)
                .any(|sample| sample.abs() > 0.02)
        );
    }

    #[test]
    fn no_output_stream_cleans_up_one_shot_audio_without_dropping_loops() {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .init_resource::<GlobalVolume>()
            .init_resource::<SoundOutput>()
            .add_systems(PostUpdate, play_queued_audio);
        let cue = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(AudioSource {
                bytes: include_bytes!("../../../assets/audio/hit.ogg")
                    .as_slice()
                    .into(),
            });
        let despawn_entity = app
            .world_mut()
            .spawn((AudioPlayer::new(cue.clone()), PlaybackSettings::DESPAWN))
            .id();
        let remove_entity = app
            .world_mut()
            .spawn((AudioPlayer::new(cue.clone()), PlaybackSettings::REMOVE))
            .id();
        let loop_entity = app
            .world_mut()
            .spawn((AudioPlayer::new(cue), PlaybackSettings::LOOP))
            .id();

        app.update();

        assert!(app.world().get_entity(despawn_entity).is_err());
        assert!(
            app.world()
                .get::<AudioPlayer<AudioSource>>(remove_entity)
                .is_none()
        );
        assert!(
            app.world()
                .get::<AudioPlayer<AudioSource>>(loop_entity)
                .is_some()
        );
    }
}
