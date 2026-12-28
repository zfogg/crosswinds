use std::{iter::Zip, slice, sync::LazyLock};

use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::{Slowable, Team, foe::Foe, friend::Friend};
use crate::{
    BodyPushable, CAMPAIGN_TEAM_SIZE, CollisionFootprint, CombatBody, Combatant,
    HERO_CAPSULE_RADIUS, HeroSilhouette, HorizontalCollider, Hurtbox, SimEvent, Terrain,
    WardTrinket,
    casting::{AbilityAction, CastView},
    modes::arena::cover::CoverRide,
};

pub const HERO_RESPAWN_SECONDS: f32 = 2.5;
const XP_RADIUS: f32 = 12.0;

const BASIC_ATTACK_RECOVERY_SECONDS: f32 = 0.37;

#[derive(Clone, Copy, Debug, Deserialize, Hash, Serialize, PartialEq, Eq)]
pub enum HeroId {
    Brann,
    Sable,
    Ione,
    Pip,
    Kestral,
}

impl HeroId {
    pub const ALL: [Self; 5] = [
        Self::Brann,
        Self::Sable,
        Self::Ione,
        Self::Pip,
        Self::Kestral,
    ];
}

/// A hero's seat for the lifetime of a match, independent of its kit and team.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct HeroInstanceId(pub u8);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum AbilityId {
    BrannShoulderCharge,
    BrannGuardStance,
    BrannAnchorSweep,
    BrannShockwave,
    SablePiercingShot,
    SableSidestep,
    SableSnaringLine,
    SableVolley,
    IoneArcingOrb,
    IoneGroundSlow,
    IoneShield,
    IoneStormZone,
    PipFoldaway,
    PipExpressRoute,
    PipParcelPost,
    PipGrandOpening,
    KestralBelayLine,
    KestralCrossCut,
    KestralLeewardVault,
    KestralTempestMooring,
}

impl AbilityId {
    pub const ALL: [Self; 20] = [
        Self::BrannShoulderCharge,
        Self::BrannGuardStance,
        Self::BrannAnchorSweep,
        Self::BrannShockwave,
        Self::SablePiercingShot,
        Self::SableSidestep,
        Self::SableSnaringLine,
        Self::SableVolley,
        Self::IoneArcingOrb,
        Self::IoneGroundSlow,
        Self::IoneShield,
        Self::IoneStormZone,
        Self::PipFoldaway,
        Self::PipExpressRoute,
        Self::PipParcelPost,
        Self::PipGrandOpening,
        Self::KestralBelayLine,
        Self::KestralCrossCut,
        Self::KestralLeewardVault,
        Self::KestralTempestMooring,
    ];

    pub fn uses_ground_target(self) -> bool {
        self.meta().uses_ground_target
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StatusEffect {
    Slowed { multiplier: f32, remaining: f32 },
    Haste { multiplier: f32, remaining: f32 },
    Shield { amount: f32, remaining: f32 },
    Revealed { to: Team, remaining: f32 },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct HeroDefinition {
    pub id: HeroId,
    pub name: String,
    pub silhouette: HeroSilhouette,
    pub health: f32,
    pub mana: f32,
    pub attack_range: f32,
    pub attack_damage: f32,
    pub attack_windup: f32,
    pub abilities: Vec<AbilityDefinition>,
}

/// Maximum hero level for LoL/Smite-style skill progression (16 total skill points).
pub const MAX_HERO_LEVEL: u32 = 16;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AbilityDefinition {
    pub id: AbilityId,
    pub name: String,
    pub mana: f32,
    pub windup: f32,
    pub recovery: f32,
    pub ranks: Vec<AbilityRank>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct AbilityRank {
    pub level: u32,
    pub power: f32,
    pub cooldown: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct AbilityState {
    pub rank: usize,
    pub cooldown: f32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct HeroStats {
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub minion_kills: u32,
}

#[derive(Clone, Debug)]
pub(crate) enum HeroPassiveState {
    Brann(crate::passives::BrannPassiveState),
    Sable(crate::passives::SablePassiveState),
    Ione(crate::passives::IonePassiveState),
    Pip {
        streak: crate::heroes::pip::parcel::DeliveryStreak,
    },
    Kestral(crate::heroes::kestral::KestralState),
}

impl HeroPassiveState {
    pub fn for_hero(id: HeroId) -> Self {
        match id {
            HeroId::Brann => Self::Brann(Default::default()),
            HeroId::Sable => Self::Sable(Default::default()),
            HeroId::Ione => Self::Ione(Default::default()),
            HeroId::Pip => Self::Pip {
                streak: Default::default(),
            },
            HeroId::Kestral => Self::Kestral(Default::default()),
        }
    }

    pub fn tick_decay(&mut self, now: f32) {
        use crate::StackingPassive;
        match self {
            Self::Brann(state) => state.ballast.tick_decay(now),
            Self::Sable(state) => {
                if state.twin_shot_until > 0.0 && now > state.twin_shot_until {
                    state.twin_shot_until = 0.0;
                }
            }
            Self::Ione(state) => state.tick_decay(now),
            Self::Pip { .. } | Self::Kestral(_) => {}
        }
    }

    pub fn on_death(&mut self) {
        match self {
            Self::Pip { streak } => {
                streak.reset();
            }
            Self::Brann(_) | Self::Sable(_) | Self::Ione(_) | Self::Kestral(_) => {}
        }
    }

    /// Returns whether the hero's passive is currently primed based on the latest decayed state.
    ///
    /// Prefer [`Self::is_ready_at`] when querying before [`Self::tick_decay`] has run for `now`.
    pub fn is_ready(&self) -> bool {
        use crate::StackingPassive;
        match self {
            Self::Brann(state) => state.ballast.stacks() >= state.ballast.max_stacks(),
            Self::Sable(state) => state.twin_shot_until > 0.0,
            Self::Ione(state) => state
                .charges
                .values()
                .any(|counter| counter.stacks() >= counter.max_stacks()),
            Self::Pip { streak } => streak.ready(),
            Self::Kestral(state) => state.ambush_lash_ready,
        }
    }

    /// Returns whether the hero's passive is primed and unexpired at match timestamp `now`.
    pub fn is_ready_at(&self, now: f32) -> bool {
        use crate::StackingPassive;
        match self {
            Self::Brann(state) => {
                state.ballast.stacks() >= state.ballast.max_stacks()
                    && (state.ballast.expires_at() == 0.0 || now < state.ballast.expires_at())
            }
            Self::Sable(state) => state.twin_shot_until > 0.0 && now <= state.twin_shot_until,
            Self::Ione(state) => state.charges.values().any(|counter| {
                counter.stacks() >= counter.max_stacks()
                    && (counter.expires_at() == 0.0 || now < counter.expires_at())
            }),
            Self::Pip { streak } => streak.ready(),
            Self::Kestral(state) => state.ambush_lash_ready,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HeroState {
    pub instance: HeroInstanceId,
    pub definition: HeroDefinition,
    pub team: Team,
    pub position: Vec3,
    pub(crate) previous_position: Vec3,
    pub(crate) spawn: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub mana: f32,
    pub stats: HeroStats,
    pub(crate) recent_attackers: [Option<f32>; CAMPAIGN_TEAM_SIZE * 2],
    pub level: u32,
    pub xp: f32,
    pub skill_points: u32,
    pub attack_cooldown: f32,
    pub attack_serial: u32,
    pub(crate) ability_states: Vec<AbilityState>,
    pub statuses: Vec<StatusEffect>,
    pub(crate) respawn_at: Option<f32>,
    pub(crate) aim_direction: Vec3,
    pub(crate) aim_position: Option<Vec3>,
    pub(crate) pending_attack: Option<AttackWindup>,
    pub(crate) ability_action: Option<AbilityAction>,
    pub(crate) replica_cast: Option<CastView>,
    pub(crate) replica_attack_pose: Option<f32>,
    pub(crate) replica_express_dashing: bool,
    pub(crate) cover_ride: Option<CoverRide>,
    pub(crate) passive: HeroPassiveState,
    pub(crate) movable_pressure: Option<crate::physics::MovablePressure>,
    pub(crate) movement_intent: Vec3,
    /// Rechargeable Storm Ward trinket charges.
    pub ward_trinket: WardTrinket,
    /// Set only on a client replica when the server conceals this hero.
    pub hidden_from_viewer: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct BasicWindupView {
    pub direction: Vec3,
    pub progress: f32,
}

/// Read-only player state shared by simulation, client, and server.
pub trait Player: CombatBody + Friend + Slowable {
    fn instance_id(&self) -> HeroInstanceId;
    fn definition(&self) -> &HeroDefinition;
    fn position(&self) -> Vec3;
    fn previous_position(&self) -> Vec3;
    fn aim_direction(&self) -> Vec3;
    fn level(&self) -> u32;
    fn xp(&self) -> f32;
    fn skill_points(&self) -> u32;
    fn stats(&self) -> HeroStats;
    fn current_mana(&self) -> f32;
    fn attack_cooldown(&self) -> f32;
    fn statuses(&self) -> &[StatusEffect];
    fn ability_states(&self) -> &[AbilityState];
    fn respawn_deadline(&self) -> Option<f32>;

    fn shield_amount(&self) -> f32 {
        self.statuses()
            .iter()
            .filter_map(|status| match status {
                StatusEffect::Shield { amount, remaining } if *remaining > 0.0 => Some(*amount),
                _ => None,
            })
            .sum()
    }

    fn xp_goal(&self) -> f32 {
        self.level() as f32 * 100.0
    }

    fn can_rank_up(&self, id: AbilityId) -> bool {
        self.skill_points() > 0
            && self.abilities().any(|(ability, state)| {
                ability.id == id
                    && ability
                        .ranks
                        .get(state.rank)
                        .is_some_and(|rank| self.level() >= rank.level)
            })
    }

    fn replica_attack_pose(&self) -> Option<f32> {
        None
    }

    fn attack_pose(&self, seconds_before_tick: f32) -> f32 {
        if let Some(pose) = self.replica_attack_pose() {
            return pose;
        }
        if !self.is_alive() || self.attack_cooldown() <= 0.0 {
            return 0.0;
        }
        let remaining = self.attack_cooldown() + seconds_before_tick.max(0.0);
        let recovery = BASIC_ATTACK_RECOVERY_SECONDS;
        if remaining > recovery {
            let windup = self.definition().attack_windup;
            (1.0 - (remaining - recovery) / windup)
                .clamp(0.0, 1.0)
                .powi(2)
        } else {
            (remaining / recovery).powi(2)
        }
    }

    fn respawn_time_remaining(&self, now: f32) -> f32 {
        if self.is_alive() {
            return 0.0;
        }
        self.respawn_deadline()
            .map_or(HERO_RESPAWN_SECONDS, |deadline| (deadline - now).max(0.0))
    }

    fn speed_multiplier(&self) -> f32 {
        let haste = self
            .statuses()
            .iter()
            .filter_map(|status| match *status {
                StatusEffect::Haste {
                    multiplier,
                    remaining,
                } if remaining > 0.0 => Some(multiplier),
                _ => None,
            })
            .fold(1.0, f32::max);
        self.slow_multiplier() * haste
    }

    fn abilities(&self) -> Zip<slice::Iter<'_, AbilityDefinition>, slice::Iter<'_, AbilityState>> {
        self.definition()
            .abilities
            .iter()
            .zip(self.ability_states())
    }
}

impl Player for HeroState {
    fn replica_attack_pose(&self) -> Option<f32> {
        self.replica_attack_pose
    }

    fn instance_id(&self) -> HeroInstanceId {
        self.instance
    }

    fn definition(&self) -> &HeroDefinition {
        &self.definition
    }

    fn position(&self) -> Vec3 {
        self.position
    }

    fn previous_position(&self) -> Vec3 {
        self.previous_position
    }

    fn aim_direction(&self) -> Vec3 {
        self.aim_direction
    }

    fn level(&self) -> u32 {
        self.level
    }

    fn xp(&self) -> f32 {
        self.xp
    }

    fn skill_points(&self) -> u32 {
        self.skill_points
    }

    fn stats(&self) -> HeroStats {
        self.stats
    }

    fn current_mana(&self) -> f32 {
        self.mana
    }

    fn attack_cooldown(&self) -> f32 {
        self.attack_cooldown
    }

    fn statuses(&self) -> &[StatusEffect] {
        &self.statuses
    }

    fn ability_states(&self) -> &[AbilityState] {
        &self.ability_states
    }

    fn respawn_deadline(&self) -> Option<f32> {
        self.respawn_at
    }
}

#[derive(Clone, Debug)]
pub(crate) struct AttackWindup {
    pub(crate) clock: crate::commands::WindupClock,
    pub(crate) direction: Vec3,
    pub(crate) point: Option<Vec3>,
}

impl crate::commands::ActionWindup for AttackWindup {
    fn update_aim(&mut self, direction: Vec3, point: Option<Vec3>) {
        self.direction = direction;
        self.point = point;
    }

    fn clock(&self) -> &crate::commands::WindupClock {
        &self.clock
    }
    fn clock_mut(&mut self) -> &mut crate::commands::WindupClock {
        &mut self.clock
    }
}

impl AttackWindup {
    pub(crate) fn begin(actor: &mut HeroState) -> bool {
        if actor.attack_cooldown > 0.0
            || actor.health <= 0.0
            || actor.pending_attack.is_some()
            || actor.ability_action.is_some()
        {
            return false;
        }
        let duration = actor.definition.attack_windup;
        actor.pending_attack = Some(Self {
            clock: crate::commands::WindupClock::new(duration),
            direction: actor.aim_direction,
            point: actor.aim_position,
        });
        actor.attack_cooldown = duration + BASIC_ATTACK_RECOVERY_SECONDS;
        true
    }

    pub(crate) fn advance(pending: &mut Option<Self>, dt: f32) -> Option<Self> {
        let attack = pending.as_mut()?;
        if !crate::commands::ActionWindup::advance(attack, dt) {
            return None;
        }
        pending.take()
    }
}

impl crate::CatalogEntry for HeroDefinition {
    type Id = HeroId;

    fn id(&self) -> Self::Id {
        self.id
    }

    fn slug(&self) -> &str {
        &self.name
    }
}

impl HeroDefinition {
    pub fn catalog() -> &'static crate::RonCatalog<Self> {
        static ROSTER: LazyLock<crate::RonCatalog<HeroDefinition>> = LazyLock::new(|| {
            crate::RonCatalog::from_ron_str(include_str!("../../../../assets/heroes/roster.ron"))
        });
        &ROSTER
    }

    pub fn roster() -> &'static [Self] {
        Self::catalog().all()
    }

    fn for_id(id: HeroId) -> Self {
        Self::catalog()
            .get(id)
            .unwrap_or_else(|| panic!("assets/heroes/roster.ron is missing {id:?}"))
            .clone()
    }
}

impl HeroState {
    /// Returns whether `skill` of arity `skill_type` is currently ready on this hero.
    ///
    /// For passives, this reflects the latest decayed state (updated each tick by `tick_passives`).
    /// Use [`Self::skill_is_ready_at`] to evaluate timed passive windows against a specific timestamp.
    pub fn skill_is_ready(&self, skill: crate::SkillId, skill_type: crate::SkillType) -> bool {
        self.skill_is_ready_inner(skill, skill_type, None)
    }

    /// Returns whether `skill` of arity `skill_type` is ready at match timestamp `now`.
    pub fn skill_is_ready_at(
        &self,
        skill: crate::SkillId,
        skill_type: crate::SkillType,
        now: f32,
    ) -> bool {
        self.skill_is_ready_inner(skill, skill_type, Some(now))
    }

    fn skill_is_ready_inner(
        &self,
        skill: crate::SkillId,
        skill_type: crate::SkillType,
        now: Option<f32>,
    ) -> bool {
        if skill.skill_type() != skill_type || skill.hero() != self.definition.id {
            return false;
        }
        match skill_type {
            crate::SkillType::SkillPassive => match now {
                Some(now) => self.passive.is_ready_at(now),
                None => self.passive.is_ready(),
            },
            crate::SkillType::SkillPrimary
            | crate::SkillType::SkillSecondary
            | crate::SkillType::SkillTertiary
            | crate::SkillType::SkillUlt => {
                if !self.is_alive() {
                    return false;
                }
                let Some(slot) = skill_type.ability_slot_index() else {
                    return false;
                };
                let Some(ability_id) = skill.ability() else {
                    return false;
                };
                let Some(def) = self.definition.abilities.get(slot) else {
                    return false;
                };
                let Some(state) = self.ability_states.get(slot) else {
                    return false;
                };
                def.id == ability_id
                    && state.rank > 0
                    && state.cooldown <= 0.0
                    && self.mana >= def.mana
            }
        }
    }

    /// Returns whether this hero is standing inside an active zone it deployed via `skill`.
    pub fn is_in_own_zone(&self, game: &crate::MatchState, skill: crate::SkillId) -> bool {
        if skill.hero() != self.definition.id {
            return false;
        }
        let bridge = game.shortcut_active();
        let matches_skill = |source: Option<crate::SkillId>| match skill {
            crate::SkillId::IoneStaticCharge => matches!(
                source,
                Some(crate::SkillId::IoneGroundSlow | crate::SkillId::IoneStormZone)
            ),
            other => source == Some(other),
        };
        game.ground_areas().any(|area| {
            area.owner_hero() == Some(self.instance)
                && matches_skill(area.skill_source())
                && area.contains_actor(game.terrain(), self.position, bridge)
        })
    }

    pub(crate) fn pip_streak_mut(
        &mut self,
    ) -> Option<&mut crate::heroes::pip::parcel::DeliveryStreak> {
        match &mut self.passive {
            HeroPassiveState::Pip { streak, .. } => Some(streak),
            _ => None,
        }
    }

    pub(crate) fn kestral_state(&self) -> Option<&crate::heroes::kestral::KestralState> {
        match &self.passive {
            HeroPassiveState::Kestral(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn kestral_state_mut(
        &mut self,
    ) -> Option<&mut crate::heroes::kestral::KestralState> {
        match &mut self.passive {
            HeroPassiveState::Kestral(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn brann_state(&self) -> Option<&crate::passives::BrannPassiveState> {
        match &self.passive {
            HeroPassiveState::Brann(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn brann_state_mut(&mut self) -> Option<&mut crate::passives::BrannPassiveState> {
        match &mut self.passive {
            HeroPassiveState::Brann(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn sable_state_mut(&mut self) -> Option<&mut crate::passives::SablePassiveState> {
        match &mut self.passive {
            HeroPassiveState::Sable(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn ione_state(&self) -> Option<&crate::passives::IonePassiveState> {
        match &self.passive {
            HeroPassiveState::Ione(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn ione_state_mut(&mut self) -> Option<&mut crate::passives::IonePassiveState> {
        match &mut self.passive {
            HeroPassiveState::Ione(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn replica_express_dashing(&self) -> bool {
        self.replica_express_dashing
    }

    pub(crate) fn set_replica_express_dashing(&mut self, dashing: bool) {
        self.replica_express_dashing = dashing;
    }

    pub(crate) fn at_spawn(
        instance: HeroInstanceId,
        id: HeroId,
        team: Team,
        map: &Terrain,
    ) -> Self {
        let definition = HeroDefinition::for_id(id);
        let spawn = map.hero_spawn(team);
        Self {
            instance,
            health: definition.health,
            mana: definition.mana,
            stats: HeroStats::default(),
            recent_attackers: [None; CAMPAIGN_TEAM_SIZE * 2],
            ability_states: initial_ability_states(&definition),
            definition,
            team,
            position: spawn,
            spawn,
            previous_position: spawn,
            facing: map.spawn_heading(team),
            level: 1,
            xp: 0.0,
            skill_points: 1,
            attack_cooldown: 0.0,
            attack_serial: 0,
            statuses: Vec::new(),
            respawn_at: None,
            aim_direction: map.spawn_heading(team),
            aim_position: None,
            pending_attack: None,
            ability_action: None,
            replica_cast: None,
            replica_attack_pose: None,
            replica_express_dashing: false,
            cover_ride: None,
            passive: HeroPassiveState::for_hero(id),
            movable_pressure: None,
            movement_intent: Vec3::ZERO,
            ward_trinket: WardTrinket::default(),
            hidden_from_viewer: false,
        }
    }
}

impl CombatBody for HeroState {
    fn facing(&self) -> Vec3 {
        self.facing
    }

    fn combatant(&self) -> Combatant {
        Combatant::Hero {
            id: self.instance,
            team: self.team,
            hero: self.definition.id,
        }
    }

    fn hurtbox(&self) -> Hurtbox {
        Hurtbox::from_team(self.position, HERO_CAPSULE_RADIUS, self.team)
    }

    fn health(&self) -> f32 {
        self.health
    }

    fn mana(&self) -> Option<f32> {
        Some(self.mana)
    }

    fn is_alive(&self) -> bool {
        self.health > 0.0
    }

    fn take_damage(&mut self, mut damage: f32) -> f32 {
        let previous = self.health;
        for status in &mut self.statuses {
            if let StatusEffect::Shield { amount, .. } = status {
                let absorbed = amount.min(damage);
                *amount -= absorbed;
                damage -= absorbed;
            }
        }
        self.statuses.retain(
            |status| !matches!(status, StatusEffect::Shield { amount, .. } if *amount <= 0.0),
        );
        self.health = (self.health - damage).max(0.0);
        if previous > 0.0 && self.health <= 0.0 {
            self.passive.on_death();
        }
        previous - self.health
    }
}

impl HeroState {
    pub(crate) fn face(&mut self, direction: Vec3) {
        if self.is_alive()
            && let Some(heading) = direction.with_y(0.0).try_normalize()
        {
            self.facing = heading;
        }
    }

    pub(crate) fn update_respawn(
        &mut self,
        now: f32,
        spawn: Option<Vec3>,
        next_deadline: f32,
    ) -> bool {
        if self.is_alive() {
            return false;
        }
        let deadline = *self.respawn_at.get_or_insert(next_deadline);
        if now < deadline {
            return false;
        }
        let Some(spawn) = spawn else {
            return false;
        };
        self.respawn_at = None;
        self.health = self.definition.health;
        self.mana = self.definition.mana;
        self.position = spawn;
        self.previous_position = spawn;
        self.statuses.clear();
        true
    }

    pub(crate) fn ability_index(&self, ability: AbilityId) -> Option<usize> {
        self.definition
            .abilities
            .iter()
            .position(|definition| definition.id == ability)
    }
}

fn initial_ability_states(hero: &HeroDefinition) -> Vec<AbilityState> {
    hero.abilities
        .iter()
        .map(|_| AbilityState {
            rank: 0,
            cooldown: 0.0,
        })
        .collect()
}

impl BodyPushable for HeroState {
    fn push_transfer(&self) -> f32 {
        if self.definition.id == HeroId::Brann && self.shield_amount() > 0.0 {
            0.12
        } else {
            0.32
        }
    }
}

impl Slowable for HeroState {
    fn apply_slow(&mut self, multiplier: f32, duration: f32) -> bool {
        if duration <= 0.0 || multiplier >= 1.0 {
            return false;
        }
        let multiplier = multiplier.clamp(0.05, 1.0);
        if self.statuses.iter().any(|status| {
            matches!(
                status,
                StatusEffect::Slowed {
                    multiplier: existing,
                    remaining,
                } if *existing <= multiplier && *remaining >= duration - 0.1
            )
        }) {
            return false;
        }
        self.statuses.push(StatusEffect::Slowed {
            multiplier,
            remaining: duration,
        });
        true
    }

    fn is_slowed(&self) -> bool {
        self.statuses.iter().any(|status| {
            matches!(
                status,
                StatusEffect::Slowed {
                    multiplier,
                    remaining,
                } if *remaining > 0.0 && *multiplier < 1.0
            )
        })
    }

    fn slow_multiplier(&self) -> f32 {
        self.statuses
            .iter()
            .filter_map(|status| match *status {
                StatusEffect::Slowed {
                    multiplier,
                    remaining,
                } if remaining > 0.0 => Some(multiplier),
                _ => None,
            })
            .fold(1.0, f32::min)
    }
}

impl HorizontalCollider for HeroState {
    fn collision_footprint(&self) -> Option<CollisionFootprint> {
        self.is_alive()
            .then(|| CollisionFootprint::hero(self.definition.id, self.position, self.facing))
    }
}

const MANA_PER_SECOND: f32 = 8.0;
pub const CORE_HEAL_RADIUS: f32 = 2.0;
const CORE_HEAL_PER_SECOND: f32 = 46.0;

impl HeroState {
    pub fn healing_center(&self, terrain: &Terrain) -> Vec3 {
        if terrain.arena_site().is_some() {
            self.spawn
        } else {
            terrain.core_position(self.team) + Vec3::Y
        }
    }

    pub(crate) fn tick_vitals(&mut self, dt: f32, home: Vec3) {
        self.attack_cooldown = (self.attack_cooldown - dt).max(0.0);
        self.ward_trinket.tick(dt);
        for state in &mut self.ability_states {
            state.cooldown = (state.cooldown - dt).max(0.0);
        }
        self.statuses.retain_mut(|status| match status {
            StatusEffect::Slowed { remaining, .. }
            | StatusEffect::Haste { remaining, .. }
            | StatusEffect::Shield { remaining, .. }
            | StatusEffect::Revealed { remaining, .. } => {
                *remaining -= dt;
                *remaining > 0.0
            }
        });
        if !self.is_alive() {
            return;
        }
        self.mana = (self.mana + MANA_PER_SECOND * dt).min(self.definition.mana);
        if self.position.distance_squared(home) < CORE_HEAL_RADIUS * CORE_HEAL_RADIUS {
            self.health = (self.health + CORE_HEAL_PER_SECOND * dt).min(self.definition.health);
        }
    }
}

impl HeroState {
    pub(crate) fn nearby_defeat_xp(&self, events: &[SimEvent]) -> f32 {
        if !self.is_alive() {
            return 0.0;
        }
        events
            .iter()
            .filter_map(|event| {
                let SimEvent::Death(death) = event else {
                    return None;
                };
                (death.victim.is_foe_of(self.team())
                    && death.position.distance_squared(self.position) <= XP_RADIUS * XP_RADIUS)
                    .then_some(death.victim)
            })
            .map(|victim| match victim {
                Combatant::Hero { .. } => 75.0,
                Combatant::Minion { .. } => 24.0,
                Combatant::Tower { .. } | Combatant::Barge { .. } => 0.0,
            })
            .sum()
    }

    pub(crate) fn gain_xp(&mut self, amount: f32) -> u32 {
        if self.level >= MAX_HERO_LEVEL {
            self.xp = 0.0;
            return 0;
        }
        self.xp += amount;
        let start_level = self.level;
        while self.level < MAX_HERO_LEVEL && self.xp >= self.xp_goal() {
            self.xp -= self.xp_goal();
            self.level += 1;
            self.skill_points += 1;
        }
        if self.level >= MAX_HERO_LEVEL {
            self.xp = 0.0;
        }
        self.level - start_level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_is_a_friend_or_foe_relative_to_the_viewing_team() {
        let hero = HeroState::at_spawn(
            HeroInstanceId(2),
            HeroId::Sable,
            Team::Tide,
            crate::test_arena(),
        );
        let player: &dyn Player = &hero;

        assert_eq!(player.instance_id(), HeroInstanceId(2));
        assert_eq!(player.team(), Team::Tide);
        assert!(player.is_friend_of(Team::Tide));
        assert!(player.is_foe_of(Team::Gale));
        assert!(!player.is_foe_of(Team::Tide));
        assert!(!player.is_friend_of(Team::Gale));
    }

    #[test]
    fn strongest_haste_and_slow_combine_and_expire_on_ticks() {
        let mut hero = HeroState::at_spawn(
            HeroInstanceId(0),
            HeroId::Sable,
            Team::Tide,
            crate::test_arena(),
        );
        hero.statuses.extend([
            StatusEffect::Haste {
                multiplier: 1.2,
                remaining: 2.0,
            },
            StatusEffect::Haste {
                multiplier: 1.4,
                remaining: 1.0,
            },
            StatusEffect::Slowed {
                multiplier: 0.5,
                remaining: 0.5,
            },
        ]);
        assert!((Player::speed_multiplier(&hero) - 0.7).abs() < 0.0001);
        assert!(hero.is_slowed());
        hero.tick_vitals(0.5, Vec3::splat(999.0));
        assert!((Player::speed_multiplier(&hero) - 1.4).abs() < 0.0001);
        assert!(!hero.is_slowed());
        hero.tick_vitals(0.5, Vec3::splat(999.0));
        assert!((Player::speed_multiplier(&hero) - 1.2).abs() < 0.0001);
        hero.tick_vitals(1.0, Vec3::splat(999.0));
        assert_eq!(Player::speed_multiplier(&hero), 1.0);
    }

    #[test]
    fn haste_changes_authoritative_movement_without_changing_input() {
        let mut game = crate::MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let start = Vec3::new(0.0, 1.0, 0.0);
        game.hero.position = start;
        let id = game.hero.instance;
        let command = crate::MatchCommand::Move {
            direction: [1.0, 0.0, 0.0],
        };
        assert!(game.apply_hero_command(id, command, 1.0, false));
        let normal = game.hero.position.distance(start);
        game.hero.position = start;
        game.hero.statuses.push(StatusEffect::Haste {
            multiplier: 1.4,
            remaining: 1.0,
        });
        assert!(game.apply_hero_command(id, command, 1.0, false));
        let boosted = game.hero.position.distance(start);
        assert!((normal - 1.0).abs() < 0.001);
        assert!((boosted - 1.4).abs() < 0.001);
    }

    #[test]
    fn passive_is_ready_at_respects_expiration_before_tick_decay() {
        use crate::{SkillId, SkillType, StackingPassive};

        let mut sable = HeroState::at_spawn(
            HeroInstanceId(0),
            HeroId::Sable,
            Team::Tide,
            crate::test_arena(),
        );
        sable.sable_state_mut().unwrap().twin_shot_until = 5.0;
        assert!(sable.skill_is_ready(SkillId::SableRiggingRhythm, SkillType::SkillPassive));
        assert!(sable.skill_is_ready_at(SkillId::SableRiggingRhythm, SkillType::SkillPassive, 5.0));
        assert!(!sable.skill_is_ready_at(
            SkillId::SableRiggingRhythm,
            SkillType::SkillPassive,
            5.1
        ));
        sable.passive.tick_decay(5.1);
        assert!(!sable.skill_is_ready(SkillId::SableRiggingRhythm, SkillType::SkillPassive));

        let mut brann = HeroState::at_spawn(
            HeroInstanceId(1),
            HeroId::Brann,
            Team::Tide,
            crate::test_arena(),
        );
        brann
            .brann_state_mut()
            .unwrap()
            .ballast
            .add_stack(3, 1.0, 4.0);
        assert!(brann.skill_is_ready_at(
            SkillId::BrannDeadweightMomentum,
            SkillType::SkillPassive,
            4.9
        ));
        assert!(!brann.skill_is_ready_at(
            SkillId::BrannDeadweightMomentum,
            SkillType::SkillPassive,
            5.0
        ));

        let mut pip = HeroState::at_spawn(
            HeroInstanceId(2),
            HeroId::Pip,
            Team::Tide,
            crate::test_arena(),
        );
        pip.pip_streak_mut().unwrap().hit_enemy_hero();
        pip.pip_streak_mut().unwrap().hit_enemy_hero();
        assert!(pip.skill_is_ready_at(SkillId::PipPriorityParcel, SkillType::SkillPassive, 100.0));
        pip.passive.on_death();
        assert!(!pip.skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive));
    }
}
