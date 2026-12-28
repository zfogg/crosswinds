use serde::{Deserialize, Serialize};

use crate::{AbilitySlot, HeroPick, MatchId, NetEntityId, PlayerId, ServerTick, Team};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Baseline(pub Snapshot);

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Snapshot {
    pub match_id: MatchId,
    pub tick: ServerTick,
    pub simulation_rate: f32,
    pub scripted_seats: u16,
    pub time: f32,
    pub last_input: Option<u32>,
    pub heroes: Vec<HeroFrame>,
    pub minions: Vec<MinionFrame>,
    #[serde(default)]
    pub neutrals: Vec<NeutralFrame>,
    #[serde(default)]
    pub camp_timers: Vec<CampTimerFrame>,
    #[serde(default)]
    pub campaign_barge: Option<CampaignBargeFrame>,
    pub towers: Vec<TowerFrame>,
    pub pushable_walls: Vec<[f32; 3]>,
    pub dynamic_pushables: Vec<crosswinds_sim::DynamicPushableFrame>,
    pub wind_ribbons: Vec<crosswinds_sim::WindRibbonFrame>,
    pub delivery_zones: Vec<crosswinds_sim::DeliveryZoneFrame>,
    pub tempest_moorings: Vec<crosswinds_sim::TempestMooringFrame>,
    pub pushable_latched: Vec<bool>,
    pub pushable_cooldowns: Vec<bool>,
    #[serde(default)]
    pub wind_lift_cooldowns: Vec<f32>,
    #[serde(default)]
    pub dual_bridge_override: f32,
    pub cores: [CoreFrame; 2],
    pub arena: Option<ArenaFrame>,
    pub anchor: AnchorFrame,
    pub bridge_effective_tick: ServerTick,
    pub projectiles: Vec<ProjectileFrame>,
    pub zones: Vec<ZoneFrame>,
    pub shockwaves: Vec<ShockwaveFrame>,
    pub events: Vec<MatchEvent>,
    pub objectives: Vec<crosswinds_sim::ObjectiveEvent>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct ArenaFrame {
    pub cover_seed: u64,
    pub push_event: bool,
    pub tickets: crosswinds_sim::modes::arena::ArenaTickets,
    pub barge: Option<crosswinds_sim::modes::arena::BargeStatus>,
    pub winner: Option<Team>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct AbilityFrame {
    pub rank: u8,
    pub cooldown: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct CastFrame {
    pub slot: AbilitySlot,
    pub direction: [f32; 3],
    pub pose: f32,
    pub windup: bool,
    pub ground: Option<([f32; 3], f32)>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct HeroFrame {
    pub player: PlayerId,
    pub pick: HeroPick,
    pub team: Team,
    pub position: [f32; 3],
    pub facing: [f32; 3],
    pub alive: bool,
    pub priority_parcel_ready: bool,
    pub revealed_to_viewer: bool,
    pub hidden_in_bush: bool,
    pub vitals: Option<HeroVitals>,
    pub stats: crosswinds_sim::HeroStats,
    pub level: u32,
    pub xp: f32,
    pub skill_points: u32,
    pub attack_cooldown: f32,
    pub attack_pose: f32,
    pub attack_serial: u32,
    pub respawn_seconds: f32,
    pub slowed: bool,
    pub cc_mask: crosswinds_sim::CcMask,
    pub speed_multiplier: f32,
    pub dashing: bool,
    #[serde(default)]
    pub camp_buffs: Vec<CampBuffFrame>,
    pub abilities: [AbilityFrame; 4],
    pub cast: Option<CastFrame>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct CampBuffFrame {
    pub kind: crosswinds_sim::CampBuffKind,
    pub remaining: f32,
}

impl HeroFrame {
    /// Zero out live spatial, combat, ability, and status state when the hero
    /// is concealed in a bush while keeping scoreboard roster fields intact.
    pub fn scrub_concealed(&mut self) {
        if !self.hidden_in_bush {
            return;
        }
        self.position = [0.0; 3];
        self.facing = [0.0, 0.0, -1.0];
        self.priority_parcel_ready = false;
        self.vitals = None;
        self.attack_cooldown = 0.0;
        self.attack_pose = 0.0;
        self.attack_serial = 0;
        self.slowed = false;
        self.cc_mask = crosswinds_sim::CcMask::default();
        self.speed_multiplier = 1.0;
        self.dashing = false;
        self.camp_buffs.clear();
        self.abilities = [AbilityFrame::default(); 4];
        self.cast = None;
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct HeroVitals {
    pub health: f32,
    pub max_health: f32,
    pub mana: f32,
    pub max_mana: f32,
    pub shield: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct MinionFrame {
    pub kind: crosswinds_sim::MinionKind,
    pub id: u32,
    pub team: Team,
    pub position: [f32; 3],
    pub facing: [f32; 3],
    pub health: f32,
    pub attack_pose: f32,
    pub slowed: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct NeutralFrame {
    pub id: u32,
    pub camp: crosswinds_sim::CampId,
    pub kind: crosswinds_sim::NeutralKind,
    pub position: [f32; 3],
    pub facing: [f32; 3],
    pub health: f32,
    pub max_health: f32,
    pub attack_pose: f32,
    pub leashing: bool,
    pub cc_mask: crosswinds_sim::CcMask,
    pub boss_telegraph: Option<([f32; 3], f32, u8)>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct CampTimerFrame {
    pub camp: crosswinds_sim::CampId,
    pub kind: crosswinds_sim::NeutralKind,
    pub position: [f32; 3],
    pub status: crosswinds_sim::CampTimerStatus,
    pub buff: Option<crosswinds_sim::CampBuffKind>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct CampaignBargeFrame {
    pub id: u32,
    pub team: Team,
    pub position: [f32; 3],
    pub facing: [f32; 3],
    pub health: f32,
    pub max_health: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TowerFrame {
    pub id: u32,
    pub health: f32,
    pub telegraph: Option<([f32; 3], f32)>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct CoreFrame {
    pub team: Team,
    pub health: f32,
    pub protected: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum AnchorFrame {
    Ready,
    Capturing { team: Team, remaining: f32 },
    Scheduled { team: Team },
    Open { remaining: f32 },
    Cooling { remaining: f32 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct ProjectileFrame {
    pub id: u32,
    pub team: Team,
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub kind: crosswinds_sim::ProjectileKind,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct ZoneFrame {
    pub id: u32,
    pub owner: PlayerId,
    pub center: [f32; 3],
    pub radius: f32,
    pub remaining: f32,
    pub storm: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct ShockwaveFrame {
    pub id: u32,
    pub owner: PlayerId,
    pub origin: [f32; 3],
    pub radius: f32,
    pub max_radius: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct MatchEvent {
    pub tick: ServerTick,
    pub ordinal: u16,
    pub effect: GameplayEvent,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ImpactFeedbackRecipient {
    Body { id: NetEntityId, team: Option<Team> },
    Movable(u32),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ImpactMarkRecipient {
    Body { id: NetEntityId, team: Option<Team> },
    Movable(u32),
    StaticTerrain(u64),
    ArenaCover(u32),
    Core(Team),
    Banner(u32),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum GameplayEvent {
    ImpactMark {
        source: NetEntityId,
        source_team: Option<Team>,
        target: ImpactMarkRecipient,
        point: [f32; 3],
        normal: [f32; 3],
        tick_fraction: f32,
    },
    ImpactFeedback {
        target: ImpactFeedbackRecipient,
        friendly: bool,
        tick_fraction: f32,
    },
    PriorityParcelReady {
        player: PlayerId,
        position: [f32; 3],
    },
    PassiveTriggered {
        player: PlayerId,
        kind: crosswinds_sim::PassiveTriggerKind,
        position: [f32; 3],
    },
    Attack {
        source: NetEntityId,
        team: Option<Team>,
        position: [f32; 3],
    },
    Death {
        source: NetEntityId,
        victim: NetEntityId,
        teams: [Option<Team>; 2],
        position: [f32; 3],
    },
    Damage {
        source: NetEntityId,
        target: NetEntityId,
        teams: [Option<Team>; 2],
        position: [f32; 3],
        amount: f32,
        tick_fraction: f32,
    },
    Impact {
        source: NetEntityId,
        from: [f32; 3],
        position: [f32; 3],
        direction: [f32; 3],
        team: Team,
        kind: crosswinds_sim::ProjectileKind,
        hit: bool,
        blocked: bool,
        stopped: bool,
        tick_fraction: f32,
    },
    Bridge {
        open: bool,
    },
    DualBridgeOverride {
        active: bool,
    },
    WindLiftUsed {
        vent_id: u8,
        player: Option<PlayerId>,
        origin: [f32; 3],
        elevation_delta: f32,
    },
    MinionStrike {
        id: u32,
        position: [f32; 3],
        landed: bool,
        tick_fraction: f32,
    },
    CastRequest {
        player: PlayerId,
        sequence: u32,
        slot: AbilitySlot,
        accepted: bool,
    },
    AbilityStarted {
        player: PlayerId,
        slot: AbilitySlot,
    },
    AbilityReleased {
        player: PlayerId,
        slot: AbilitySlot,
    },
    CastEnded {
        player: PlayerId,
        sequence: u32,
        released: bool,
    },
    CrowdControlApplied {
        source: NetEntityId,
        target: NetEntityId,
        teams: [Option<Team>; 2],
        kind: crosswinds_sim::CcKind,
        duration: f32,
    },
    CampCleared {
        camp: crosswinds_sim::CampId,
        kind: crosswinds_sim::NeutralKind,
        killer_team: Team,
        stolen: bool,
        position: [f32; 3],
    },
    CampBuffGranted {
        player: PlayerId,
        kind: crosswinds_sim::CampBuffKind,
        duration_s: f32,
        transferred: bool,
    },
}
