//! Simulation event types and match outcome enums emitted during ticks.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, AttackResolution, CampBuffKind, CampId, CcKind, ChannelInterrupt, ChannelKind,
    CleanseFilter, Combatant, ContestedPushTransition, Damage, Death, DeliveryTransition,
    DeliveryZoneTransition, ExpressDashTransition, HeroInstanceId, KestralTransition, NeutralKind,
    PassiveTriggerKind, ProjectileImpact, ScreenTransition, Team, TerrainImpulseSource,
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

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum BossPitPhase {
    SquallHerald,
    TempestLeviathan,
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
    DualBridgeOverride {
        active: bool,
        duration_s: f32,
    },
    WindLiftUsed {
        vent_id: u8,
        rider: Option<HeroInstanceId>,
        origin: Vec3,
        elevation_delta: f32,
    },
    BreachGatePushed {
        gate_id: u32,
    },
    BossPitEvolved {
        phase: BossPitPhase,
    },
    BossPitBargeSummoned {
        team: Team,
    },
    CampCleared {
        camp: CampId,
        kind: NeutralKind,
        killer_team: Team,
        killer_hero: HeroInstanceId,
        stolen: bool,
        respawn_at: f32,
        position: Vec3,
    },
    CampBuffGranted {
        hero: HeroInstanceId,
        team: Team,
        kind: CampBuffKind,
        duration_s: f32,
        transferred: bool,
    },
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
