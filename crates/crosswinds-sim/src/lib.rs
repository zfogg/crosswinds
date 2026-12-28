//! Deterministic, window-free gameplay model. The client and future server both consume this crate.

mod aim;
mod anchor;
pub mod bodies;
mod bot;
#[cfg(test)]
mod campaign;
mod casting;
mod catalog;
mod channel;
mod commands;
mod events;
mod foliage;
pub mod heroes;
mod match_state;
pub mod modes;
mod navigation;
mod objectives;
mod passives;
pub mod physics;
mod practice;
pub mod presentation;
mod progression;
mod random;
pub mod script;
mod seat_map;
pub mod skills;
mod stats;
mod status;
mod team_roles;
mod terrain;
pub mod zones;

pub use aim::{AimContact, PlacementPreview, TargetKind, TargetVitals};
pub use anchor::{AnchorSite, AnchorState};
pub use bodies::{
    AbilityDefinition, AbilityId, AbilityRank, AbilityState, Allegiance, BasicWindupView,
    BossTelegraph, BossTelegraphKind, CORE_HEAL_RADIUS, CORE_RADIUS, CampLifecycle, CampState,
    CampTimerStatus, CampTimerView, CampaignBarge, Foe, Friend, HERO_RESPAWN_SECONDS,
    HeroDefinition, HeroId, HeroInstanceId, HeroState, HeroStats, MAX_HERO_LEVEL, MINION_RADIUS,
    Minion, MinionKind, NeutralProfile, NeutralUnit, Player, Slowable, StatusEffect, TOWER_RADIUS,
    Team, Tower, TowerLine, minion_geometry,
};
pub use casting::CastView;
pub use catalog::{CatalogEntry, RonCatalog};
pub use channel::{ActiveChannel, ChannelAction, ChannelInterrupt, ChannelKind, InterruptPolicy};
pub use commands::{MatchCommand, WindupClock};
pub use events::{
    AbilityRejection, BossPitPhase, ImpactFeedbackTarget, ImpactMarkTarget, MatchOutcome, SimEvent,
    WindRibbonTransition,
};
pub use foliage::{CORE_GROVE, ConcealmentBush, HEADLAND_GROVES, concealment_bushes};
pub use heroes::{
    DELIVERY_BANNER_RADIUS, DeliveryGustFrame, DeliveryTransition, DeliveryZone, DeliveryZoneFrame,
    DeliveryZoneTransition, FoldingScreen, KestralTransition, MOORING_CAPSTAN_RADIUS,
    MOORING_RADIUS, ScreenPhase, ScreenRecall, ScreenTransition, Shockwave, TempestMooring,
    TempestMooringFrame, WindRibbon, WindRibbonFrame,
};
pub use match_state::MatchState;
pub use navigation::Navigator;
pub use objectives::{ObjectiveEvent, ObjectiveKind};
pub use passives::{PassiveTriggerKind, StackingPassive};
pub use physics::{
    AttackOutcome, AttackResolution, BodyPushable, BodyUnpushable, CollisionFootprint, CombatBody,
    Combatant, ConstrainedMove, Damage, Damageable, Death, Deck, DynamicPushableFrame,
    FreeHorizontal, HeroSilhouette, HitShape, HorizontalCollider, HorizontalFoeBoundary,
    HorizontalFriendlyBoundary, HorizontalLine, Hurtbox, MINION_MODEL_LIFT, MotionConstraint,
    MotionRule, Movable, MovableContact, MovableContext, MovableInteraction, MovablePressure,
    MovableResponse, OneWayRail, PROJECTILE_RADIUS, PhysicalBody, PhysicalShape, ProjectileFrame,
    ProjectileImpact, ProjectileKind, PushableWall, contested_push_ratio, hit_shape_rotation,
    locomotion::{
        ContestedPushTransition, ExpressDashTransition, TerrainImpulseSource,
        TerrainImpulseTransition,
    },
    visit_hit_shapes,
};
pub use practice::{PracticeDrill, ScriptSkillAdjustment};
pub use random::{
    MAX_RANDOM_SEED_GLYPHS, RANDOM_SEED_ENV, RandomSeed, RandomSeedError, RandomSeedSource, SimRng,
};
pub use seat_map::{SEAT_COUNT, SeatMap};
pub use skills::{
    ABILITY_META, AbilityMeta, AbilityReach, AttackStyle, HeroKit, PassiveMeta, SkillId,
    SkillShape, SkillType,
};
pub use stats::{EffectiveStats, StatContributor, StatModifiers};
pub use status::{
    CcKind, CcMask, CcOutcome, CcTracker, CleanseFilter, CrowdControllable,
    DR_MIN_DURATION_SECONDS, DR_MULTIPLIERS, DR_WINDOW_SECONDS,
};
pub use team_roles::{CAMPAIGN_TEAM_SIZE, TeamRole};
pub use terrain::{
    BossEvolution, BridgeContact, BushSite, CampBuffKind, CampId, CampSite, DropEdge,
    HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT, NeutralKind, PushSurface, PushableKind, Terrain,
    TerrainBox, TerrainSurface, TerrainSurfaceContact, WindLiftSite,
};
pub use zones::{DeployedZone, GroundArea, PlacedZone, ZoneBehavior, ZoneKind};

pub const CORE_MAX_HEALTH: f32 = 1000.0;
pub const MATCH_TICK_HZ: u32 = 60;
pub const MATCH_TICK_SECONDS: f32 = 1.0 / MATCH_TICK_HZ as f32;

#[cfg(test)]
fn test_arena() -> &'static Terrain {
    static ARENA: std::sync::LazyLock<Terrain> = std::sync::LazyLock::new(|| {
        Terrain::from_ron(include_str!("../testdata/combat_arena.ron")).unwrap()
    });
    &ARENA
}
