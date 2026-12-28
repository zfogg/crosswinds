//! Server-authoritative snapshot replication, visibility scoping, and event filtering.

mod events;
mod frames;
#[cfg(test)]
mod tests;

use crosswinds_protocol::{NetEntityId, PlayerId, ServerTick, Snapshot};
use crosswinds_sim::{
    DeliveryZone, Friend, HeroState, MatchState, Minion, PlacedZone, Player, ProjectileFrame,
    PushableWall, Shockwave, SightQuery, StatusEffect, StormWard, Team, TempestMooring, Tower,
    WindRibbon,
};

use crate::match_host::LiveRound;

pub(crate) use events::event;

/// Controls which entities, world props, and events are replicated to each viewer.
///
/// Snapshot construction resolves a [`ViewerScope`] per recipient wired directly to
/// [`MatchState::can_team_see`] so unseen enemy heroes, minions, wards, dynamic cover,
/// and projectiles/effects never leak coordinates over the wire.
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
        let wards = frames::wards(&scope);
        let events = events::filter_events(&round.events, &scope, &walls, &delivery_zones, &wards);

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
            wards,
            pushable_latched: frames::pushable_wall_latched(&walls),
            pushable_cooldowns: frames::pushable_wall_cooldowns(&walls),
            arena: frames::arena_frame(sim),
            objectives: frames::objective_events(sim),
            heroes: frames::hero_frames(&scope),
            minions: frames::minion_frames(&scope),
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

/// Per-snapshot viewer context encapsulating team Fog of War sight, bush concealment,
/// true sight, and entity visibility.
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

    pub(super) fn is_omniscient(&self) -> bool {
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
                        .is_none_or(|hero| !self.sim.hero_unseen_by(team, hero))
                }),
                NetEntityId::Minion(id) => self
                    .sim
                    .minions()
                    .iter()
                    .find(|unit| unit.id() == id)
                    .is_none_or(|unit| self.can_see_minion(unit)),
                NetEntityId::Ward(id) => self
                    .sim
                    .wards()
                    .iter()
                    .find(|ward| ward.id == id)
                    .is_none_or(|ward| self.can_see_ward(ward)),
                _ => true,
            }
    }

    pub(super) fn is_hero_unseen(&self, hero: &HeroState) -> bool {
        self.viewer_team
            .is_some_and(|team| self.sim.hero_unseen_by(team, hero))
    }

    pub(super) fn can_see_hero_trinket(&self, hero: &HeroState) -> bool {
        self.is_omniscient() || self.viewer_team == Some(hero.team())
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
                .is_some_and(|team| self.sim.can_team_see_hero(team, hero))
    }

    pub(super) fn can_see_minion(&self, unit: &Minion) -> bool {
        self.can_see_entity(NetEntityId::Minion(unit.id()))
            && (self.is_omniscient()
                || self.viewer_team.is_some_and(|team| {
                    unit.team == team
                        || self.sim.can_team_see(
                            team,
                            unit.position + glam::Vec3::Y * 0.5,
                            SightQuery::standard(),
                        )
                }))
    }

    pub(super) fn can_see_tower_telegraph(&self, tower: &Tower) -> bool {
        self.is_omniscient()
            || self.viewer_team.is_some_and(|team| {
                tower.team == team
                    || self
                        .sim
                        .can_team_see(team, tower.muzzle(), SightQuery::point())
            })
    }

    pub(super) fn can_see_ward(&self, ward: &StormWard) -> bool {
        self.can_see_entity(NetEntityId::Ward(ward.id))
            && (self.is_omniscient()
                || self
                    .viewer_team
                    .is_some_and(|team| self.sim.can_team_see_ward(team, ward)))
    }

    pub(super) fn can_see_projectile(&self, frame: &ProjectileFrame) -> bool {
        self.can_see_entity(NetEntityId::Projectile(frame.id))
            && (self.is_omniscient()
                || self.viewer_team.is_some_and(|team| {
                    frame.team == team
                        || self.sim.can_team_see(
                            team,
                            glam::Vec3::from_array(frame.position),
                            SightQuery::standard(),
                        )
                }))
    }

    pub(super) fn can_see_zone(&self, zone: &PlacedZone) -> bool {
        self.can_see_entity(NetEntityId::Zone(zone.id))
            && (self.is_omniscient()
                || self.viewer_team.is_some_and(|team| {
                    zone.owner.team() == team || self.sim.can_scout_ground_area(team, zone)
                }))
    }

    pub(super) fn can_see_shockwave(&self, wave: &Shockwave) -> bool {
        self.can_see_entity(NetEntityId::Shockwave(wave.id))
            && (self.is_omniscient()
                || self.viewer_team.is_some_and(|team| {
                    wave.owner().team() == team
                        || self
                            .sim
                            .can_team_see(team, wave.origin, SightQuery::point())
                }))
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

    pub(super) fn can_see_cast_lifecycle(&self, caster: PlayerId) -> bool {
        self.is_omniscient() || self.viewer == Some(caster)
    }
}
