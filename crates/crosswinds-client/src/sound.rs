use bevy::{audio::Volume, prelude::*};
use crosswinds_sim::SimEvent;

use crate::{Game, settings::ClientSettings};

#[derive(Resource)]
pub(crate) struct CombatSounds([Handle<AudioSource>; 7]);

pub(crate) fn load(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(CombatSounds([
        assets.load("audio/release.ogg"),
        assets.load("audio/hit.ogg"),
        assets.load("audio/miss.ogg"),
        assets.load("audio/cover.ogg"),
        assets.load("audio/ability.ogg"),
        assets.load("audio/rank.ogg"),
        assets.load("audio/anchor.ogg"),
    ]));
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
    let mut played = [false; 7];
    for event in &game.0.events {
        let (index, gain) = match event {
            SimEvent::AttackReleased => (0, 0.50),
            SimEvent::AttackHit => (1, 0.58),
            SimEvent::AttackMissed => (2, 0.20),
            SimEvent::AttackBlocked => (3, 0.35),
            SimEvent::AbilityCast => (4, 0.60),
            SimEvent::AbilityRanked(_) | SimEvent::LevelUp => (5, 0.48),
            SimEvent::AnchorOpened | SimEvent::AnchorClosed => (6, 0.58),
            _ => continue,
        };
        if !std::mem::replace(&mut played[index], true) {
            commands.spawn((
                AudioPlayer::new(sounds.0[index].clone()),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(master * gain)),
            ));
        }
    }
}
