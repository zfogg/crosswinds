//! Unified team vision queries, [`VisionSource`] trait, and placeable [`StormWard`]s.

use std::collections::BTreeSet;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    CombatBody, DeployedZone, Friend, HeroInstanceId, HeroState, MatchState, Minion, Player,
    SimEvent, StatusEffect, Team, Tower, ZoneBehavior, concealment_bushes,
};

pub const HERO_VISION_RADIUS: f32 = 24.0;
pub const MINION_VISION_RADIUS: f32 = 12.0;
pub const TOWER_VISION_RADIUS: f32 = 20.0;

pub const WARD_PLACE_RANGE: f32 = 12.0;
pub const SIGHT_WARD_RADIUS: f32 = 18.0;
pub const SENTRY_WARD_RADIUS: f32 = 15.0;
pub const SIGHT_WARD_DURATION: f32 = 90.0;
pub const SENTRY_WARD_DURATION: f32 = 120.0;
pub const SIGHT_WARD_HEALTH: f32 = 120.0;
pub const SENTRY_WARD_HEALTH: f32 = 160.0;
pub const SIGHT_WARD_FADE_SECONDS: f32 = 1.5;
/// Damage cap per basic attack hit so Sight Wards take 3 hits (120 HP) and Sentry Wards take 4 hits (160 HP).
pub const WARD_HIT_DAMAGE: f32 = 40.0;
pub const WARD_MAX_CHARGES: u8 = 2;
pub const WARD_RECHARGE_SECONDS: f32 = 90.0;
pub const MAX_ACTIVE_WARDS_PER_HERO: usize = 2;
pub const WARD_PROP_RADIUS: f32 = 0.35;
pub const WARD_PROP_HEIGHT: f32 = 1.1;

/// A single active vision emitter contributing to a team's Fog of War sight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisionEmitter {
    pub team: Team,
    pub origin: Vec3,
    pub radius: f32,
    /// Reveals concealed enemy wards and stealthed units within range.
    pub true_sight: bool,
    /// Reveals targets inside bushes even when the emitter is outside the bush.
    pub pierces_bushes: bool,
}

/// Options controlling how [`MatchState::can_team_see`] evaluates a target point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SightQuery {
    pub require_true_sight: bool,
    pub respect_bushes: bool,
    pub check_los: bool,
    pub ignored_wall: Option<u32>,
}

impl Default for SightQuery {
    fn default() -> Self {
        Self::standard()
    }
}

impl SightQuery {
    /// Standard Fog of War check: respects bushes and terrain/cover LOS, does not require true sight.
    pub const fn standard() -> Self {
        Self {
            require_true_sight: false,
            respect_bushes: true,
            check_los: true,
            ignored_wall: None,
        }
    }

    /// World point check (ground areas, effects, ribbons): checks range and terrain/cover LOS.
    pub const fn point() -> Self {
        Self {
            require_true_sight: false,
            respect_bushes: false,
            check_los: true,
            ignored_wall: None,
        }
    }

    /// Hero visibility check: respects bushes and terrain/cover LOS.
    pub const fn hero() -> Self {
        Self::standard()
    }

    /// Ward visibility check: stealthed wards require a `true_sight` emitter.
    pub const fn ward(stealthed: bool) -> Self {
        Self {
            require_true_sight: stealthed,
            respect_bushes: true,
            check_los: true,
            ignored_wall: None,
        }
    }

    /// Wall/screen visibility check ignoring the queried wall itself during LOS casting.
    pub const fn wall(wall_id: u32) -> Self {
        Self {
            require_true_sight: false,
            respect_bushes: false,
            check_los: true,
            ignored_wall: Some(wall_id),
        }
    }
}

/// Any entity that grants map vision for its team.
pub trait VisionSource {
    fn vision_emitter(&self) -> Option<VisionEmitter>;
}

impl VisionSource for HeroState {
    fn vision_emitter(&self) -> Option<VisionEmitter> {
        self.is_alive().then_some(VisionEmitter {
            team: self.team,
            origin: self.position,
            radius: HERO_VISION_RADIUS,
            true_sight: false,
            pierces_bushes: false,
        })
    }
}

impl VisionSource for Minion {
    fn vision_emitter(&self) -> Option<VisionEmitter> {
        (self.health > 0.0).then_some(VisionEmitter {
            team: self.team,
            origin: self.position + Vec3::Y * 0.8,
            radius: MINION_VISION_RADIUS,
            true_sight: false,
            pierces_bushes: false,
        })
    }
}

impl VisionSource for Tower {
    fn vision_emitter(&self) -> Option<VisionEmitter> {
        (self.health > 0.0).then_some(VisionEmitter {
            team: self.team,
            origin: self.position + Vec3::Y * 2.5,
            radius: TOWER_VISION_RADIUS,
            true_sight: true,
            pierces_bushes: false,
        })
    }
}

/// Rechargeable ward trinket state carried by each hero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WardTrinket {
    pub charges: u8,
    pub max_charges: u8,
    pub recharge_remaining: f32,
}

impl Default for WardTrinket {
    fn default() -> Self {
        Self {
            charges: WARD_MAX_CHARGES,
            max_charges: WARD_MAX_CHARGES,
            recharge_remaining: 0.0,
        }
    }
}

impl WardTrinket {
    pub fn tick(&mut self, dt: f32) {
        if self.charges >= self.max_charges {
            self.recharge_remaining = 0.0;
            return;
        }
        if self.recharge_remaining <= 0.0 {
            self.recharge_remaining = WARD_RECHARGE_SECONDS;
        }
        self.recharge_remaining -= dt;
        while self.recharge_remaining <= 0.0 && self.charges < self.max_charges {
            self.charges += 1;
            if self.charges < self.max_charges {
                self.recharge_remaining += WARD_RECHARGE_SECONDS;
            } else {
                self.recharge_remaining = 0.0;
            }
        }
    }

    pub fn consume(&mut self) -> bool {
        if self.charges == 0 {
            return false;
        }
        let was_full = self.charges >= self.max_charges;
        self.charges -= 1;
        if was_full || self.recharge_remaining <= 0.0 {
            self.recharge_remaining = WARD_RECHARGE_SECONDS;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum WardKind {
    /// Standard rechargeable trinket ward (90s, 3 hits / 120 HP, invisible after 1.5s).
    Sight,
    /// True-sight ward (reveals enemy Sight wards and bushes within radius, always visible).
    Sentry,
}

impl WardKind {
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Sight => "sight",
            Self::Sentry => "sentry",
        }
    }

    pub const fn radius(self) -> f32 {
        match self {
            Self::Sight => SIGHT_WARD_RADIUS,
            Self::Sentry => SENTRY_WARD_RADIUS,
        }
    }

    pub const fn duration(self) -> f32 {
        match self {
            Self::Sight => SIGHT_WARD_DURATION,
            Self::Sentry => SENTRY_WARD_DURATION,
        }
    }

    pub const fn max_health(self) -> f32 {
        match self {
            Self::Sight => SIGHT_WARD_HEALTH,
            Self::Sentry => SENTRY_WARD_HEALTH,
        }
    }

    pub const fn fade_seconds(self) -> f32 {
        match self {
            Self::Sight => SIGHT_WARD_FADE_SECONDS,
            Self::Sentry => 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WardBehavior {
    pub id: u32,
    pub kind: WardKind,
    /// Sight wards fade into stealth shortly after placement; Sentry wards stay visible.
    pub fade_remaining: f32,
}

impl ZoneBehavior for WardBehavior {
    fn prop_center_offset(&self) -> Vec3 {
        Vec3::Y * 0.55
    }

    fn prop_radius(&self) -> f32 {
        WARD_PROP_RADIUS
    }

    fn prop_height(&self) -> f32 {
        WARD_PROP_HEIGHT
    }

    fn destroyed_event(&self) -> SimEvent {
        SimEvent::WardDestroyed {
            id: self.id,
            kind: self.kind,
        }
    }
}

pub type StormWard = DeployedZone<WardBehavior>;

impl StormWard {
    pub fn new_ward(
        id: u32,
        owner: HeroInstanceId,
        team: Team,
        center: Vec3,
        kind: WardKind,
    ) -> Self {
        let mut zone = DeployedZone::new(
            owner,
            team,
            center,
            kind.radius(),
            kind.max_health(),
            kind.duration(),
            WardBehavior {
                id,
                kind,
                fade_remaining: kind.fade_seconds(),
            },
        );
        zone.id = id;
        zone
    }

    pub fn is_stealthed(&self) -> bool {
        self.kind == WardKind::Sight && self.fade_remaining <= 0.0
    }

    pub fn frame(&self) -> WardFrame {
        WardFrame {
            id: self.id,
            owner: self.owner.0,
            team: self.team,
            kind: self.kind,
            center: self.center.to_array(),
            radius: self.radius,
            health: self.health,
            max_health: self.max_health,
            remaining: self.remaining,
            stealthed: self.is_stealthed(),
        }
    }
}

impl VisionSource for StormWard {
    fn vision_emitter(&self) -> Option<VisionEmitter> {
        self.is_active().then_some(VisionEmitter {
            team: self.team,
            origin: self.prop_center(),
            radius: self.radius,
            true_sight: self.kind == WardKind::Sentry,
            pierces_bushes: self.kind == WardKind::Sentry,
        })
    }
}

/// Wire-safe replicated snapshot of a visible [`StormWard`].
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct WardFrame {
    pub id: u32,
    pub owner: u8,
    pub team: Team,
    pub kind: WardKind,
    pub center: [f32; 3],
    pub radius: f32,
    pub health: f32,
    pub max_health: f32,
    pub remaining: f32,
    pub stealthed: bool,
}

impl From<&StormWard> for WardFrame {
    fn from(ward: &StormWard) -> Self {
        ward.frame()
    }
}

impl MatchState {
    pub fn wards(&self) -> &[StormWard] {
        &self.wards
    }

    /// Collect all active [`VisionEmitter`]s granted by `team`'s heroes, minions, towers, and wards.
    pub fn team_vision_sources(&self, team: Team) -> Vec<VisionEmitter> {
        let mut sources = Vec::new();
        for hero in self.heroes() {
            if let Some(emitter) = hero.vision_emitter()
                && emitter.team == team
            {
                sources.push(emitter);
            }
        }
        for minion in self.minions() {
            if let Some(emitter) = minion.vision_emitter()
                && emitter.team == team
            {
                sources.push(emitter);
            }
        }
        for tower in self.towers() {
            if let Some(emitter) = tower.vision_emitter()
                && emitter.team == team
            {
                sources.push(emitter);
            }
        }
        for ward in &self.wards {
            if let Some(emitter) = ward.vision_emitter()
                && emitter.team == team
            {
                sources.push(emitter);
            }
        }
        sources
    }

    /// Unified team sight query checking range, true-sight, bush concealment, and terrain/cover LOS.
    pub fn can_team_see(&self, team: Team, target: Vec3, opts: SightQuery) -> bool {
        if !target.is_finite() {
            return false;
        }
        let target_bush = opts
            .respect_bushes
            .then(|| concealment_bushes(&self.map).find(|bush| bush.contains(target)))
            .flatten();
        let shortcut = self.shortcut_active();
        let emitter_sees = |emitter: VisionEmitter| -> bool {
            if emitter.team != team {
                return false;
            }
            if opts.require_true_sight && !emitter.true_sight {
                return false;
            }
            let dist_sq = emitter.origin.distance_squared(target);
            if dist_sq > emitter.radius * emitter.radius {
                return false;
            }
            if let Some(bush) = target_bush
                && !emitter.pierces_bushes
                && !bush.contains(emitter.origin)
            {
                return false;
            }
            if !opts.check_los || dist_sq <= 0.0001 {
                return true;
            }
            self.map
                .sphere_cast_in_match(emitter.origin.to_array(), target.to_array(), 0.01, shortcut)
                .is_none()
                && self
                    .pushable_walls
                    .iter()
                    .filter(|other| Some(other.id()) != opts.ignored_wall)
                    .all(|other| other.sphere_cast(emitter.origin, target, 0.01).is_none())
        };

        self.heroes()
            .filter_map(VisionSource::vision_emitter)
            .any(emitter_sees)
            || self
                .minions()
                .iter()
                .filter_map(VisionSource::vision_emitter)
                .any(emitter_sees)
            || self
                .towers()
                .iter()
                .filter_map(VisionSource::vision_emitter)
                .any(emitter_sees)
            || self
                .wards
                .iter()
                .filter_map(VisionSource::vision_emitter)
                .any(emitter_sees)
    }

    /// Whether `team` can see `subject` (ally, explicit reveal status, or active team vision).
    pub fn can_team_see_hero(&self, team: Team, subject: &(impl Player + ?Sized)) -> bool {
        if subject.is_friend_of(team)
            || subject.statuses().iter().any(|status| {
                matches!(
                    status,
                    StatusEffect::Revealed { to, remaining } if *to == team && *remaining > 0.0
                )
            })
        {
            return true;
        }
        self.can_team_see(team, subject.position(), SightQuery::hero())
    }

    /// Whether `team` can see `ward` (own team always sees its wards; stealthed enemy Sight wards
    /// require an active `true_sight` emitter such as a Tower or Sentry Ward).
    pub fn can_team_see_ward(&self, team: Team, ward: &StormWard) -> bool {
        if !ward.is_active() {
            return false;
        }
        if ward.team == team {
            return true;
        }
        self.can_team_see(
            team,
            ward.prop_center(),
            SightQuery::ward(ward.is_stealthed()),
        )
    }

    /// Whether `hero` is concealed from `team` (either marked hidden on a client replica, inside a
    /// bush without enemy sight, or outside `team`'s Fog of War vision).
    pub fn hero_unseen_by(&self, team: Team, hero: &HeroState) -> bool {
        hero.hidden_from_viewer || (!hero.is_friend_of(team) && !self.can_team_see_hero(team, hero))
    }

    /// Place a [`StormWard`] for hero `id` at `target` (or hero's current aim point / forward spot).
    pub fn place_ward_for(
        &mut self,
        id: HeroInstanceId,
        kind: WardKind,
        target: Option<Vec3>,
    ) -> bool {
        let Some((hero_pos, hero_facing, hero_aim, team, has_charge)) =
            self.hero_instance(id).and_then(|hero| {
                hero.is_alive().then_some((
                    hero.position,
                    hero.facing,
                    hero.aim_position,
                    hero.team,
                    hero.ward_trinket.charges > 0,
                ))
            })
        else {
            return false;
        };
        if !has_charge {
            return false;
        }
        let raw_target = target
            .or(hero_aim)
            .unwrap_or_else(|| hero_pos + hero_facing.with_y(0.0).normalize_or(Vec3::NEG_Z) * 4.0);
        if !raw_target.is_finite() {
            return false;
        }
        let horizontal = (raw_target - hero_pos).with_y(0.0);
        let clamped = horizontal.length_squared() > WARD_PLACE_RANGE * WARD_PLACE_RANGE;
        let clamped_horizontal = horizontal.clamp_length_max(WARD_PLACE_RANGE);
        let candidate_y = if clamped { hero_pos.y } else { raw_target.y };
        let candidate = Vec3::new(
            hero_pos.x + clamped_horizontal.x,
            candidate_y,
            hero_pos.z + clamped_horizontal.z,
        );
        let Some(center) = self.map.ground_point(candidate, self.shortcut_active()) else {
            return false;
        };
        if !self
            .hero_instance_mut(id)
            .is_some_and(|hero| hero.ward_trinket.consume())
        {
            return false;
        }
        // Enforce per-hero active ward cap by expiring the oldest active ward for this hero.
        let owned_count = self.wards.iter().filter(|ward| ward.owner == id).count();
        if owned_count >= MAX_ACTIVE_WARDS_PER_HERO
            && let Some(oldest_index) = self.wards.iter().position(|ward| ward.owner == id)
        {
            let removed = self.wards.remove(oldest_index);
            self.events.push(SimEvent::WardExpired {
                id: removed.id,
                kind: removed.kind,
            });
        }
        let ward_id = self.alloc_effect_id();
        let ward = StormWard::new_ward(ward_id, id, team, center, kind);
        self.wards.push(ward);
        self.events.push(SimEvent::WardPlaced {
            id: ward_id,
            owner: id,
            team,
            kind,
            position: center,
        });
        true
    }

    pub(crate) fn advance_wards(&mut self, dt: f32) {
        let mut expired = Vec::new();
        self.wards.retain_mut(|ward| {
            ward.remaining -= dt;
            if ward.fade_remaining > 0.0 {
                ward.fade_remaining = (ward.fade_remaining - dt).max(0.0);
            }
            if !ward.is_active() {
                if ward.health > 0.0 {
                    expired.push((ward.id, ward.kind));
                }
                return false;
            }
            true
        });
        for (id, kind) in expired {
            self.events.push(SimEvent::WardExpired { id, kind });
        }
    }

    /// Validate and replace replicated ward state on a client replica.
    pub fn set_replica_wards(&mut self, frames: &[WardFrame]) -> bool {
        let max_total = crate::SEAT_COUNT * MAX_ACTIVE_WARDS_PER_HERO;
        if frames.len() > max_total {
            return false;
        }
        let mut ids = BTreeSet::new();
        let mut wards = Vec::with_capacity(frames.len());
        for frame in frames {
            let owner = HeroInstanceId(frame.owner);
            let center = Vec3::from_array(frame.center);
            if frame.id == 0
                || !ids.insert(frame.id)
                || owner.team_role().is_none_or(|(team, _)| team != frame.team)
                || !center.is_finite()
                || !frame.radius.is_finite()
                || frame.radius <= 0.0
                || frame.radius > 40.0
                || !(0.0..=frame.kind.max_health()).contains(&frame.health)
                || frame.health == 0.0
                || frame.max_health != frame.kind.max_health()
                || !(0.0..=frame.kind.duration()).contains(&frame.remaining)
                || frame.remaining == 0.0
            {
                return false;
            }
            let mut ward = StormWard::new_ward(frame.id, owner, frame.team, center, frame.kind);
            ward.radius = frame.radius;
            ward.health = frame.health;
            ward.remaining = frame.remaining;
            ward.fade_remaining = if frame.stealthed || frame.kind == WardKind::Sentry {
                0.0
            } else {
                SIGHT_WARD_FADE_SECONDS
            };
            wards.push(ward);
        }
        self.wards = wards;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, MATCH_TICK_SECONDS, MatchCommand};

    #[test]
    fn vision_sources_include_heroes_minions_towers_and_wards() {
        let mut game = MatchState::new(HeroId::Sable);
        let hero_pos = game.hero.position;
        assert!(game.place_ward_for(game.hero.instance, WardKind::Sight, Some(hero_pos)));
        let sources = game.team_vision_sources(Team::Tide);
        assert!(sources.iter().any(|e| e.radius == HERO_VISION_RADIUS));
        assert!(
            sources
                .iter()
                .any(|e| e.radius == TOWER_VISION_RADIUS && e.true_sight)
        );
        assert!(
            sources
                .iter()
                .any(|e| e.radius == SIGHT_WARD_RADIUS && !e.true_sight)
        );
    }

    #[test]
    fn sight_ward_fades_into_stealth_and_is_revealed_by_sentry_ward_or_tower() {
        let mut game = MatchState::on_map(HeroId::Sable, crate::test_arena());
        // Remove miniature arena towers so only heroes and wards provide vision.
        game.towers.clear();
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(8.0, 1.0, 0.0);
        assert!(game.apply_command(MatchCommand::PlaceWard {
            kind: WardKind::Sight,
            target: Some([4.0, 0.0, 0.0]),
        }));
        assert_eq!(game.wards().len(), 1);
        assert!(!game.wards()[0].is_stealthed());
        // Before fade completes, enemy hero in range sees the ward.
        assert!(game.can_team_see_ward(Team::Gale, &game.wards()[0]));
        assert!(game.can_team_see_ward(Team::Tide, &game.wards()[0]));

        // Advance past the 1.5s stealth fade timer.
        for _ in 0..100 {
            game.advance_wards(MATCH_TICK_SECONDS);
        }
        assert!(game.wards()[0].is_stealthed());
        // Enemy hero without true sight can no longer see the stealthed ward.
        assert!(!game.can_team_see_ward(Team::Gale, &game.wards()[0]));
        // Allied team still sees its own ward.
        assert!(game.can_team_see_ward(Team::Tide, &game.wards()[0]));

        // Enemy places a Sentry Ward nearby -> true sight reveals the stealthed Sight Ward!
        assert!(game.place_ward_for(
            game.enemy.instance,
            WardKind::Sentry,
            Some(Vec3::new(6.0, 0.0, 0.0)),
        ));
        assert!(game.can_team_see_ward(Team::Gale, &game.wards()[0]));
    }

    #[test]
    fn enemy_basic_attacks_destroy_visible_ward_in_three_hits_but_cannot_hit_stealthed_ward() {
        let mut game = MatchState::on_map(HeroId::Brann, crate::test_arena());
        game.towers.clear();
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(1.5, 1.0, 0.0);
        assert!(game.place_ward_for(
            game.enemy.instance,
            WardKind::Sight,
            Some(Vec3::new(1.5, 0.0, 0.0)),
        ));
        let ward_id = game.wards()[0].id;
        // Let the enemy Sight Ward fade into stealth.
        for _ in 0..100 {
            game.advance_wards(MATCH_TICK_SECONDS);
        }
        assert!(game.wards()[0].is_stealthed());
        game.enemy.position = Vec3::new(15.0, 1.0, 0.0);
        // Without true sight, melee attacks cannot damage the stealthed ward.
        game.release_attack(game.hero.instance, Vec3::X);
        assert_eq!(game.wards()[0].health, SIGHT_WARD_HEALTH);

        // Place an allied Sentry Ward to reveal the enemy ward.
        assert!(game.place_ward_for(
            game.hero.instance,
            WardKind::Sentry,
            Some(Vec3::new(0.5, 0.0, 0.0)),
        ));
        // Three basic attack hits (40 HP each) destroy the 120 HP Sight Ward.
        for expected_hits in 1..=3 {
            game.events.clear();
            game.release_attack(game.hero.instance, Vec3::X);
            if expected_hits < 3 {
                let remaining = game
                    .wards()
                    .iter()
                    .find(|w| w.id == ward_id)
                    .unwrap()
                    .health;
                assert!(
                    (remaining - (SIGHT_WARD_HEALTH - WARD_HIT_DAMAGE * expected_hits as f32))
                        .abs()
                        < 0.01
                );
            } else {
                assert!(game.wards().iter().all(|w| w.id != ward_id));
                assert!(game.events.contains(&SimEvent::WardDestroyed {
                    id: ward_id,
                    kind: WardKind::Sight,
                }));
            }
        }
    }

    #[test]
    fn ward_in_bush_reveals_concealed_enemy_and_sentry_pierces_bush() {
        let mut game = MatchState::new(HeroId::Pip);
        let bush = concealment_bushes(game.terrain())
            .next()
            .expect("Campaign has bushes");
        game.enemy.position = bush.center + Vec3::Y;
        game.hero.position = bush.center + Vec3::new(bush.radius + 5.0, 1.0, 0.0);
        assert!(!game.can_team_see_hero(Team::Tide, &game.enemy));

        // Placing a Sight Ward inside the bush reveals the enemy hero!
        assert!(game.place_ward_for(game.hero.instance, WardKind::Sight, Some(bush.center),));
        assert!(game.can_team_see_hero(Team::Tide, &game.enemy));

        // Remove the Sight Ward and place a Sentry Ward OUTSIDE the bush -> pierces_bushes reveals enemy!
        game.wards.clear();
        assert!(!game.can_team_see_hero(Team::Tide, &game.enemy));
        assert!(game.place_ward_for(
            game.hero.instance,
            WardKind::Sentry,
            Some(bush.center + Vec3::X * (bush.radius + 3.0)),
        ));
        assert!(game.can_team_see_hero(Team::Tide, &game.enemy));
    }

    #[test]
    fn ward_trinket_charges_recharge_and_cap_active_wards_per_hero() {
        let mut game = MatchState::on_map(HeroId::Ione, crate::test_arena());
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        assert_eq!(game.hero.ward_trinket.charges, WARD_MAX_CHARGES);
        assert!(game.place_ward_for(
            game.hero.instance,
            WardKind::Sight,
            Some(Vec3::new(2.0, 0.0, 0.0)),
        ));
        assert!(game.place_ward_for(
            game.hero.instance,
            WardKind::Sight,
            Some(Vec3::new(-2.0, 0.0, 0.0)),
        ));
        assert_eq!(game.hero.ward_trinket.charges, 0);
        assert_eq!(game.wards().len(), 2);
        // No charges left -> placement rejected.
        assert!(!game.place_ward_for(
            game.hero.instance,
            WardKind::Sight,
            Some(Vec3::new(0.0, 0.0, 2.0)),
        ));

        // Recharge one charge over 90s.
        game.hero.ward_trinket.tick(WARD_RECHARGE_SECONDS);
        assert_eq!(game.hero.ward_trinket.charges, 1);
        let oldest_id = game.wards()[0].id;
        assert!(game.place_ward_for(
            game.hero.instance,
            WardKind::Sight,
            Some(Vec3::new(0.0, 0.0, 2.0)),
        ));
        assert_eq!(game.wards().len(), MAX_ACTIVE_WARDS_PER_HERO);
        assert!(game.wards().iter().all(|w| w.id != oldest_id));
    }

    #[test]
    fn terrain_walls_and_pushables_block_vision_line_of_sight() {
        let mut game = MatchState::on_map(HeroId::Sable, crate::test_arena());
        game.towers.clear();
        // `test_arena` has a static cover wall at (-4.0, 1.4, -2.6) with size (1.0, 2.8, 2.6).
        // Place Tide and Gale within 24m (6m apart) on opposite sides of that wall.
        game.hero.position = Vec3::new(-7.0, 1.0, -2.6);
        game.enemy.position = Vec3::new(-1.0, 1.0, -2.6);
        assert!(game.hero.position.distance(game.enemy.position) < HERO_VISION_RADIUS);
        assert!(
            !game.can_team_see_hero(Team::Tide, &game.enemy),
            "static terrain wall must block LOS even within vision radius"
        );
        assert!(game.hero_unseen_by(Team::Tide, &game.enemy));

        // Move both to open ground (clear LOS) and verify vision returns, then place a pushable wall
        // between them and confirm pushable cover also blocks LOS.
        game.hero.position = Vec3::new(0.0, 1.0, -7.0);
        game.enemy.position = Vec3::new(6.0, 1.0, -7.0);
        assert!(game.can_team_see_hero(Team::Tide, &game.enemy));
        let index = game
            .add_pushable_wall(
                crate::TerrainBox {
                    center: [3.0, 1.4, -7.0],
                    size: [1.0, 2.8, 3.0],
                },
                0.3,
            )
            .expect("add pushable wall");
        let screen = &game.pushable_walls()[index];
        assert!(
            screen
                .sphere_cast(game.hero.position, game.enemy.position, 0.01)
                .is_some()
        );
        assert!(
            !game.can_team_see_hero(Team::Tide, &game.enemy),
            "pushable cover must block LOS"
        );
    }

    #[test]
    fn clamped_ward_placement_uses_hero_elevation_when_aiming_downhill_past_range() {
        let mut game = MatchState::new(HeroId::Sable);
        // Stand on Tide's elevated headland and aim downhill past WARD_PLACE_RANGE (12m).
        let core = game.terrain().core_position(Team::Tide);
        game.hero.position = core + Vec3::new(0.0, 1.0, 0.0);
        let far_downhill = core + Vec3::new(40.0, -8.0, 0.0);
        assert!(
            game.place_ward_for(game.hero.instance, WardKind::Sight, Some(far_downhill)),
            "clamped ward placement from elevated ground aiming downhill past 12m must succeed"
        );
        let ward = &game.wards()[0];
        let horiz = (ward.center - game.hero.position).with_y(0.0).length();
        assert!(horiz <= WARD_PLACE_RANGE + 0.1);
    }

    #[test]
    fn tower_grants_vision_and_true_sight_of_enemy_wards() {
        let mut game = MatchState::new(HeroId::Sable);
        let tower = game
            .towers()
            .iter()
            .find(|t| t.team == Team::Tide && t.is_alive())
            .expect("Tide has towers");
        let tower_pos = tower.position;
        // Move Tide hero far away so only the tower provides vision.
        game.hero.position = Vec3::new(-250.0, 1.0, -250.0);
        game.enemy.position = tower_pos + Vec3::new(5.0, 0.1, 0.0);
        assert!(game.can_team_see_hero(Team::Tide, &game.enemy));

        // Enemy places a Sight Ward under Tide's tower and lets it fade -> tower true sight still reveals it!
        assert!(game.place_ward_for(
            game.enemy.instance,
            WardKind::Sight,
            Some(tower_pos + Vec3::new(4.0, 0.0, 0.0)),
        ));
        for _ in 0..100 {
            game.advance_wards(MATCH_TICK_SECONDS);
        }
        assert!(game.wards()[0].is_stealthed());
        assert!(game.can_team_see_ward(Team::Tide, &game.wards()[0]));
    }
}
