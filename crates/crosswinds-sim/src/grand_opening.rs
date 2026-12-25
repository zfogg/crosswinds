//! Server-authoritative lifecycle of Pip's delivery banner.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, CombatBody, HeroInstanceId, MatchState, SimEvent, StatusEffect, Team,
    TerrainImpulseSource,
};

const RADIUS: f32 = 7.0;
const DURATION: f32 = 8.0;
const HEALTH: f32 = 220.0;
const GUST_SPEED: f32 = 10.0;
pub const DELIVERY_BANNER_RADIUS: f32 = 0.42;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryZoneTransition {
    Created,
    Replaced,
    Expired,
    Destroyed,
    GustStarted,
    GustFinished,
}

#[derive(Clone, Debug)]
pub struct DeliveryZone {
    pub owner: HeroInstanceId,
    pub team: Team,
    pub center: Vec3,
    pub radius: f32,
    pub health: f32,
    pub remaining: f32,
    gust_available: bool,
    gust: Option<DeliveryGust>,
}

#[derive(Clone, Debug)]
struct DeliveryGust {
    direction: Vec3,
    progress: f32,
    heroes_hit: Vec<HeroInstanceId>,
    minions_hit: Vec<u32>,
    walls_hit: Vec<u32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DeliveryGustFrame {
    pub direction: [f32; 3],
    pub progress: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DeliveryZoneFrame {
    pub owner: u8,
    pub team: Team,
    pub center: [f32; 3],
    pub health: f32,
    pub remaining: f32,
    pub gust_available: bool,
    pub gust: Option<DeliveryGustFrame>,
}

impl From<&DeliveryZone> for DeliveryZoneFrame {
    fn from(zone: &DeliveryZone) -> Self {
        Self {
            owner: zone.owner.0,
            team: zone.team,
            center: zone.center.to_array(),
            health: zone.health,
            remaining: zone.remaining,
            gust_available: zone.gust_available,
            gust: zone.gust.as_ref().map(|gust| DeliveryGustFrame {
                direction: gust.direction.to_array(),
                progress: gust.progress,
            }),
        }
    }
}

impl DeliveryZone {
    pub fn banner_center(&self) -> Vec3 {
        self.center + Vec3::Y
    }
    fn new(owner: HeroInstanceId, team: Team, center: Vec3) -> Self {
        Self {
            owner,
            team,
            center,
            radius: RADIUS,
            health: HEALTH,
            remaining: DURATION,
            gust_available: true,
            gust: None,
        }
    }

    /// The current wavefront, measured from the zone center along its direction.
    pub fn gust_front(&self) -> Option<(Vec3, f32)> {
        self.gust
            .as_ref()
            .map(|gust| (gust.direction, gust.progress))
    }

    pub fn contains(&self, point: Vec3) -> bool {
        self.health > 0.0
            && self.remaining > 0.0
            && point.is_finite()
            && (point.y - self.center.y).abs() <= 3.0
            && point.with_y(0.0).distance_squared(self.center.with_y(0.0))
                <= self.radius * self.radius
    }

    pub fn gust_available(&self) -> bool {
        self.gust_available
    }

    /// Consume the one gust while the banner is alive.
    pub(crate) fn take_gust(&mut self) -> bool {
        if self.health <= 0.0 || self.remaining <= 0.0 || !self.gust_available {
            return false;
        }
        self.gust_available = false;
        true
    }

    /// Only the opposing team can damage the banner.
    pub(crate) fn damage(&mut self, attacker: Team, amount: f32) -> bool {
        if attacker == self.team
            || !amount.is_finite()
            || amount <= 0.0
            || self.health <= 0.0
            || self.remaining <= 0.0
        {
            return false;
        }
        self.health = (self.health - amount).max(0.0);
        true
    }
}

impl crate::Damageable for DeliveryZone {
    fn can_be_damaged_by(&self, attacker: Team) -> bool {
        self.health > 0.0 && self.remaining > 0.0 && attacker != self.team
    }

    fn target_hurtbox(&self) -> crate::Hurtbox {
        crate::Hurtbox {
            position: self.banner_center(),
            radius: DELIVERY_BANNER_RADIUS,
            team: self.team,
        }
    }

    fn visit_target_shapes(&self, visit: &mut dyn FnMut(crate::HitShape)) {
        visit(crate::HitShape::Cylinder {
            center: Vec3::ZERO,
            radius: DELIVERY_BANNER_RADIUS,
            height: 2.2,
        });
    }

    fn apply_damage(&mut self, attacker: Team, amount: f32) -> f32 {
        let before = self.health;
        if !self.damage(attacker, amount) {
            return 0.0;
        }
        (before - self.health).max(0.0)
    }
}

impl MatchState {
    pub fn delivery_zones(&self) -> &[DeliveryZone] {
        &self.delivery_zones
    }

    pub fn can_scout_delivery_zone(&self, team: Team, zone: &DeliveryZone) -> bool {
        self.can_scout_point(team, zone.center + Vec3::Y, None)
    }

    /// Validate the entire snapshot before replacing any visible zone state.
    pub fn set_replica_delivery_zones(&mut self, frames: &[DeliveryZoneFrame]) -> bool {
        if frames.len() > crate::CAMPAIGN_TEAM_SIZE * 2 {
            return false;
        }
        let mut owners = std::collections::HashSet::new();
        let mut zones = Vec::with_capacity(frames.len());
        for frame in frames {
            let owner = HeroInstanceId(frame.owner);
            let center = Vec3::from_array(frame.center);
            if !owners.insert(owner)
                || owner.team_role().is_none_or(|(team, _)| team != frame.team)
                || !center.is_finite()
                || !(0.0..=HEALTH).contains(&frame.health)
                || frame.health == 0.0
                || !(0.0..=DURATION).contains(&frame.remaining)
                || frame.remaining == 0.0
                || frame.gust.as_ref().is_some_and(|gust| {
                    let direction = Vec3::from_array(gust.direction);
                    frame.gust_available
                        || !direction.is_finite()
                        || direction.y.abs() > 0.001
                        || (direction.length_squared() - 1.0).abs() > 0.01
                        || !(-RADIUS..=RADIUS).contains(&gust.progress)
                })
            {
                return false;
            }
            zones.push(DeliveryZone {
                owner,
                team: frame.team,
                center,
                radius: RADIUS,
                health: frame.health,
                remaining: frame.remaining,
                gust_available: frame.gust_available,
                gust: frame.gust.as_ref().map(|gust| DeliveryGust {
                    direction: Vec3::from_array(gust.direction),
                    progress: gust.progress,
                    heroes_hit: Vec::new(),
                    minions_hit: Vec::new(),
                    walls_hit: Vec::new(),
                }),
            });
        }
        self.delivery_zones = zones;
        true
    }

    pub(crate) fn plant_delivery_zone(&mut self, owner: HeroInstanceId, point: Vec3) -> bool {
        let Some(hero) = self.hero_instance(owner).filter(|hero| hero.is_alive()) else {
            return false;
        };
        let team = hero.team;
        let Some(center) = point
            .is_finite()
            .then(|| self.map.ground_point(point, self.shortcut_active()))
            .flatten()
        else {
            return false;
        };
        let previous = self.delivery_zones.len();
        self.delivery_zones.retain(|zone| zone.owner != owner);
        if self.delivery_zones.len() != previous {
            self.events
                .push(SimEvent::DeliveryZone(DeliveryZoneTransition::Replaced));
        }
        self.delivery_zones
            .push(DeliveryZone::new(owner, team, center));
        self.events
            .push(SimEvent::DeliveryZone(DeliveryZoneTransition::Created));
        true
    }

    /// Release once from a living banner. The movement solver still checks every
    /// object against terrain, rails, and bodies as the impulse unfolds.
    pub(crate) fn release_delivery_gust(&mut self, owner: HeroInstanceId, direction: Vec3) -> bool {
        let Some(direction) = direction.with_y(0.0).try_normalize() else {
            return false;
        };
        if !self
            .hero_instance(owner)
            .is_some_and(|hero| hero.is_alive())
        {
            return false;
        }
        let Some(zone) = self
            .delivery_zones
            .iter_mut()
            .find(|zone| zone.owner == owner)
        else {
            return false;
        };
        if !zone.take_gust() {
            return false;
        }
        zone.gust = Some(DeliveryGust {
            direction,
            progress: -zone.radius,
            heroes_hit: Vec::new(),
            minions_hit: Vec::new(),
            walls_hit: Vec::new(),
        });
        self.events
            .push(SimEvent::DeliveryZone(DeliveryZoneTransition::GustStarted));
        true
    }

    pub(crate) fn advance_delivery_zones(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // Work on the zones separately so the wave can invoke the shared movement solver.
        let mut zones = std::mem::take(&mut self.delivery_zones);
        for zone in &mut zones {
            if zone.health <= 0.0 || zone.remaining <= 0.0 {
                continue;
            }
            let Some(mut gust) = zone.gust.take() else {
                continue;
            };
            let previous = gust.progress;
            gust.progress = (gust.progress + GUST_SPEED * dt.min(zone.remaining)).min(zone.radius);
            let direction = gust.direction;
            let progress = gust.progress;
            let crosses = |point: Vec3| {
                let along = (point - zone.center).dot(direction);
                zone.contains(point) && along >= previous && along <= progress
            };
            if let Some(source) = self.hero_instance(zone.owner).map(CombatBody::combatant) {
                for hero in [&mut self.hero, &mut self.enemy]
                    .into_iter()
                    .chain(&mut self.other_heroes)
                {
                    if hero.team != zone.team
                        && hero.is_alive()
                        && !gust.heroes_hit.contains(&hero.instance)
                        && crosses(hero.position)
                    {
                        gust.heroes_hit.push(hero.instance);
                        hero.receive_ability_hit(
                            source,
                            45.0,
                            AbilityId::PipGrandOpening,
                            &mut self.events,
                        );
                        hero.statuses.push(StatusEffect::Slowed {
                            multiplier: 0.75,
                            remaining: 1.0,
                        });
                        self.events
                            .push(SimEvent::AbilityControl(AbilityId::PipGrandOpening));
                    }
                }
                for minion in &mut self.waves.units {
                    if minion.team != zone.team
                        && minion.is_alive()
                        && !gust.minions_hit.contains(&minion.id())
                        && crosses(minion.position)
                    {
                        gust.minions_hit.push(minion.id());
                        minion.receive_ability_hit(
                            source,
                            45.0,
                            AbilityId::PipGrandOpening,
                            &mut self.events,
                        );
                        minion.slow_remaining = minion.slow_remaining.max(1.0);
                    }
                }
            }
            let walls: Vec<_> = self
                .pushable_walls
                .iter()
                .filter(|wall| {
                    !gust.walls_hit.contains(&wall.id())
                        && crosses(Vec3::from_array(wall.bounds().center))
                })
                .map(|wall| wall.id())
                .collect();
            for wall in walls {
                gust.walls_hit.push(wall);
                self.request_movable_response(
                    wall,
                    -gust.direction,
                    Some(zone.team),
                    crate::MovableResponse::Impulse {
                        source: TerrainImpulseSource::Ability(crate::AbilityId::PipGrandOpening),
                        distance: 0.9,
                    },
                );
            }
            if gust.progress < zone.radius {
                zone.gust = Some(gust);
            } else {
                self.events
                    .push(SimEvent::DeliveryZone(DeliveryZoneTransition::GustFinished));
            }
        }
        self.delivery_zones = zones;
        let events = &mut self.events;
        self.delivery_zones.retain_mut(|zone| {
            zone.remaining = (zone.remaining - dt).max(0.0);
            let alive = zone.remaining > 0.0 && zone.health > 0.0;
            if !alive {
                events.push(SimEvent::DeliveryZone(if zone.health <= 0.0 {
                    DeliveryZoneTransition::Destroyed
                } else {
                    DeliveryZoneTransition::Expired
                }));
            }
            alive
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AbilityId, HeroId, MatchCommand, Player};

    #[test]
    fn pip_is_in_the_roster_with_all_four_abilities() {
        let game = MatchState::arena_practice_with_seed(HeroId::Pip, 0);
        assert_eq!(game.hero.definition.id, HeroId::Pip);
        assert_eq!(
            game.hero
                .definition
                .abilities
                .iter()
                .map(|ability| ability.id)
                .collect::<Vec<_>>(),
            [
                AbilityId::PipFoldaway,
                AbilityId::PipExpressRoute,
                AbilityId::PipParcelPost,
                AbilityId::PipGrandOpening
            ]
        );
    }

    #[test]
    fn cast_plants_after_windup_at_latest_aim_and_refreshes_screen() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.campaign_bots.clear();
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.hero.definition.abilities[0].id = AbilityId::PipFoldaway;
        game.hero.ability_states[0].cooldown = 9.0;
        let ultimate = &mut game.hero.definition.abilities[3];
        ultimate.id = AbilityId::PipGrandOpening;
        ultimate.windup = 0.5;
        ultimate.mana = 50.0;
        game.hero.ability_states[3].rank = 1;
        let mana = game.hero.mana;
        assert!(game.apply_command(MatchCommand::AimAt {
            point: [0.0, 0.0, 5.0]
        }));
        assert!(game.cast(AbilityId::PipGrandOpening));
        let id = game.hero.instance;
        game.advance_cast_for(id, 0.25);
        assert!(game.delivery_zones().is_empty());
        assert!(game.apply_command(MatchCommand::AimAt {
            point: [2.0, 0.0, 5.0]
        }));
        game.time = 0.51;
        game.advance_cast_for(id, 0.26);
        assert_eq!(game.delivery_zones().len(), 1);
        assert!((game.delivery_zones()[0].center.x - 2.0).abs() < 0.01);
        assert_eq!(game.hero.ability_states[0].cooldown, 0.0);
        assert_eq!(game.hero.mana, mana - 50.0);
    }

    #[test]
    fn gust_damages_and_slows_enemies_shoves_scenery_and_can_only_fire_once() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.0);
        let owner = game.hero.instance;
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 3.0)));
        let wall = game
            .add_pushable_wall(
                crate::TerrainBox {
                    center: [3.0, 1.0, 3.0],
                    size: [1.0, 2.0, 1.0],
                },
                0.3,
            )
            .unwrap();
        let start = game.pushable_walls()[wall].bounds().center[2];
        let enemy_health = game.enemy.health;
        let own_health = game.hero.health;
        assert!(game.release_delivery_gust(owner, Vec3::Z));
        assert_eq!(game.enemy.health, enemy_health);
        game.advance_delivery_zones(0.5);
        assert_eq!(
            game.enemy.health, enemy_health,
            "the wave has not reached the enemy"
        );
        game.advance_delivery_zones(0.4);
        assert!(game.enemy.health < enemy_health);
        assert!(game.enemy.is_slowed());
        let health_after_hit = game.enemy.health;
        game.advance_delivery_zones(0.1);
        assert_eq!(
            game.enemy.health, health_after_hit,
            "a wave hits each enemy once"
        );
        assert_eq!(game.hero.health, own_health);
        assert!(!game.release_delivery_gust(owner, Vec3::Z));
        game.advance_terrain_impulses(0.32);
        assert!(game.pushable_walls()[wall].bounds().center[2] > start);
    }

    #[test]
    fn gust_front_round_trips_through_snapshots_and_stops_with_destroyed_banner() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.0);
        let owner = game.hero.instance;
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 3.0)));
        assert!(game.release_delivery_gust(owner, Vec3::Z));
        game.advance_delivery_zones(0.2);
        let (direction, progress) = game.delivery_zones()[0].gust_front().unwrap();
        assert_eq!(direction, Vec3::Z);
        assert!((progress + 5.0).abs() < 0.001);
        let frame = DeliveryZoneFrame::from(&game.delivery_zones()[0]);
        let mut replica = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        assert!(replica.set_replica_delivery_zones(&[frame]));
        assert_eq!(
            replica.delivery_zones()[0].gust_front(),
            Some((direction, progress))
        );
        let health = game.enemy.health;
        assert!(game.delivery_zones[0].damage(Team::Gale, HEALTH));
        game.advance_delivery_zones(1.0);
        assert!(game.delivery_zones().is_empty());
        assert_eq!(game.enemy.health, health);
    }

    #[test]
    fn zone_empowers_screen_without_expanding_into_a_body_and_removes_bonus_on_exit() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 8.0);
        let owner = game.hero.instance;
        let screen = game
            .deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 4.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 4.0)));
        game.enemy.position = Vec3::new(1.8, 1.0, 4.0);
        game.advance_folding_screens(0.01);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == screen)
            .unwrap();
        assert_eq!(wall.bounds().size[0], 2.4);
        assert_eq!(wall.folding_screen().unwrap().health, 260.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 8.0);
        game.advance_folding_screens(0.01);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == screen)
            .unwrap();
        assert_eq!(wall.bounds().size[0], 3.0);
        assert_eq!(
            wall.folding_screen().unwrap().health,
            260.0,
            "health must not be granted on every tick"
        );
        game.delivery_zones.clear();
        game.advance_folding_screens(0.01);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == screen)
            .unwrap();
        assert_eq!(wall.bounds().size[0], 2.4);
        assert_eq!(wall.folding_screen().unwrap().health, 200.0);
    }

    #[test]
    fn allied_zone_overpowers_an_opposing_pusher_more_slowly_than_free_cover() {
        fn run(
            zone: bool,
            opposing: bool,
            active: bool,
            enemy_first: bool,
            barrier: bool,
        ) -> (f32, MatchState) {
            let mut game = MatchState::on_map(HeroId::Pip, crate::test_arena());
            game.hero.position = Vec3::new(0.0, 1.0, 0.0);
            game.enemy.position = Vec3::new(0.0, 1.0, 12.0);
            let wall = game
                .add_pushable_wall(
                    crate::TerrainBox {
                        center: [0.0, 1.0, 4.0],
                        size: [2.0, 2.0, 0.4],
                    },
                    0.3,
                )
                .unwrap();
            if barrier {
                game.add_pushable_wall(
                    crate::TerrainBox {
                        center: [0.0, 1.0, 4.95],
                        size: [2.0, 2.0, 0.4],
                    },
                    0.3,
                )
                .unwrap();
            }
            game.hero.facing = Vec3::NEG_Z;
            game.enemy.facing = Vec3::NEG_Z;
            game.hero.position = Vec3::new(0.0, 1.0, 3.599);
            if opposing {
                game.enemy.position = Vec3::new(0.0, 1.0, 4.431);
            }
            if zone {
                assert!(game.plant_delivery_zone(game.hero.instance, Vec3::new(0.0, 0.0, 4.0)));
            }
            let start = game.pushable_walls()[wall].bounds().center[2];
            for _ in 0..30 {
                game.time += crate::MATCH_TICK_SECONDS;
                if opposing && active && enemy_first {
                    game.walk_hero(game.enemy.instance, Vec3::NEG_Z * 0.07);
                }
                game.walk_hero(game.hero.instance, Vec3::Z * 0.07);
                if opposing && active && !enemy_first {
                    game.walk_hero(game.enemy.instance, Vec3::NEG_Z * 0.07);
                }
            }
            (game.pushable_walls()[wall].bounds().center[2] - start, game)
        }
        let (free, _) = run(true, false, false, true, false);
        let (contested, mut game) = run(true, true, true, true, false);
        let (reverse_order, _) = run(true, true, true, false, false);
        let (without_zone, _) = run(false, true, true, true, false);
        let (stationary, _) = run(true, true, false, true, false);
        let (blocked, mut blocked_game) = run(true, true, true, true, true);
        assert!(free > 0.1, "free cover should move: {free}");
        assert!(
            contested > 0.01 && contested < free,
            "opposition should slow, but not stop, the allied push: {contested} versus {free}"
        );
        assert!(
            without_zone.abs() < 0.01,
            "the zone is required to overpower an opponent: {without_zone}"
        );
        assert!(
            stationary.abs() < 0.01,
            "a stationary blocking body must not be shoved: {stationary}"
        );
        assert!(
            (contested - reverse_order).abs() < 0.03,
            "input order should change at most the initial tick: {contested} versus {reverse_order}"
        );
        use crate::HorizontalCollider;
        assert!(
            blocked < contested,
            "cover behind the defender must constrain the push"
        );
        let barrier = blocked_game
            .pushable_walls()
            .last()
            .unwrap()
            .collision_footprint()
            .unwrap();
        assert!(!barrier.overlaps(blocked_game.enemy.collision_footprint().unwrap()));
        assert!(
            !game
                .hero
                .collision_footprint()
                .unwrap()
                .overlaps(game.enemy.collision_footprint().unwrap())
        );
        let wall = game
            .pushable_walls()
            .last()
            .unwrap()
            .collision_footprint()
            .unwrap();
        assert!(!wall.overlaps(game.hero.collision_footprint().unwrap()));
        assert!(!wall.overlaps(game.enemy.collision_footprint().unwrap()));
        assert!(game.events.contains(&SimEvent::ContestedPush(
            crate::ContestedPushTransition::Started
        )));
        game.time += 0.1;
        game.advance_contested_pushes();
        assert!(game.events.contains(&SimEvent::ContestedPush(
            crate::ContestedPushTransition::Ended
        )));
        assert!(blocked_game.events.contains(&SimEvent::ContestedPush(
            crate::ContestedPushTransition::Blocked
        )));
        blocked_game.time += 0.1;
        blocked_game.advance_contested_pushes();
        assert!(blocked_game.events.contains(&SimEvent::ContestedPush(
            crate::ContestedPushTransition::Cancelled
        )));
    }

    #[test]
    fn contested_cover_uses_authoritative_campaign_ticks() {
        let mut game = MatchState::on_map(HeroId::Pip, crate::test_arena());
        game.campaign_bots.clear();
        let wall = game
            .add_pushable_wall(
                crate::TerrainBox {
                    center: [0.0, 1.0, 4.0],
                    size: [2.0, 2.0, 0.4],
                },
                0.3,
            )
            .unwrap();
        game.hero.position = Vec3::new(0.0, 1.0, 3.599);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.431);
        game.hero.facing = Vec3::NEG_Z;
        game.enemy.facing = Vec3::NEG_Z;
        assert!(game.plant_delivery_zone(game.hero.instance, Vec3::new(0.0, 0.0, 4.0)));
        let start = game.pushable_walls()[wall].bounds().center[2];
        let mut started = false;
        for _ in 0..30 {
            game.step_campaign([
                (
                    game.enemy.instance,
                    MatchCommand::Move {
                        direction: Vec3::NEG_Z.to_array(),
                    },
                ),
                (
                    game.hero.instance,
                    MatchCommand::Move {
                        direction: Vec3::Z.to_array(),
                    },
                ),
            ]);
            started |= game.events.contains(&SimEvent::ContestedPush(
                crate::ContestedPushTransition::Started,
            ));
        }
        assert!(
            started,
            "the authoritative path should report contested pressure"
        );
        assert!(
            game.pushable_walls()[wall].bounds().center[2] > start + 0.50,
            "opposing pressure should continue to move cover across the zone"
        );
    }

    #[test]
    fn gust_recast_uses_windup_and_does_not_charge_mana_or_restart_cooldown() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.0);
        let owner = game.hero.instance;
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 3.0)));
        game.hero.definition.abilities[3].id = AbilityId::PipGrandOpening;
        game.hero.ability_states[3].rank = 1;
        game.hero.ability_states[3].cooldown = 40.0;
        game.hero.mana = 0.0;
        assert!(
            game.preview_placement(AbilityId::PipGrandOpening, Vec3::new(0.0, 0.0, 5.0))
                .is_none()
        );
        let wall = game
            .add_pushable_wall(
                crate::TerrainBox {
                    center: [3.0, 1.0, 3.0],
                    size: [1.0, 2.0, 1.0],
                },
                0.3,
            )
            .unwrap();
        let start = game.pushable_walls()[wall].bounds().center[0];
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::Z.to_array()
        }));
        assert!(game.cast(AbilityId::PipGrandOpening));
        let health = game.enemy.health;
        game.advance_cast_for(owner, 0.1);
        assert_eq!(game.enemy.health, health);
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::X.to_array()
        }));
        game.time = 0.21;
        game.advance_cast_for(owner, 0.11);
        assert_eq!(
            game.enemy.health, health,
            "releasing starts the wave rather than hitting instantly"
        );
        game.advance_delivery_zones(1.1);
        assert!(game.enemy.health < health);
        assert_eq!(game.hero.mana, 0.0);
        assert_eq!(game.hero.ability_states[3].cooldown, 40.0);
        assert!(!game.delivery_zones()[0].gust_available());
        game.advance_terrain_impulses(0.32);
        assert!(game.pushable_walls()[wall].bounds().center[0] > start);
    }

    #[test]
    fn destroying_banner_during_gust_windup_cancels_the_gust() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.0);
        let owner = game.hero.instance;
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 3.0)));
        game.hero.definition.abilities[3].id = AbilityId::PipGrandOpening;
        game.hero.ability_states[3].rank = 1;
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::Z.to_array()
        }));
        assert!(game.cast(AbilityId::PipGrandOpening));
        assert!(game.delivery_zones[0].damage(Team::Gale, HEALTH));
        game.advance_delivery_zones(0.01);
        let health = game.enemy.health;
        game.time = 0.21;
        game.advance_cast_for(owner, 0.21);
        assert_eq!(game.enemy.health, health);
        assert!(
            game.events
                .contains(&SimEvent::AbilityCanceled(AbilityId::PipGrandOpening))
        );
    }

    #[test]
    fn enemy_projectiles_damage_banner_but_friendly_ones_pass_through() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(15.0, 1.0, 15.0);
        let friendly = game.hero.instance;
        let enemy = game.enemy.instance;
        assert!(game.plant_delivery_zone(friendly, Vec3::new(0.0, 0.0, 3.0)));
        assert!(game.plant_delivery_zone(enemy, Vec3::new(0.0, 0.0, 6.0)));
        for _ in 0..10 {
            game.release_attack(friendly, Vec3::Z);
            game.advance_bolts(0.3);
            if game.delivery_zones().len() == 1 {
                break;
            }
        }
        assert_eq!(game.delivery_zones().len(), 1);
        assert_eq!(game.delivery_zones()[0].owner, friendly);
        assert_eq!(game.delivery_zones()[0].health, HEALTH);
        assert!(
            game.events
                .contains(&SimEvent::DeliveryZone(DeliveryZoneTransition::Destroyed))
        );
    }

    #[test]
    fn enemy_melee_hits_the_banner() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Brann, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(15.0, 1.0, 15.0);
        let attacker = game.hero.instance;
        let owner = game.enemy.instance;
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 1.5)));
        game.release_attack(attacker, Vec3::Z);
        assert!(game.delivery_zones()[0].health < HEALTH);
    }

    #[test]
    fn area_abilities_damage_only_enemy_banners() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Brann, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(15.0, 1.0, 15.0);
        let friendly = game.hero.instance;
        let enemy = game.enemy.instance;
        assert!(game.plant_delivery_zone(friendly, Vec3::new(0.0, 0.0, 2.0)));
        assert!(game.plant_delivery_zone(enemy, Vec3::new(0.0, 0.0, 3.0)));
        let source = game.hero.combatant();
        game.strike_hostile_units(source, AbilityId::BrannAnchorSweep, HEALTH, |_| true);
        assert_eq!(game.delivery_zones().len(), 1);
        assert_eq!(game.delivery_zones()[0].owner, friendly);
        assert_eq!(game.delivery_zones()[0].health, HEALTH);
        assert!(
            game.events
                .contains(&SimEvent::DeliveryZone(DeliveryZoneTransition::Destroyed))
        );
    }

    #[test]
    fn storm_pulses_damage_enemy_banners() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Ione, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(15.0, 1.0, 15.0);
        let owner = game.enemy.instance;
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 3.0)));
        game.zones.push(crate::PlacedZone::new(
            crate::ZoneKind::Storm,
            Vec3::new(0.0, 0.0, 3.0),
            1.0,
            game.hero.combatant(),
        ));
        game.advance_zones(0.1);
        assert!(game.delivery_zones()[0].health < HEALTH);
    }

    #[test]
    fn shockwave_hits_an_enemy_banner_only_once() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Brann, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(15.0, 1.0, 15.0);
        let owner = game.enemy.instance;
        assert!(game.plant_delivery_zone(owner, Vec3::new(0.0, 0.0, 3.0)));
        game.shockwaves.push(crate::Shockwave::new(
            game.hero.position,
            1.0,
            game.hero.combatant(),
        ));
        for _ in 0..10 {
            game.advance_shockwaves(0.05);
        }
        assert_eq!(game.delivery_zones()[0].health, HEALTH - 90.0);
    }

    #[test]
    fn banner_rejects_friendly_damage_and_allows_one_gust() {
        let mut zone = DeliveryZone::new(HeroInstanceId(0), Team::Tide, Vec3::ZERO);
        assert!(!zone.damage(Team::Tide, 100.0));
        assert!(!zone.damage(Team::Gale, f32::NAN));
        assert!(zone.damage(Team::Gale, 20.0));
        assert_eq!(zone.health, HEALTH - 20.0);
        assert!(zone.contains(Vec3::new(3.0, 0.0, 4.0)));
        assert!(!zone.contains(Vec3::new(0.0, 4.0, 0.0)));
        assert!(zone.take_gust());
        assert!(!zone.take_gust());
    }

    #[test]
    fn replica_rejects_invalid_and_duplicate_frames_without_partial_replacement() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let frame = DeliveryZoneFrame {
            owner: game.hero.instance.0,
            team: game.hero.team,
            center: [1.0, 0.0, 2.0],
            health: 100.0,
            remaining: 4.0,
            gust_available: true,
            gust: None,
        };
        assert!(game.set_replica_delivery_zones(std::slice::from_ref(&frame)));
        let mut bad = frame.clone();
        bad.center[0] = f32::NAN;
        assert!(!game.set_replica_delivery_zones(&[bad]));
        let mut invalid_gust = frame.clone();
        invalid_gust.gust_available = false;
        invalid_gust.gust = Some(DeliveryGustFrame {
            direction: [0.0, 0.0, 0.0],
            progress: 0.0,
        });
        assert!(!game.set_replica_delivery_zones(&[invalid_gust]));
        assert!(!game.set_replica_delivery_zones(&[frame.clone(), frame]));
        assert_eq!(game.delivery_zones()[0].center, Vec3::new(1.0, 0.0, 2.0));
        assert!(game.set_replica_delivery_zones(&[]));
        assert!(game.delivery_zones().is_empty());
    }

    #[test]
    fn banners_expire_and_replacing_one_preserves_other_owners() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let a = game.hero.instance;
        let b = game.enemy.instance;
        assert!(game.plant_delivery_zone(a, game.hero.position));
        assert!(game.plant_delivery_zone(b, game.enemy.position));
        assert!(game.plant_delivery_zone(a, game.hero.position));
        assert_eq!(game.delivery_zones().len(), 2);
        assert!(
            game.events
                .contains(&SimEvent::DeliveryZone(DeliveryZoneTransition::Replaced))
        );
        game.advance_delivery_zones(DURATION - 0.1);
        assert_eq!(game.delivery_zones().len(), 2);
        game.advance_delivery_zones(0.2);
        assert!(game.delivery_zones().is_empty());
        assert_eq!(
            game.events
                .iter()
                .filter(|event| **event == SimEvent::DeliveryZone(DeliveryZoneTransition::Expired))
                .count(),
            2
        );
    }
}
