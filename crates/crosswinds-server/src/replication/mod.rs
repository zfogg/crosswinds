//! Server-authoritative snapshot replication, visibility scoping, and event filtering.

mod events;
mod frames;
#[cfg(test)]
mod tests;

use crosswinds_protocol::{NetEntityId, PlayerId, ServerTick, Snapshot};
use crosswinds_sim::{
    CombatBody, DeliveryZone, Friend, HeroState, MatchState, Player, PushableWall, StatusEffect,
    Team, TempestMooring, WindRibbon,
};

use crate::match_host::LiveRound;

pub(crate) use events::event;

/// Controls which entities, world props, and events are replicated to each viewer.
///
/// Snapshot construction resolves a [`ViewerScope`] per recipient so future `TeamVision` (#43)
/// fog-of-war integration can plug into one visibility boundary.
pub(crate) struct Visibility {
    visible: fn(PlayerId, NetEntityId) -> bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            visible: |_, _| true,
        }
    }
}

impl Visibility {
    pub fn snapshot(
        &self,
        round: &LiveRound,
        player: PlayerId,
        tick: ServerTick,
        last_input: Option<u32>,
    ) -> Snapshot {
        self.build_snapshot(round, Some(player), tick, last_input)
    }

    /// Omniscient snapshot for read-only spectators (never leaks any player's `last_input`
    /// acknowledgment or hides team-scoped objectives/vitals).
    pub fn spectator_snapshot(&self, round: &LiveRound, tick: ServerTick) -> Snapshot {
        self.build_snapshot(round, None, tick, None)
    }

    fn scope<'a>(&self, sim: &'a MatchState, viewer: Option<PlayerId>) -> ViewerScope<'a> {
        let viewer_team =
            viewer.and_then(|player| sim.hero_instance(player.into()).map(Friend::team));
        ViewerScope {
            sim,
            viewer,
            viewer_team,
            entity_visible: self.visible,
        }
    }

    fn build_snapshot(
        &self,
        round: &LiveRound,
        viewer: Option<PlayerId>,
        tick: ServerTick,
        last_input: Option<u32>,
    ) -> Snapshot {
        let sim = &round.sim;
        let scope = self.scope(sim, viewer);
        let walls = frames::visible_walls(&scope);
        let dynamic_pushables = frames::dynamic_pushables(sim, &walls);
        let delivery_zones = frames::delivery_zones(&scope);
        let tempest_moorings = frames::tempest_moorings(&scope);
        let events = events::filter_events(&round.events, &scope, &walls, &delivery_zones);

        Snapshot {
            match_id: round.id,
            tick,
            simulation_rate: round.script_rate as f32,
            scripted_seats: round.scripted_seats(),
            last_input,
            time: sim.time,
            pushable_walls: frames::pushable_wall_centers(&walls),
            dynamic_pushables,
            wind_ribbons: frames::wind_ribbons(&scope),
            delivery_zones,
            tempest_moorings,
            pushable_latched: frames::pushable_wall_latched(&walls),
            pushable_cooldowns: frames::pushable_wall_cooldowns(&walls),
            wind_lift_cooldowns: frames::wind_lift_cooldowns(sim),
            dual_bridge_override: frames::dual_bridge_override(sim),
            arena: frames::arena_frame(sim),
            objectives: frames::objective_events(sim),
            heroes: frames::hero_frames(&scope),
            minions: frames::minion_frames(&scope),
            neutrals: frames::neutral_frames(&scope),
            camp_timers: frames::camp_timer_frames(&scope),
            campaign_barge: frames::campaign_barge_frame(&scope),
            towers: frames::tower_frames(&scope),
            cores: frames::core_frames(sim),
            anchor: frames::anchor_frame(sim),
            bridge_effective_tick: round.bridge_effective_tick,
            projectiles: frames::projectile_frames(&scope),
            zones: frames::zone_frames(&scope),
            shockwaves: frames::shockwave_frames(&scope),
            events,
        }
    }
}

/// Per-snapshot viewer context encapsulating team sight, bush concealment, and entity visibility.
///
/// Centralizing all sight and scouting predicates here keeps frame builders and event filters
/// decoupled from raw simulation sight queries so `TeamVision` (#43) can be wired in one place.
pub(super) struct ViewerScope<'a> {
    sim: &'a MatchState,
    viewer: Option<PlayerId>,
    viewer_team: Option<Team>,
    entity_visible: fn(PlayerId, NetEntityId) -> bool,
}

impl<'a> ViewerScope<'a> {
    pub(super) fn sim(&self) -> &'a MatchState {
        self.sim
    }

    pub(super) fn viewer_team(&self) -> Option<Team> {
        self.viewer_team
    }

    fn is_omniscient(&self) -> bool {
        self.viewer.is_none()
    }

    pub(super) fn team_index(&self) -> Option<usize> {
        self.viewer_team.map(|team| match team {
            Team::Tide => 0,
            Team::Gale => 1,
        })
    }

    pub(super) fn can_see_entity(&self, entity: NetEntityId) -> bool {
        self.viewer
            .is_none_or(|player| (self.entity_visible)(player, entity))
    }

    pub(super) fn can_see_event_entity(&self, entity: NetEntityId) -> bool {
        self.can_see_entity(entity)
            && match entity {
                NetEntityId::Hero(id) => self.viewer_team.is_none_or(|team| {
                    self.sim
                        .hero_instance(id.into())
                        .is_none_or(|hero| !self.sim.hero_hidden_in_bush(team, hero))
                }),
                NetEntityId::Neutral(id) => self.viewer_team.is_none_or(|team| {
                    self.sim
                        .neutral(id)
                        .is_none_or(|unit| self.sim.can_scout_point_for_team(team, unit.position))
                }),
                _ => true,
            }
    }

    pub(super) fn is_hero_hidden_in_bush(&self, hero: &HeroState) -> bool {
        self.viewer_team
            .is_some_and(|team| self.sim.hero_hidden_in_bush(team, hero))
    }

    pub(super) fn is_hero_revealed(&self, hero: &HeroState) -> bool {
        self.viewer_team.is_some_and(|team| {
            hero.statuses().iter().any(|status| {
                matches!(
                    status,
                    StatusEffect::Revealed { to, remaining } if *to == team && *remaining > 0.0
                )
            })
        })
    }

    pub(super) fn can_scout_hero(&self, hero: &HeroState) -> bool {
        self.is_omniscient()
            || self
                .viewer_team
                .is_some_and(|team| self.sim.can_scout_hero(team, hero))
    }

    pub(super) fn can_scout_wall(&self, wall: &PushableWall) -> bool {
        self.is_omniscient()
            || wall.folding_screen().is_none()
            || self
                .viewer_team
                .is_some_and(|team| self.sim.can_scout_screen(team, wall))
    }

    pub(super) fn can_scout_delivery_zone(&self, zone: &DeliveryZone) -> bool {
        self.is_omniscient()
            || self
                .viewer_team
                .is_some_and(|team| self.sim.can_scout_delivery_zone(team, zone))
    }

    pub(super) fn can_scout_tempest_mooring(&self, zone: &TempestMooring) -> bool {
        self.is_omniscient()
            || self
                .viewer_team
                .is_some_and(|team| self.sim.can_scout_tempest_mooring(team, zone))
    }

    pub(super) fn can_scout_wind_ribbon(&self, ribbon: &WindRibbon) -> bool {
        self.is_omniscient()
            || self
                .viewer_team
                .is_some_and(|team| self.sim.can_scout_wind_ribbon(team, ribbon))
    }

    pub(super) fn can_scout_point(&self, point: glam::Vec3) -> bool {
        self.viewer_team
            .is_none_or(|team| self.sim.can_scout_point_for_team(team, point))
    }

    pub(super) fn is_friendly_hero(&self, player: PlayerId) -> bool {
        self.viewer_team.is_none_or(|team| {
            self.sim
                .hero_instance(player.into())
                .is_some_and(|hero| hero.team == team)
        })
    }

    pub(super) fn can_hear_landmark(&self, point: glam::Vec3, audible_range: f32) -> bool {
        let Some(team) = self.viewer_team else {
            return true;
        };
        let range_sq = audible_range * audible_range;
        self.sim.can_scout_point_for_team(team, point)
            || self.sim.heroes().any(|hero| {
                hero.team == team
                    && hero.is_alive()
                    && hero.position.distance_squared(point) <= range_sq
            })
    }

    pub(super) fn can_see_cast_lifecycle(&self, caster: PlayerId) -> bool {
        self.is_omniscient() || self.viewer == Some(caster)
    }
}
