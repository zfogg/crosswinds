//! Neutral jungle camps, epic boss evolution (Squall Herald -> Tempest Leviathan),
//! camp buffs (`CampBuffKind: StatContributor`), and campaign Storm Barge summoning.

use glam::{Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};

use crate::{
    Allegiance, AttackOutcome, AttackResolution, BodyPushable, CampBuffKind, CampId, CampSite,
    CcKind, CcMask, CcOutcome, CcTracker, CleanseFilter, CollisionFootprint, CombatBody, Combatant,
    CrowdControllable, Foe, HeroInstanceId, HeroState, HorizontalCollider, Hurtbox, NeutralKind,
    SEAT_COUNT, SeatMap, SimEvent, Slowable, StatContributor, StatModifiers, Team, Terrain, Tower,
    modes::arena::{BARGE_RADIUS, Barge, BargeRules},
    physics::{collision::GroundedBody, locomotion::BodyInteraction},
};

const CAMP_SCOUT_RANGE: f32 = 24.0;
const LEASH_RETURN_SPEED_MULT: f32 = 1.45;
const LEASH_REGEN_FRACTION_PER_S: f32 = 0.25;
const LEASH_HOME_TOLERANCE: f32 = 0.65;
const AGGRO_DROP_BUFFER: f32 = 3.5;
const ATTACK_WINDUP_S: f32 = 0.24;
const PRE_EVOLUTION_DESPAWN_MARGIN_S: f32 = 15.0;
const BOSS_PATTERN_INTERVAL_S: f32 = 5.5;
const BUFF_TRANSFER_MIN_DURATION_S: f32 = 30.0;
const TEMPEST_BANNER_MINION_AURA_RANGE: f32 = 14.0;
const TEMPEST_BANNER_MINION_DAMAGE_MULT: f32 = 1.35;
const BARGE_RAM_COOLDOWN_S: f32 = 2.5;

/// Static combat and reward profile for each [`NeutralKind`].
#[derive(Clone, Copy, Debug)]
pub struct NeutralProfile {
    pub radius: f32,
    pub max_health: f32,
    pub attack_damage: f32,
    pub attack_range: f32,
    pub move_speed: f32,
    pub attack_cadence: f32,
    pub xp_reward: f32,
    pub push_transfer: f32,
    pub hard_cc_immune: bool,
    pub non_hostile: bool,
}

impl NeutralKind {
    pub const fn profile(self) -> NeutralProfile {
        match self {
            Self::GaleWisp => NeutralProfile {
                radius: 0.55,
                max_health: 280.0,
                attack_damage: 16.0,
                attack_range: 4.5,
                move_speed: 3.2,
                attack_cadence: 1.1,
                xp_reward: 28.0,
                push_transfer: 0.26,
                hard_cc_immune: false,
                non_hostile: false,
            },
            Self::BasaltCrag => NeutralProfile {
                radius: 0.50,
                max_health: 220.0,
                attack_damage: 14.0,
                attack_range: 1.85,
                move_speed: 3.1,
                attack_cadence: 1.0,
                xp_reward: 20.0,
                push_transfer: 0.22,
                hard_cc_immune: false,
                non_hostile: false,
            },
            Self::ReefBrute => NeutralProfile {
                radius: 0.85,
                max_health: 680.0,
                attack_damage: 34.0,
                attack_range: 2.3,
                move_speed: 3.2,
                attack_cadence: 1.2,
                xp_reward: 65.0,
                push_transfer: 0.14,
                hard_cc_immune: false,
                non_hostile: false,
            },
            Self::BarnacleSkitterer => NeutralProfile {
                radius: 0.48,
                max_health: 190.0,
                attack_damage: 12.0,
                attack_range: 1.65,
                move_speed: 3.5,
                attack_cadence: 0.9,
                xp_reward: 18.0,
                push_transfer: 0.28,
                hard_cc_immune: false,
                non_hostile: false,
            },
            Self::IroncladHermit => NeutralProfile {
                radius: 0.80,
                max_health: 740.0,
                attack_damage: 28.0,
                attack_range: 2.15,
                move_speed: 2.8,
                attack_cadence: 1.3,
                xp_reward: 60.0,
                push_transfer: 0.10,
                hard_cc_immune: false,
                non_hostile: false,
            },
            Self::SlipstreamStrider => NeutralProfile {
                radius: 0.65,
                max_health: 420.0,
                attack_damage: 0.0,
                attack_range: 0.0,
                move_speed: 4.1,
                attack_cadence: 1.5,
                xp_reward: 50.0,
                push_transfer: 0.30,
                hard_cc_immune: false,
                non_hostile: true,
            },
            Self::SquallHerald => NeutralProfile {
                radius: 1.15,
                max_health: 1800.0,
                attack_damage: 58.0,
                attack_range: 3.2,
                move_speed: 3.4,
                attack_cadence: 1.3,
                xp_reward: 140.0,
                push_transfer: 0.08,
                hard_cc_immune: false,
                non_hostile: false,
            },
            Self::TempestLeviathan => NeutralProfile {
                radius: 1.45,
                max_health: 3200.0,
                attack_damage: 85.0,
                attack_range: 3.8,
                move_speed: 3.2,
                attack_cadence: 1.35,
                xp_reward: 220.0,
                push_transfer: 0.04,
                hard_cc_immune: true,
                non_hostile: false,
            },
        }
    }

    pub const fn radius(self) -> f32 {
        self.profile().radius
    }

    pub const fn max_health(self) -> f32 {
        self.profile().max_health
    }

    pub const fn xp_reward(self) -> f32 {
        self.profile().xp_reward
    }

    pub const fn is_boss(self) -> bool {
        matches!(self, Self::SquallHerald | Self::TempestLeviathan)
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::GaleWisp => "Gale Wisp",
            Self::BasaltCrag => "Basalt Crag",
            Self::ReefBrute => "Reef Brute",
            Self::BarnacleSkitterer => "Barnacle Skitterer",
            Self::IroncladHermit => "Ironclad Hermit",
            Self::SlipstreamStrider => "Slipstream Strider",
            Self::SquallHerald => "Squall Herald",
            Self::TempestLeviathan => "Tempest Leviathan",
        }
    }

    /// Bounded telemetry label suitable for OTLP attributes (`camp.kind`).
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::GaleWisp => "gale_wisp",
            Self::BasaltCrag => "basalt_crag",
            Self::ReefBrute => "reef_brute",
            Self::BarnacleSkitterer => "barnacle_skitterer",
            Self::IroncladHermit => "ironclad_hermit",
            Self::SlipstreamStrider => "slipstream_strider",
            Self::SquallHerald => "squall_herald",
            Self::TempestLeviathan => "tempest_leviathan",
        }
    }
}

impl CampBuffKind {
    pub const fn duration_s(self) -> f32 {
        match self {
            Self::GaleCrest => 120.0,
            Self::ReefMight => 120.0,
            Self::Slipstream => 90.0,
            Self::TempestBanner => 180.0,
        }
    }

    /// Whether this buff transfers to an enemy hero killer on PvP takedown.
    pub const fn transfers_on_pvp_death(self) -> bool {
        matches!(self, Self::GaleCrest | Self::ReefMight)
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::GaleCrest => "Gale Crest",
            Self::ReefMight => "Reef Might",
            Self::Slipstream => "Slipstream",
            Self::TempestBanner => "Eye of the Storm",
        }
    }

    /// Bounded telemetry label suitable for OTLP attributes (`buff.kind`).
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::GaleCrest => "gale_crest",
            Self::ReefMight => "reef_might",
            Self::Slipstream => "slipstream",
            Self::TempestBanner => "tempest_banner",
        }
    }
}

impl StatContributor for CampBuffKind {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        match self {
            Self::GaleCrest => {
                out.flat_mana_regen += 6.0;
                out.cooldown_haste += 20.0;
            }
            Self::ReefMight => {
                out.flat_attack_damage += 18.0;
                out.ability_power_mult += 0.15;
            }
            Self::Slipstream => {
                out.move_speed_mult += 0.15;
            }
            Self::TempestBanner => {
                out.flat_attack_damage += 24.0;
                out.ability_power_mult += 0.20;
                out.cooldown_haste += 15.0;
                out.move_speed_mult += 0.10;
            }
        }
    }
}

/// Telegraphed 3D boss attack pattern executed by Tempest Leviathan (and Squall Herald slam).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum BossTelegraphKind {
    /// 180-degree front claw sweep (dodge by dashing/sidestepping behind).
    ClawSweep = 0,
    /// Expanding basalt shockwave ring (dodge via vertical WindLift/jump or range).
    ShockwaveRing = 1,
    /// Radial storm-burst knockback (interacts with caldera walls & floodgate).
    StormBurst = 2,
}

impl BossTelegraphKind {
    pub const fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::ClawSweep,
            1 => Self::ShockwaveRing,
            _ => Self::StormBurst,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossTelegraph {
    pub origin: Vec3,
    pub direction: Vec3,
    pub radius: f32,
    pub kind: BossTelegraphKind,
    pub remaining: f32,
    pub duration: f32,
}

/// Live neutral jungle unit belonging to a [`CampState`].
#[derive(Clone, Debug)]
pub struct NeutralUnit {
    pub id: u32,
    pub camp: CampId,
    pub kind: NeutralKind,
    pub home: Vec3,
    pub position: Vec3,
    pub previous_position: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub max_health: f32,
    pub aggro_target: Option<HeroInstanceId>,
    pub leashing: bool,
    attack_cooldown: f32,
    attack_cadence: f32,
    replica_pose: Option<f32>,
    slow_remaining: f32,
    slow_multiplier: f32,
    cc: CcTracker,
    boss_pattern_cooldown: f32,
    boss_pattern_index: u8,
    pub telegraph: Option<BossTelegraph>,
}

impl NeutralUnit {
    pub(crate) fn spawn(
        id: u32,
        camp: CampId,
        kind: NeutralKind,
        home: Vec3,
        facing: Vec3,
    ) -> Self {
        let profile = kind.profile();
        let mut cc = CcTracker::default();
        if profile.hard_cc_immune {
            cc.grant_cc_immunity(60.0);
        }
        Self {
            id,
            camp,
            kind,
            home,
            position: home,
            previous_position: home,
            facing: facing.with_y(0.0).try_normalize().unwrap_or(Vec3::NEG_Z),
            health: profile.max_health,
            max_health: profile.max_health,
            aggro_target: None,
            leashing: false,
            attack_cooldown: 0.0,
            attack_cadence: profile.attack_cadence,
            replica_pose: None,
            slow_remaining: 0.0,
            slow_multiplier: 1.0,
            cc,
            boss_pattern_cooldown: 2.5,
            boss_pattern_index: 0,
            telegraph: None,
        }
    }

    pub(crate) fn replica(view: crate::presentation::NeutralView) -> Self {
        let mut cc = CcTracker::default();
        cc.apply_replica_mask(view.cc_mask);
        Self {
            id: view.id,
            camp: view.camp,
            kind: view.kind,
            home: view.position,
            position: view.position,
            previous_position: view.previous,
            facing: view.facing,
            health: view.health,
            max_health: view.max_health,
            aggro_target: None,
            leashing: view.leashing,
            attack_cooldown: 0.0,
            attack_cadence: view.kind.profile().attack_cadence,
            replica_pose: Some(view.attack_pose),
            slow_remaining: if view.cc_mask.slowed { 1.0 } else { 0.0 },
            slow_multiplier: if view.cc_mask.slowed { 0.5 } else { 1.0 },
            cc,
            boss_pattern_cooldown: 0.0,
            boss_pattern_index: 0,
            telegraph: view
                .boss_telegraph
                .map(|(origin, radius, kind_u8)| BossTelegraph {
                    origin,
                    direction: view.facing,
                    radius,
                    kind: BossTelegraphKind::from_u8(kind_u8),
                    remaining: 0.5,
                    duration: 1.0,
                }),
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn previous_position(&self) -> Vec3 {
        self.previous_position
    }

    pub fn radius(&self) -> f32 {
        self.kind.radius()
    }

    pub fn attack_pose(&self, seconds_before_tick: f32) -> f32 {
        if let Some(pose) = self.replica_pose {
            return pose;
        }
        if self.attack_cooldown <= 0.0 {
            return 0.0;
        }
        let elapsed = (self.attack_cadence - self.attack_cooldown - seconds_before_tick).max(0.0);
        if elapsed < ATTACK_WINDUP_S {
            let phase = elapsed / ATTACK_WINDUP_S;
            -0.45 * (1.0 - phase) + phase * phase
        } else {
            (1.0 - (elapsed - ATTACK_WINDUP_S) / 0.25).max(0.0).powi(2)
        }
    }

    fn turn(&mut self, forward: Vec3) {
        if let Some(heading) = forward.with_y(0.0).try_normalize() {
            self.facing = heading;
        }
    }
}

impl CombatBody for NeutralUnit {
    fn facing(&self) -> Vec3 {
        self.facing
    }

    fn combatant(&self) -> Combatant {
        Combatant::Neutral {
            id: self.id,
            camp: self.camp,
            kind: self.kind,
        }
    }

    fn hurtbox(&self) -> Hurtbox {
        Hurtbox::neutral(self.position, self.radius())
    }

    fn visit_hit_shapes(&self, visit: &mut dyn FnMut(crate::HitShape)) {
        crate::physics::hit_geometry::visit_neutral_hit_shapes(self.kind, visit);
    }

    fn health(&self) -> f32 {
        self.health
    }

    fn is_alive(&self) -> bool {
        self.health > 0.0
    }

    fn take_damage(&mut self, amount: f32) -> f32 {
        if !self.is_alive() || !amount.is_finite() || amount <= 0.0 {
            return 0.0;
        }
        let previous = self.health;
        self.health = (self.health - amount).max(0.0);
        if self.health <= 0.0 {
            self.cc.clear();
            self.telegraph = None;
        }
        previous - self.health
    }
}

impl HorizontalCollider for NeutralUnit {
    fn collision_footprint(&self) -> Option<CollisionFootprint> {
        self.is_alive()
            .then(|| CollisionFootprint::neutral(self.position, self.radius()))
    }
}

impl BodyPushable for NeutralUnit {
    fn push_transfer(&self) -> f32 {
        self.kind.profile().push_transfer
    }
}

impl Slowable for NeutralUnit {
    fn apply_slow(&mut self, multiplier: f32, duration: f32) -> bool {
        if !self.is_alive()
            || !duration.is_finite()
            || duration <= 0.0
            || !multiplier.is_finite()
            || multiplier >= 1.0
        {
            return false;
        }
        let multiplier = multiplier.clamp(0.05, 1.0);
        if self.slow_remaining > 0.0
            && self.slow_multiplier <= multiplier
            && self.slow_remaining >= duration - 0.1
        {
            return false;
        }
        self.slow_multiplier = self.slow_multiplier.min(multiplier);
        self.slow_remaining = self.slow_remaining.max(duration);
        true
    }

    fn is_slowed(&self) -> bool {
        self.slow_remaining > 0.0 && self.slow_multiplier < 1.0
    }

    fn slow_multiplier(&self) -> f32 {
        if self.is_slowed() {
            self.slow_multiplier
        } else {
            1.0
        }
    }
}

impl CrowdControllable for NeutralUnit {
    fn cc_mask(&self) -> CcMask {
        self.cc.mask(self.is_slowed())
    }

    fn apply_cc(&mut self, kind: CcKind, base_duration: f32) -> CcOutcome {
        if !self.is_alive() || !base_duration.is_finite() || base_duration <= 0.0 {
            return CcOutcome::IgnoredWeaker;
        }
        match kind {
            CcKind::Slow { multiplier } => {
                if self.apply_slow(multiplier, base_duration) {
                    CcOutcome::Applied {
                        effective_duration: base_duration,
                        dr_stacks: 0,
                    }
                } else {
                    CcOutcome::IgnoredWeaker
                }
            }
            CcKind::Root | CcKind::Silence | CcKind::Stun => {
                if self.kind.profile().hard_cc_immune || self.cc.is_cc_immune() {
                    return CcOutcome::BlockedByImmunity;
                }
                self.cc.apply_hard_cc(kind, base_duration)
            }
        }
    }

    fn grant_cc_immunity(&mut self, duration: f32) {
        self.cc.grant_cc_immunity(duration);
    }

    fn cleanse(&mut self, filter: CleanseFilter) -> usize {
        let mut removed = 0;
        if matches!(filter, CleanseFilter::SlowsOnly | CleanseFilter::AllCc)
            && self.slow_remaining > 0.0
        {
            self.slow_remaining = 0.0;
            self.slow_multiplier = 1.0;
            removed += 1;
        }
        if matches!(filter, CleanseFilter::HardCcOnly | CleanseFilter::AllCc) {
            removed += self.cc.cleanse_hard_cc();
        }
        removed
    }
}

/// Lifecycle state of a single neutral camp pit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CampLifecycle {
    WaitingInitial { spawn_at: f32 },
    Alive,
    Respawning { respawn_at: f32 },
}

/// Replicated minimap/lantern timer status for a neutral camp pit.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum CampTimerStatus {
    Waiting { remaining: f32 },
    Alive,
    Respawning { remaining: f32 },
}

/// Read-only view of a camp's timer status for HUD, minimap, and lantern presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CampTimerView {
    pub camp: CampId,
    pub kind: NeutralKind,
    pub position: Vec3,
    pub status: CampTimerStatus,
    pub buff: Option<CampBuffKind>,
}

/// Authoritative state of a single neutral camp or evolving boss pit.
#[derive(Clone, Debug)]
pub struct CampState {
    pub site: CampSite,
    pub lifecycle: CampLifecycle,
    pub active_kind: NeutralKind,
    pub units: Vec<NeutralUnit>,
    pub last_cleared_by: Option<Team>,
    team_damage: [f32; 2],
    last_damager_hero: Option<(HeroInstanceId, Team)>,
    scouted_empty_until: [Option<f32>; 2],
    despawned_for_evolution: bool,
}

impl CampState {
    pub fn new(site: CampSite) -> Self {
        let active_kind = site.kind;
        let spawn_at = site.initial_spawn_s;
        Self {
            site,
            lifecycle: CampLifecycle::WaitingInitial { spawn_at },
            active_kind,
            units: Vec::new(),
            last_cleared_by: None,
            team_damage: [0.0; 2],
            last_damager_hero: None,
            scouted_empty_until: [None; 2],
            despawned_for_evolution: false,
        }
    }

    pub fn current_buff(&self) -> Option<CampBuffKind> {
        if let Some(evolution) = &self.site.evolution
            && self.active_kind == evolution.evolved_kind
        {
            return Some(evolution.evolved_buff);
        }
        self.site.buff
    }

    pub fn current_respawn_s(&self) -> f32 {
        if let Some(evolution) = &self.site.evolution
            && self.active_kind == evolution.evolved_kind
        {
            return evolution.evolved_respawn_s;
        }
        self.site.respawn_s
    }

    pub fn is_boss_pit(&self) -> bool {
        self.site.evolution.is_some() || self.active_kind.is_boss()
    }

    pub fn timer_for_team(&self, now: f32, viewer_team: Option<Team>) -> CampTimerStatus {
        match self.lifecycle {
            CampLifecycle::WaitingInitial { spawn_at } => CampTimerStatus::Waiting {
                remaining: (spawn_at - now).max(0.0),
            },
            CampLifecycle::Alive => CampTimerStatus::Alive,
            CampLifecycle::Respawning { respawn_at } => {
                // Spectators and global epic boss pits always know the exact respawn timer.
                let Some(team) = viewer_team else {
                    return CampTimerStatus::Respawning {
                        remaining: (respawn_at - now).max(0.0),
                    };
                };
                if self.is_boss_pit() {
                    return CampTimerStatus::Respawning {
                        remaining: (respawn_at - now).max(0.0),
                    };
                }
                let idx = usize::from(team == Team::Gale);
                if let Some(known_until) = self.scouted_empty_until[idx]
                    && known_until > now
                {
                    CampTimerStatus::Respawning {
                        remaining: (known_until - now).max(0.0),
                    }
                } else {
                    // Unscouted empty minor camp still appears Alive until scouted (LoL/Smite semantics).
                    CampTimerStatus::Alive
                }
            }
        }
    }

    pub fn timer_view(&self, now: f32, viewer_team: Option<Team>) -> CampTimerView {
        CampTimerView {
            camp: self.site.id,
            kind: self.active_kind,
            position: Vec3::from_array(self.site.position),
            status: self.timer_for_team(now, viewer_team),
            buff: self.current_buff(),
        }
    }

    pub(crate) fn record_damage(&mut self, source: Combatant, amount: f32) {
        if amount <= 0.0 {
            return;
        }
        if let Some(team) = source.team_opt() {
            let idx = usize::from(team == Team::Gale);
            self.team_damage[idx] += amount;
            if let Combatant::Hero { id, .. } = source {
                self.last_damager_hero = Some((id, team));
                for unit in &mut self.units {
                    if unit.is_alive() && !unit.leashing {
                        unit.aggro_target = Some(id);
                    }
                }
            }
        }
    }

    fn spawn_units(&mut self, map: &Terrain, next_id: &mut u32) {
        self.units.clear();
        self.team_damage = [0.0; 2];
        self.last_damager_hero = None;
        self.scouted_empty_until = [None; 2];
        let count = self.site.count.max(1) as usize;
        let center = Vec3::from_array(self.site.position);
        let kind = self.active_kind;
        let radius = kind.radius();
        let facing = (-center).with_y(0.0).try_normalize().unwrap_or(Vec3::NEG_Z);
        let ring_radius = if count <= 1 { 0.0 } else { 1.85 };
        for slot in 0..count {
            let offset = if slot == 0 {
                Vec3::ZERO
            } else {
                let angle = std::f32::consts::TAU * ((slot - 1) as f32 / (count - 1).max(1) as f32);
                let (sin, cos) = angle.sin_cos();
                Vec3::new(cos * ring_radius, 0.0, sin * ring_radius)
            };
            let raw = center + offset;
            let grounded =
                map.ground_point(raw + Vec3::Y * 0.5, false).unwrap_or(raw) + Vec3::Y * radius;
            let id = *next_id;
            *next_id = next_id.wrapping_add(1);
            self.units
                .push(NeutralUnit::spawn(id, self.site.id, kind, grounded, facing));
        }
        self.lifecycle = CampLifecycle::Alive;
    }
}

/// Siege ram summoned by slaying the Squall Herald in Campaign, reusing Arena's [`Barge`].
#[derive(Debug)]
pub struct CampaignBarge {
    pub body: Barge,
    pub lane: usize,
    pub waypoint: usize,
    pub speed: f32,
    pub escort_radius: f32,
    pub remaining_lifetime: f32,
    pub ram_cooldown: f32,
}

impl CampaignBarge {
    pub(crate) fn replica(view: crate::presentation::CampaignBargeView) -> Self {
        let mut body = Barge::new_campaign(
            view.id,
            view.team,
            view.position,
            view.facing,
            view.max_health.max(1.0),
        );
        body.set_health(view.health);
        Self {
            body,
            lane: 0,
            waypoint: 0,
            speed: 0.0,
            escort_radius: 0.0,
            remaining_lifetime: 1.0,
            ram_cooldown: 0.0,
        }
    }

    pub(crate) fn spawn(
        id: u32,
        team: Team,
        position: Vec3,
        rules: BargeRules,
        map: &Terrain,
    ) -> Self {
        // Pick the closest lane waypoint to the herald pit or killer position.
        let mut best_lane = 0usize;
        let mut best_wp = 0usize;
        let mut best_dist = f32::INFINITY;
        for lane_idx in 0..map.lanes.len() {
            for (wp_idx, wp) in map.lane_route(lane_idx, team).enumerate() {
                let d = wp.xz().distance_squared(position.xz());
                if d < best_dist {
                    best_dist = d;
                    best_lane = lane_idx;
                    best_wp = wp_idx;
                }
            }
        }
        let route: Vec<Vec3> = map.lane_route(best_lane, team).collect();
        let spawn_point = route.get(best_wp).copied().unwrap_or(position) + Vec3::Y * BARGE_RADIUS;
        let next_wp = (best_wp + 1).min(route.len().saturating_sub(1));
        let heading = route
            .get(next_wp)
            .map(|next| (*next - spawn_point).with_y(0.0).normalize_or_zero())
            .filter(|v| v.length_squared() > 0.001)
            .unwrap_or(Vec3::NEG_Z);
        let body = Barge::new_campaign(id, team, spawn_point, heading, rules.health);
        Self {
            body,
            lane: best_lane,
            waypoint: next_wp,
            speed: rules.speed.max(3.5),
            escort_radius: rules.escort_radius.max(5.0),
            remaining_lifetime: 90.0,
            ram_cooldown: 0.0,
        }
    }
}

/// Side-effects produced by ticking [`JungleState`] to be applied by [`crate::MatchState`].
#[derive(Default)]
pub(crate) struct JungleTickOutcome {
    pub dual_bridge_override_s: Option<f32>,
    pub team_buffs: Vec<(Team, CampBuffKind, f32)>,
    pub hero_buffs: Vec<(HeroInstanceId, Team, CampBuffKind, f32)>,
    pub summon_barge: Option<(Team, Vec3, BargeRules)>,
    pub core_damage: [f32; 2],
}

/// Container holding all neutral camps, boss evolution state, and campaign summoned Storm Barge.
#[derive(Debug)]
pub(crate) struct JungleState {
    pub camps: Vec<CampState>,
    pub campaign_barge: Option<CampaignBarge>,
    next_unit_id: u32,
    next_barge_id: u32,
    pub replica_units: Option<Vec<NeutralUnit>>,
    pub replica_timers: Option<Vec<CampTimerView>>,
    pub replica_campaign_barge: Option<Option<CampaignBarge>>,
}

impl Default for JungleState {
    fn default() -> Self {
        Self {
            camps: Vec::new(),
            campaign_barge: None,
            next_unit_id: 1,
            next_barge_id: 1000,
            replica_units: None,
            replica_timers: None,
            replica_campaign_barge: None,
        }
    }
}

impl JungleState {
    pub(crate) fn from_terrain(map: &Terrain) -> Self {
        let mut camps: Vec<CampState> = map.camps.iter().cloned().map(CampState::new).collect();
        // Deterministic canonical order by CampId.
        camps.sort_by_key(|camp| camp.site.id);
        Self {
            camps,
            campaign_barge: None,
            next_unit_id: 1,
            next_barge_id: 1000,
            replica_units: None,
            replica_timers: None,
            replica_campaign_barge: None,
        }
    }

    pub(crate) fn remember_positions(&mut self) {
        for camp in &mut self.camps {
            for unit in &mut camp.units {
                unit.previous_position = unit.position;
            }
        }
    }

    pub(crate) fn units(&self) -> Vec<&NeutralUnit> {
        if let Some(replica) = &self.replica_units {
            return replica.iter().filter(|unit| unit.is_alive()).collect();
        }
        self.camps
            .iter()
            .flat_map(|camp| camp.units.iter())
            .filter(|unit| unit.is_alive())
            .collect()
    }

    pub(crate) fn unit_mut(&mut self, id: u32) -> Option<&mut NeutralUnit> {
        for camp in &mut self.camps {
            if let Some(unit) = camp.units.iter_mut().find(|unit| unit.id == id) {
                return Some(unit);
            }
        }
        None
    }

    pub(crate) fn find_unit(&self, id: u32) -> Option<&NeutralUnit> {
        if let Some(replica) = &self.replica_units {
            return replica.iter().find(|unit| unit.id == id);
        }
        self.camps
            .iter()
            .flat_map(|camp| camp.units.iter())
            .find(|unit| unit.id == id)
    }

    pub(crate) fn camp_mut(&mut self, id: CampId) -> Option<&mut CampState> {
        self.camps.iter_mut().find(|camp| camp.site.id == id)
    }

    pub(crate) fn timers_for_team(
        &self,
        now: f32,
        viewer_team: Option<Team>,
    ) -> Vec<CampTimerView> {
        if let Some(replica) = &self.replica_timers {
            return replica.clone();
        }
        self.camps
            .iter()
            .map(|camp| camp.timer_view(now, viewer_team))
            .collect()
    }

    pub(crate) fn record_damage_from_events(&mut self, events: &[SimEvent]) {
        for event in events {
            if let SimEvent::Damage(damage) = *event
                && let Combatant::Neutral { camp, .. } = damage.target
                && let Some(state) = self.camp_mut(camp)
            {
                state.record_damage(damage.source, damage.amount);
            }
        }
    }

    /// Force spawn a camp immediately (useful for tests & scripted drills).
    pub(crate) fn force_spawn_camp(&mut self, camp_id: CampId, map: &Terrain) -> bool {
        let Some(camp) = self.camps.iter_mut().find(|camp| camp.site.id == camp_id) else {
            return false;
        };
        camp.spawn_units(map, &mut self.next_unit_id);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn advance(
        &mut self,
        now: f32,
        dt: f32,
        map: &Terrain,
        bridge_open: bool,
        heroes: &mut SeatMap<&mut HeroState>,
        towers: &mut [Tower],
        walls: &[crate::PushableWall],
        events: &mut Vec<SimEvent>,
    ) -> JungleTickOutcome {
        let mut outcome = JungleTickOutcome::default();

        // Update team pit scouting for every camp (determines minimap respawn timer visibility).
        for camp in &mut self.camps {
            let pit_pos = Vec3::from_array(camp.site.position) + Vec3::Y * 0.5;
            for team in [Team::Tide, Team::Gale] {
                let idx = usize::from(team == Team::Gale);
                let scouted = heroes.values().any(|hero| {
                    hero.team == team
                        && hero.is_alive()
                        && hero.position.distance_squared(pit_pos)
                            <= CAMP_SCOUT_RANGE * CAMP_SCOUT_RANGE
                        && map
                            .sphere_cast(hero.position.to_array(), pit_pos.to_array(), 0.05)
                            .is_none()
                        && walls
                            .iter()
                            .all(|wall| wall.sphere_cast(hero.position, pit_pos, 0.05).is_none())
                });
                if scouted {
                    match camp.lifecycle {
                        CampLifecycle::Respawning { respawn_at } => {
                            camp.scouted_empty_until[idx] = Some(respawn_at);
                        }
                        CampLifecycle::Alive => {
                            camp.scouted_empty_until[idx] = None;
                        }
                        CampLifecycle::WaitingInitial { .. } => {}
                    }
                }
            }
        }

        // Advance each camp's lifecycle, evolution, unit AI, attacks, and clear checks.
        for camp in &mut self.camps {
            // Check Tempest Eye boss evolution (Squall Herald -> Tempest Leviathan).
            if let Some(evolution) = camp.site.evolution.clone() {
                // Despawn unengaged Squall Herald cleanly at 11:45 (15s before evolution),
                // or force transition at 12:00 (evolve_at_s).
                let despawn_at = evolution.evolve_at_s - PRE_EVOLUTION_DESPAWN_MARGIN_S;
                if camp.active_kind != evolution.evolved_kind {
                    if now >= evolution.evolve_at_s {
                        camp.active_kind = evolution.evolved_kind;
                        camp.units.clear();
                        camp.despawned_for_evolution = false;
                        camp.spawn_units(map, &mut self.next_unit_id);
                    } else if now >= despawn_at
                        && !camp.despawned_for_evolution
                        && camp.lifecycle == CampLifecycle::Alive
                        && camp.units.iter().all(|unit| unit.aggro_target.is_none())
                    {
                        camp.units.clear();
                        camp.despawned_for_evolution = true;
                        camp.lifecycle = CampLifecycle::Respawning {
                            respawn_at: evolution.evolve_at_s,
                        };
                    }
                }
            }

            // Spawn / Respawn transitions.
            match camp.lifecycle {
                CampLifecycle::WaitingInitial { spawn_at } if now >= spawn_at => {
                    if let Some(evolution) = &camp.site.evolution
                        && now >= evolution.evolve_at_s
                    {
                        camp.active_kind = evolution.evolved_kind;
                    }
                    camp.spawn_units(map, &mut self.next_unit_id);
                }
                CampLifecycle::Respawning { respawn_at } if now >= respawn_at => {
                    if let Some(evolution) = &camp.site.evolution
                        && now >= evolution.evolve_at_s
                    {
                        camp.active_kind = evolution.evolved_kind;
                    }
                    camp.spawn_units(map, &mut self.next_unit_id);
                }
                _ => {}
            }

            if camp.lifecycle != CampLifecycle::Alive {
                continue;
            }

            // Check if all units in this camp have been slain.
            let any_alive = camp.units.iter().any(CombatBody::is_alive);
            if !any_alive {
                let respawn_s = camp.current_respawn_s();
                let mut respawn_at = now + respawn_s;
                if let Some(evolution) = &camp.site.evolution
                    && camp.active_kind != evolution.evolved_kind
                    && respawn_at >= evolution.evolve_at_s - PRE_EVOLUTION_DESPAWN_MARGIN_S
                {
                    respawn_at = evolution.evolve_at_s;
                }
                camp.lifecycle = CampLifecycle::Respawning { respawn_at };
                camp.units.clear();

                if let Some((killer_hero, killer_team)) = camp.last_damager_hero {
                    let killer_idx = usize::from(killer_team == Team::Gale);
                    let other_idx = 1 - killer_idx;
                    let killer_dmg = camp.team_damage[killer_idx];
                    let other_dmg = camp.team_damage[other_idx];
                    let total_dmg = killer_dmg + other_dmg;
                    let stolen = other_dmg > 0.0
                        && (other_dmg > killer_dmg
                            || (total_dmg > 0.0 && killer_dmg / total_dmg < 0.35));

                    camp.last_cleared_by = Some(killer_team);
                    camp.scouted_empty_until[killer_idx] = Some(respawn_at);
                    if camp.is_boss_pit() {
                        camp.scouted_empty_until[other_idx] = Some(respawn_at);
                    }

                    let cleared_kind = camp.active_kind;
                    events.push(SimEvent::CampCleared {
                        camp: camp.site.id,
                        kind: cleared_kind,
                        killer_team,
                        killer_hero,
                        stolen,
                        respawn_at,
                        position: Vec3::from_array(camp.site.position),
                    });

                    // Grant buff rewards.
                    if let Some(evolution) = &camp.site.evolution {
                        if cleared_kind == evolution.evolved_kind {
                            // Tempest Leviathan: team-wide TempestBanner + 45s dual Storm Bridges!
                            outcome.team_buffs.push((
                                killer_team,
                                evolution.evolved_buff,
                                evolution.evolved_buff.duration_s(),
                            ));
                            outcome.dual_bridge_override_s = Some(evolution.open_all_bridges_s);
                        } else if let Some(barge_rules) = evolution.early_barge_rules {
                            // Squall Herald: summon Storm Barge siege ram!
                            outcome.summon_barge = Some((
                                killer_team,
                                Vec3::from_array(camp.site.position),
                                barge_rules,
                            ));
                        }
                    } else if let Some(buff) = camp.current_buff() {
                        outcome.hero_buffs.push((
                            killer_hero,
                            killer_team,
                            buff,
                            buff.duration_s(),
                        ));
                    }
                }
                continue;
            }

            // Step each living neutral unit.
            let leash_radius = camp.site.leash_radius;
            for unit in &mut camp.units {
                if !unit.is_alive() {
                    continue;
                }
                tick_neutral_unit(
                    unit,
                    dt,
                    leash_radius,
                    map,
                    bridge_open,
                    heroes,
                    towers,
                    walls,
                    events,
                );
            }
            camp.units.retain(CombatBody::is_alive);
        }

        // Advance active Campaign Storm Barge (if summoned from Squall Herald).
        if let Some(mut barge) = self.campaign_barge.take() {
            barge.remaining_lifetime -= dt;
            if barge.body.is_alive() && barge.remaining_lifetime > 0.0 {
                let keep = step_campaign_barge(
                    &mut barge,
                    dt,
                    map,
                    heroes,
                    towers,
                    events,
                    &mut outcome.core_damage,
                );
                if keep {
                    self.campaign_barge = Some(barge);
                }
            }
        }

        outcome
    }

    pub(crate) fn spawn_campaign_barge(
        &mut self,
        team: Team,
        position: Vec3,
        rules: BargeRules,
        map: &Terrain,
    ) {
        let id = self.next_barge_id;
        self.next_barge_id = self.next_barge_id.wrapping_add(1);
        self.campaign_barge = Some(CampaignBarge::spawn(id, team, position, rules, map));
    }
}

#[allow(clippy::too_many_arguments)]
fn tick_neutral_unit(
    unit: &mut NeutralUnit,
    dt: f32,
    leash_radius: f32,
    map: &Terrain,
    bridge_open: bool,
    heroes: &mut SeatMap<&mut HeroState>,
    towers: &[Tower],
    walls: &[crate::PushableWall],
    events: &mut Vec<SimEvent>,
) {
    let profile = unit.kind.profile();

    // Tick slows & CC timers.
    if unit.slow_remaining > 0.0 {
        unit.slow_remaining = (unit.slow_remaining - dt).max(0.0);
        if unit.slow_remaining <= 0.0 {
            unit.slow_multiplier = 1.0;
        }
    }
    unit.cc.tick(dt);
    if profile.hard_cc_immune {
        // Keep Tempest Leviathan permanently hard-CC immune.
        unit.cc.grant_cc_immunity(60.0);
    }
    unit.attack_cooldown = (unit.attack_cooldown - dt).max(0.0);
    unit.boss_pattern_cooldown = (unit.boss_pattern_cooldown - dt).max(0.0);

    let cc_mask = unit.cc_mask();

    // Resolve active boss telegraph if ticking down.
    if let Some(mut telegraph) = unit.telegraph {
        telegraph.remaining -= dt;
        if telegraph.remaining <= 0.0 {
            unit.telegraph = None;
            if !cc_mask.blocks_attacks() {
                resolve_boss_telegraph(
                    unit,
                    telegraph,
                    map,
                    bridge_open,
                    heroes,
                    towers,
                    walls,
                    events,
                );
            }
        } else {
            unit.telegraph = Some(telegraph);
        }
    }

    // Check leash condition.
    let dist_from_home = unit.position.xz().distance(unit.home.xz());
    if dist_from_home > leash_radius {
        unit.leashing = true;
        unit.aggro_target = None;
        unit.telegraph = None;
    }

    if unit.leashing {
        // Regenerate rapidly while returning home.
        unit.health =
            (unit.health + unit.max_health * LEASH_REGEN_FRACTION_PER_S * dt).min(unit.max_health);
        let to_home = (unit.home - unit.position).with_y(0.0);
        let dist = to_home.length();
        if dist <= LEASH_HOME_TOLERANCE {
            unit.position = unit.home;
            if (unit.health - unit.max_health).abs() <= 0.5 {
                unit.health = unit.max_health;
                unit.leashing = false;
            }
        } else if !cc_mask.blocks_movement() {
            let speed = profile.move_speed * LEASH_RETURN_SPEED_MULT * unit.slow_multiplier();
            let step = to_home.normalize_or_zero() * (speed * dt).min(dist);
            let next = map.move_minion(unit.position, step, false);
            unit.position = Vec3::new(
                next.x,
                map.ground_point(next + Vec3::Y * 0.5, false)
                    .map_or(unit.home.y, |g| g.y + unit.radius()),
                next.z,
            );
            unit.turn(step);
        }
        return;
    }

    // Validate current aggro target.
    let target_pos = unit.aggro_target.and_then(|id| {
        let hero = heroes.get(id)?;
        let target_dist = hero.position.xz().distance(unit.home.xz());
        (hero.is_alive() && target_dist <= leash_radius + AGGRO_DROP_BUFFER)
            .then_some(hero.position)
    });
    if unit.aggro_target.is_some() && target_pos.is_none() {
        unit.aggro_target = None;
        unit.leashing = true;
        unit.telegraph = None;
        return;
    }
    let Some(target_id) = unit.aggro_target else {
        // Idle at home: gently regenerate if damaged without aggro.
        if unit.health < unit.max_health {
            unit.health = (unit.health + unit.max_health * 0.1 * dt).min(unit.max_health);
        }
        return;
    };
    let target_pos = target_pos.expect("validated target position");

    // Non-hostile Slipstream Strider flees away from attacker inside its leash ring.
    if profile.non_hostile {
        if !cc_mask.blocks_movement() {
            let away = (unit.position - target_pos)
                .with_y(0.0)
                .try_normalize()
                .unwrap_or(Vec3::X);
            let desired = unit.position + away * (profile.move_speed * unit.slow_multiplier() * dt);
            let clamped = if desired.xz().distance(unit.home.xz()) > leash_radius * 0.85 {
                // Orbit tangentially along leash boundary.
                let radial = (unit.position - unit.home).with_y(0.0).normalize_or_zero();
                let tangent = Vec3::new(-radial.z, 0.0, radial.x);
                unit.position + tangent * (profile.move_speed * unit.slow_multiplier() * dt)
            } else {
                desired
            };
            let step = (clamped - unit.position).with_y(0.0);
            let next = map.move_minion(unit.position, step, false);
            unit.position = Vec3::new(
                next.x,
                map.ground_point(next + Vec3::Y * 0.5, false)
                    .map_or(unit.home.y, |g| g.y + unit.radius()),
                next.z,
            );
            unit.turn(step);
        }
        return;
    }

    let delta = (target_pos - unit.position).with_y(0.0);
    let dist = delta.length();
    unit.turn(delta);

    // Boss telegraphed 3D patterns (Tempest Leviathan cycles ClawSweep -> ShockwaveRing -> StormBurst;
    // Squall Herald uses ClawSweep periodically).
    if unit.kind.is_boss()
        && unit.telegraph.is_none()
        && unit.boss_pattern_cooldown <= 0.0
        && !cc_mask.blocks_attacks()
        && dist <= profile.attack_range + 4.5
    {
        let pattern = if unit.kind == NeutralKind::TempestLeviathan {
            let kind = BossTelegraphKind::from_u8(unit.boss_pattern_index % 3);
            unit.boss_pattern_index = unit.boss_pattern_index.wrapping_add(1);
            kind
        } else {
            BossTelegraphKind::ClawSweep
        };
        let (duration, radius) = match pattern {
            BossTelegraphKind::ClawSweep => (1.0, profile.attack_range + 2.2),
            BossTelegraphKind::ShockwaveRing => (1.1, 8.5),
            BossTelegraphKind::StormBurst => (0.9, 6.5),
        };
        unit.telegraph = Some(BossTelegraph {
            origin: unit.position,
            direction: unit.facing,
            radius,
            kind: pattern,
            remaining: duration,
            duration,
        });
        unit.boss_pattern_cooldown = BOSS_PATTERN_INTERVAL_S;
        return;
    }

    // Move toward target if outside attack range.
    if dist > profile.attack_range {
        if !cc_mask.blocks_movement() {
            let speed = profile.move_speed * unit.slow_multiplier();
            let step =
                delta.normalize_or_zero() * (speed * dt).min(dist - profile.attack_range * 0.9);
            let candidate = unit.position + step;
            if candidate.xz().distance(unit.home.xz()) > leash_radius {
                unit.leashing = true;
                unit.aggro_target = None;
                return;
            }
            let next = map.move_minion(unit.position, step, false);
            unit.position = Vec3::new(
                next.x,
                map.ground_point(next + Vec3::Y * 0.5, false)
                    .map_or(unit.home.y, |g| g.y + unit.radius()),
                next.z,
            );
        }
        return;
    }

    // Basic strike against aggro target.
    if unit.attack_cooldown <= 0.0 && !cc_mask.blocks_attacks() {
        unit.attack_cooldown = unit.attack_cadence;
        let source = unit.combatant();
        events.push(SimEvent::AttackStarted {
            source,
            position: unit.position,
        });
        if let Some(hero) = heroes.get_mut(target_id)
            && hero.is_alive()
        {
            hero.receive_hit(source, profile.attack_damage, events);
            events.push(AttackResolution::event(
                source,
                AttackOutcome::Hit,
                hero.position,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_boss_telegraph(
    unit: &NeutralUnit,
    telegraph: BossTelegraph,
    map: &Terrain,
    bridge_open: bool,
    heroes: &mut SeatMap<&mut HeroState>,
    towers: &[Tower],
    walls: &[crate::PushableWall],
    events: &mut Vec<SimEvent>,
) {
    let source = unit.combatant();
    let base_damage = unit.kind.profile().attack_damage;
    let fixed = towers.iter().filter_map(Tower::collision_footprint).chain(
        walls
            .iter()
            .filter_map(HorizontalCollider::collision_footprint),
    );
    let hero_slots = heroes.as_mut_slice();
    for idx in 0..SEAT_COUNT {
        let (before, tail) = hero_slots.split_at_mut(idx);
        let (slot, after) = tail.split_first_mut().expect("active seat");
        let Some(hero) = slot.as_deref_mut() else {
            continue;
        };
        if !hero.is_alive() {
            continue;
        }
        let delta = hero.position - telegraph.origin;
        let horiz = delta.with_y(0.0);
        let dist = horiz.length();
        match telegraph.kind {
            BossTelegraphKind::ClawSweep => {
                // 180-degree front cone.
                let in_front =
                    dist <= 0.5 || horiz.normalize_or_zero().dot(telegraph.direction) >= 0.0;
                if dist <= telegraph.radius && delta.y.abs() <= 2.5 && in_front {
                    hero.receive_hit(source, base_damage * 1.35, events);
                    events.push(AttackResolution::event(
                        source,
                        AttackOutcome::Hit,
                        hero.position,
                    ));
                }
            }
            BossTelegraphKind::ShockwaveRing => {
                // Ring 2.5m..radius; heroes jumping / airborne on WindLift above 1.2m clear it!
                if (2.5..=telegraph.radius).contains(&dist) && delta.y.abs() <= 1.2 {
                    hero.receive_hit(source, base_damage * 1.2, events);
                    hero.apply_cc_with_events(
                        source,
                        CcKind::Slow { multiplier: 0.55 },
                        1.2,
                        events,
                    );
                    events.push(AttackResolution::event(
                        source,
                        AttackOutcome::Hit,
                        hero.position,
                    ));
                }
            }
            BossTelegraphKind::StormBurst => {
                // Radial knockback burst interacting with caldera walls.
                if dist <= telegraph.radius && delta.y.abs() <= 2.5 {
                    let knock = horiz.try_normalize().unwrap_or(telegraph.direction) * 4.0;
                    let blockers = before
                        .iter()
                        .flatten()
                        .chain(after.iter().flatten())
                        .filter_map(|other| other.collision_footprint())
                        .chain(fixed.clone());
                    hero.position = map.move_with_bodies(
                        CollisionFootprint::hero(hero.definition.id, hero.position, hero.facing),
                        knock,
                        false,
                        bridge_open,
                        GroundedBody::Hero,
                        BodyInteraction::Block,
                        blockers,
                    );
                    hero.receive_hit(source, base_damage * 0.9, events);
                    events.push(AttackResolution::event(
                        source,
                        AttackOutcome::Hit,
                        hero.position,
                    ));
                }
            }
        }
    }
}

fn step_campaign_barge(
    barge: &mut CampaignBarge,
    dt: f32,
    map: &Terrain,
    heroes: &SeatMap<&mut HeroState>,
    towers: &mut [Tower],
    events: &mut Vec<SimEvent>,
    core_damage: &mut [f32; 2],
) -> bool {
    let route: Vec<Vec3> = map.lane_route(barge.lane, barge.body.team).collect();
    if route.is_empty() {
        return false;
    }
    let escorted = heroes.values().any(|hero| {
        hero.team == barge.body.team
            && hero.is_alive()
            && hero.position.distance_squared(barge.body.position)
                <= barge.escort_radius * barge.escort_radius
    });
    let speed = if escorted {
        barge.speed * 1.2
    } else {
        barge.speed
    };

    barge.ram_cooldown = (barge.ram_cooldown - dt).max(0.0);

    // Check enemy tower collision: ram on cooldown for heavy siege damage,
    // emitting recoil Damage/Death cleanly instead of double-ramming on consecutive ticks.
    for tower in towers.iter_mut() {
        if tower.is_alive()
            && tower.is_foe_of(barge.body.team)
            && tower.position.xz().distance(barge.body.position.xz())
                <= BARGE_RADIUS + crate::TOWER_RADIUS + 1.5
        {
            if barge.ram_cooldown <= 0.0 {
                let source = barge.body.combatant();
                let tower_combatant = tower.combatant();
                tower.receive_hit(source, 150.0, events);
                let recoil = barge.body.max_health * 0.55;
                barge.body.receive_hit(tower_combatant, recoil, events);
                barge.ram_cooldown = BARGE_RAM_COOLDOWN_S;
            }
            return barge.body.is_alive();
        }
    }

    // Advance along lane route toward enemy core.
    let target = route[barge.waypoint.min(route.len() - 1)] + Vec3::Y * BARGE_RADIUS;
    let delta = target - barge.body.position;
    let dist = delta.length();
    if dist <= speed * dt + 0.5 {
        barge.body.position = target;
        if barge.waypoint + 1 < route.len() {
            barge.waypoint += 1;
        } else {
            // Reached enemy core: slam core and expend barge.
            let enemy_idx = usize::from(barge.body.team.opponent() == Team::Gale);
            core_damage[enemy_idx] += 350.0;
            return false;
        }
    } else if let Some(dir) = delta.try_normalize() {
        barge.body.position += dir * (speed * dt);
        barge.body.set_facing(dir);
    }
    true
}

/// Returns the damage multiplier for a minion standing near a `TempestBanner`-empowered allied hero.
pub(crate) fn tempest_banner_minion_multiplier<'a>(
    minion_team: Team,
    minion_pos: Vec3,
    heroes: impl IntoIterator<Item = &'a HeroState>,
) -> f32 {
    let range_sq = TEMPEST_BANNER_MINION_AURA_RANGE * TEMPEST_BANNER_MINION_AURA_RANGE;
    let empowered = heroes.into_iter().any(|hero| {
        hero.team == minion_team
            && hero.is_alive()
            && hero.has_camp_buff(CampBuffKind::TempestBanner)
            && hero.position.distance_squared(minion_pos) <= range_sq
    });
    if empowered {
        TEMPEST_BANNER_MINION_DAMAGE_MULT
    } else {
        1.0
    }
}

/// Transfer transferable camp buffs (`GaleCrest`, `ReefMight`) when a hero dies to an enemy hero.
pub(crate) fn transfer_camp_buffs_on_pvp_kill(
    victim: &mut HeroState,
    killer_id: HeroInstanceId,
    killer_team: Team,
) -> Vec<(CampBuffKind, f32)> {
    let mut transferred = Vec::new();
    let mut kept = Vec::with_capacity(victim.statuses.len());
    for status in victim.statuses.drain(..) {
        match status {
            crate::StatusEffect::CampBuff { kind, remaining } if remaining > 0.0 => {
                if kind.transfers_on_pvp_death() && killer_team != victim.team {
                    transferred.push((kind, remaining.max(BUFF_TRANSFER_MIN_DURATION_S)));
                }
                // All camp buffs clear from the dead victim.
                let _ = killer_id;
            }
            other => kept.push(other),
        }
    }
    victim.statuses = kept;
    transferred
}

/// Helper used by `Combatant::allegiance` tests.
pub const fn neutral_allegiance() -> Allegiance {
    Allegiance::Neutral
}
