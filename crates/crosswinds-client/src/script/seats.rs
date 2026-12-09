use std::collections::HashMap;

use bevy::prelude::*;
use crosswinds_sim::{Friend, HeroInstanceId, HeroState, MatchState, Player, TeamRole};

use crate::{PlayerInput, shoulder::ShoulderLook};

#[derive(Default, Resource)]
pub(crate) struct ScriptSeats {
    controlled: Option<HeroInstanceId>,
    viewed: Option<HeroInstanceId>,
    looks: HashMap<HeroInstanceId, ShoulderLook>,
    pub(crate) background: Option<(HeroInstanceId, PlayerInput)>,
}

impl ScriptSeats {
    pub(crate) fn controlled<'a>(&self, game: &'a MatchState) -> &'a HeroState {
        self.controlled
            .and_then(|id| game.hero_instance(id))
            .unwrap_or(&game.hero)
    }

    pub(crate) fn viewed<'a>(&self, game: &'a MatchState) -> &'a HeroState {
        self.viewed
            .and_then(|id| game.hero_instance(id))
            .unwrap_or(&game.hero)
    }

    pub(crate) fn look_for(
        &self,
        game: &MatchState,
        hero: &dyn Player,
        active: &ShoulderLook,
    ) -> ShoulderLook {
        if hero.instance_id() == self.controlled(game).instance_id() {
            active.clone()
        } else {
            self.looks
                .get(&hero.instance_id())
                .cloned()
                .unwrap_or_else(|| ShoulderLook::for_spawn(hero.facing().to_array()))
        }
    }

    pub(super) fn switch_player(
        &mut self,
        game: &MatchState,
        role: TeamRole,
        active: &mut ShoulderLook,
    ) -> bool {
        let Some(target) = game.hero_instance(role.hero(game.hero.team())) else {
            return false;
        };
        let previous = self.controlled(game).instance;
        if previous != target.instance {
            let mut look = self.look_for(game, target, active);
            look.captured = active.captured;
            look.cursor_mode = active.cursor_mode;
            self.looks.insert(previous, std::mem::replace(active, look));
            self.controlled = Some(target.instance);
        }
        true
    }

    pub(super) fn default_player(&mut self, game: &MatchState, active: &mut ShoulderLook) {
        if let Some((_, role)) = game.hero.instance.team_role() {
            self.switch_player(game, role, active);
        }
    }

    pub(super) fn select_view(&mut self, game: &MatchState, role: TeamRole) -> bool {
        let id = role.hero(game.hero.team());
        if game.hero_instance(id).is_none() {
            return false;
        }
        self.viewed = Some(id);
        true
    }

    pub(super) fn reset_player(&mut self) {
        self.viewed = None;
    }

    pub(super) fn reset_view(&mut self, game: &MatchState, active: &mut ShoulderLook) {
        let hero = self.viewed(game);
        let id = hero.instance;
        let facing = hero.facing.to_array();
        if id == self.controlled(game).instance {
            active.reset_view(facing);
        } else {
            self.looks.remove(&id);
        }
    }

    pub(super) fn store_background(
        &mut self,
        id: HeroInstanceId,
        look: ShoulderLook,
        input: PlayerInput,
    ) {
        self.looks.insert(id, look);
        self.background = Some((id, input));
    }
}
