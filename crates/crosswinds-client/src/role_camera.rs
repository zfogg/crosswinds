use bevy::{ecs::system::SystemParam, prelude::*};
use crosswinds_sim::{MatchState, Player, TeamRole};

use crate::{
    menu::Screen,
    net::Online,
    script::{ScriptDevice, ScriptInput, ScriptSeats},
};

const ROLE_KEYS: [KeyCode; TeamRole::ALL.len()] = [
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
];

fn control_held(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
}

pub(crate) fn reserves_key(keys: &ButtonInput<KeyCode>, key: KeyCode) -> bool {
    ROLE_KEYS.contains(&key) && control_held(keys)
}

#[derive(SystemParam)]
pub(crate) struct CameraView<'w> {
    pub(crate) screen: Res<'w, State<Screen>>,
    pub(crate) seats: Option<Res<'w, ScriptSeats>>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    script: Option<Res<'w, ScriptInput>>,
    device: Option<Res<'w, ScriptDevice>>,
    online: Option<Res<'w, Online>>,
}

impl CameraView<'_> {
    pub(crate) fn controlled<'a>(&self, game: &'a MatchState) -> &'a dyn Player {
        self.seats
            .as_ref()
            .map_or(&game.hero, |seats| seats.controlled(game))
    }

    pub(crate) fn subject<'a>(&self, game: &'a MatchState) -> &'a dyn Player {
        let scripted = self.script.as_ref().is_some_and(|script| script.active)
            && !self
                .online
                .as_ref()
                .is_some_and(|online| online.round.is_some());
        let keys = self
            .device
            .as_ref()
            .filter(|_| scripted)
            .map_or(&*self.keys, |device| &device.keys);
        let controlled = self.controlled(game);
        if *self.screen.get() == Screen::Playing
            && control_held(keys)
            && let Some((_, role)) = ROLE_KEYS
                .into_iter()
                .zip(TeamRole::ALL)
                .find(|&(key, _)| keys.pressed(key))
            && let Some(target) = game.hero_instance(role.hero(controlled.team()))
            && target.instance_id() != controlled.instance_id()
        {
            return target;
        }
        self.seats
            .as_ref()
            .map_or(&game.hero, |seats| seats.viewed(game))
    }
}
