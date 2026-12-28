//! Simulation event types and match outcome enums emitted during ticks.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, AttackResolution, CcKind, ChannelInterrupt, ChannelKind, CleanseFilter, Combatant,
    ContestedPushTransition, Damage, Death, DeliveryTransition, DeliveryZoneTransition,
    ExpressDashTransition, HeroInstanceId, ItemId, KestralTransition, PassiveTriggerKind,
    ProjectileImpact, RelicId, ScreenTransition, Team, TerrainImpulseSource,
    TerrainImpulseTransition, TerrainSurface,
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum MatchOutcome {
    InProgress,
    TideVictory,
    GaleVictory,
}

/// A physical recipient for reusable impact feedback from any ability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImpactFeedbackTarget {
    Body(Combatant),
    Movable(u32),
}

/// The surface receiving a projectile mark. Effects can reuse this for abilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpactMarkTarget {
    Body(Combatant),
    Movable(u32),
    Terrain(TerrainSurface),
    Core(Team),
    Banner(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimEvent {
    AbilityAttempt(AbilityId),
    AbilityControl(AbilityId),
    AbilityRejected {
        ability: AbilityId,
        reason: AbilityRejection,
    },
    AbilityCost {
        ability: AbilityId,
        windup_s: f32,
        mana: f32,
    },
    AbilityShield {
        ability: AbilityId,
        amount: f32,
    },
    AbilityDash {
        ability: AbilityId,
        distance: f32,
    },
    AssistCredited {
        killer: HeroInstanceId,
        victim: HeroInstanceId,
        assistant: HeroInstanceId,
    },
    Death(Death),
    HeroRespawned(Team),
    Damage(Damage),
    ProjectileImpact(ProjectileImpact),
    ImpactMark {
        source: Combatant,
        target: ImpactMarkTarget,
        point: Vec3,
        normal: Vec3,
        tick_fraction: f32,
    },
    ImpactFeedback {
        target: ImpactFeedbackTarget,
        friendly: bool,
        tick_fraction: f32,
    },
    AttackResolved(AttackResolution),
    AttackStarted {
        source: Combatant,
        position: Vec3,
    },
    AttackCanceled {
        source: Combatant,
    },
    AttackReleased {
        source: Combatant,
        position: Vec3,
    },
    MinionStrike {
        id: u32,
        position: Vec3,
        landed: bool,
        tick_fraction: f32,
    },
    AbilityStarted(AbilityId),
    CastStarted {
        caster: HeroInstanceId,
        ability: AbilityId,
    },
    AbilityReleased(AbilityId),
    AbilityCanceled(AbilityId),
    CastEnded {
        caster: HeroInstanceId,
        ability: AbilityId,
        released: bool,
    },
    AbilityRanked(AbilityId),
    AbilityLocked(AbilityId),
    InvalidPlacement(AbilityId),
    NotEnoughMana,
    LevelUp,
    AnchorOpened,
    AnchorCaptured(Team),
    AnchorClosed,
    Dash,
    ShieldApplied,
    ZoneCreated,
    ShockwaveReleased,
    TerrainPushStarted {
        one_way: bool,
    },
    ContestedPush(ContestedPushTransition),
    MinionMovableMode {
        enabled: bool,
    },
    BushVisibility {
        hidden: bool,
    },
    PriorityParcel {
        owner: HeroInstanceId,
        position: Vec3,
        transition: DeliveryTransition,
    },
    FoldingScreen(ScreenTransition),
    DeliveryZone(DeliveryZoneTransition),
    WindRibbon(WindRibbonTransition),
    ExpressDash(ExpressDashTransition),
    TerrainImpulse(TerrainImpulseTransition, TerrainImpulseSource),
    Kestral(KestralTransition),
    PassiveTriggered {
        owner: HeroInstanceId,
        kind: PassiveTriggerKind,
        position: Vec3,
    },
    CrowdControlApplied {
        source: Combatant,
        target: Combatant,
        kind: CcKind,
        duration: f32,
    },
    CrowdControlCleansed {
        target: Combatant,
        filter: CleanseFilter,
        removed: usize,
    },
    ChannelCompleted {
        hero: HeroInstanceId,
        kind: ChannelKind,
    },
    ChannelInterrupted {
        hero: HeroInstanceId,
        kind: ChannelKind,
        reason: ChannelInterrupt,
    },
    GoldAwarded {
        hero: HeroInstanceId,
        amount: u32,
    },
    ItemPurchased {
        hero: HeroInstanceId,
        item: ItemId,
        slot: u8,
        gold_spent: u32,
    },
    ItemSold {
        hero: HeroInstanceId,
        item: ItemId,
        slot: u8,
        gold_refunded: u32,
        full_undo: bool,
    },
    RelicSelected {
        hero: HeroInstanceId,
        relic: RelicId,
    },
    RelicActivated {
        hero: HeroInstanceId,
        relic: RelicId,
        position: Vec3,
    },
    RecallStarted {
        hero: HeroInstanceId,
    },
    RecallCompleted {
        hero: HeroInstanceId,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindRibbonTransition {
    Created,
    Activated,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityRejection {
    Cooldown,
    Mana,
    CrowdControlled,
}
