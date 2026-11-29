use bevy::{audio::Volume, prelude::*};
use crosswinds_sim::{Combatant, SimEvent};

use crate::{Game, settings::ClientSettings};

const CUE_COUNT: usize = 12;

#[derive(Resource)]
pub(crate) struct CombatSounds([Handle<AudioSource>; CUE_COUNT]);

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
    let mut played = [false; CUE_COUNT];
    for event in &game.0.events {
        let (index, gain) = match event {
            SimEvent::AttackReleased => (0, 0.50),
            SimEvent::AttackHit => (1, 0.58),
            SimEvent::AttackMissed => (2, 0.20),
            SimEvent::AttackBlocked => (3, 0.35),
            SimEvent::AbilityReleased(_) => (4, 0.60),
            SimEvent::AbilityStarted(_) => (10, 0.40),
            SimEvent::AbilityCanceled(_) if game.0.hero.health > 0.0 => (11, 0.35),
            SimEvent::AbilityRanked(_) | SimEvent::LevelUp => (5, 0.48),
            SimEvent::AnchorOpened | SimEvent::AnchorClosed => (6, 0.58),
            SimEvent::Death(death) => match death.victim {
                Combatant::Hero { .. } => (7, 0.70),
                Combatant::Minion { .. } => (8, 0.32),
                Combatant::Tower { .. } => continue,
            },
            SimEvent::Damage(hit) if matches!(hit.source, Combatant::Minion { .. }) => {
                let distance = hit.position.distance(game.0.hero.position);
                if distance > 10.0 {
                    continue;
                }
                (9, 0.44 * (1.0 - distance / 10.0))
            }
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

#[cfg(test)]
mod tests {
    use bevy::audio::Decodable;

    use super::*;

    #[test]
    fn shipped_cues_decode_without_an_asset_directory() {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .add_systems(Startup, load);
        app.update();
        let sounds = app.world().resource::<CombatSounds>();
        let assets = app.world().resource::<Assets<AudioSource>>();
        for cue in &sounds.0 {
            assert!(
                assets
                    .get(cue)
                    .unwrap()
                    .decoder()
                    .any(|sample| sample != 0.0)
            );
        }
    }
}
