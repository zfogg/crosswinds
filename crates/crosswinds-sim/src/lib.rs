//! Deterministic, window-free gameplay model. The client and future server both consume this crate.

use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{
    ops::Deref,
    sync::{Arc, LazyLock},
};

mod aim;
mod anchor;
mod bot;
mod brann;
pub use brann::Shockwave;
#[cfg(test)]
mod campaign;
mod casting;
use casting::AbilityAction;
pub use casting::CastView;
pub mod bodies;
mod collision;
mod combat_body;
mod commands;
mod decks;
mod hit_geometry;
mod locomotion;
pub use locomotion::{
    BodyPushable, BodyUnpushable, CollisionFootprint, HorizontalCollider, PushableWall,
};
mod objectives;
mod practice;
pub use combat_body::{
    AttackOutcome, AttackResolution, CombatBody, Combatant, Damage, Death, Hurtbox,
};
pub use commands::MatchCommand;
pub use decks::Deck;
pub use hit_geometry::{
    HeroSilhouette, HitShape, MINION_MODEL_LIFT, hit_shape_rotation, visit_hit_shapes,
};
mod minions;
pub mod modes;
use modes::arena::{
    ArenaScore, ArenaScoreEvent, ArenaTickets, ArenaTuning, BARGE_RADIUS, BargeObjective,
    BargeStatus,
};
mod navigation;
pub use navigation::Navigator;
pub mod presentation;
mod progression;
mod projectiles;
mod team_roles;
mod terrain;
mod towers;
mod vitals;
mod zones;
pub use aim::{AimContact, PlacementPreview, TargetKind, TargetVitals};
pub use anchor::{AnchorSite, AnchorState};
use minions::Waves;
pub use minions::{CORE_RADIUS, MINION_RADIUS, Minion, MinionKind};
pub use objectives::{ObjectiveEvent, ObjectiveKind};
pub use practice::PracticeDrill;
pub use projectiles::BOLT_RADIUS as PROJECTILE_RADIUS;
use projectiles::{BOLT_RADIUS, Bolt, BoltEffect, unit_hit_fraction};
pub use projectiles::{ProjectileFrame, ProjectileImpact};
pub use team_roles::{CAMPAIGN_TEAM_SIZE, TeamRole};
pub use terrain::{BridgeContact, HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT, Terrain, TerrainBox};
use towers::core_protected;
pub use towers::{TOWER_RADIUS, Tower, TowerLine};
pub use zones::{PlacedZone, ZoneKind};

pub const HERO_RESPAWN_SECONDS: f32 = 2.5;
pub const CORE_MAX_HEALTH: f32 = 1000.0;
pub const MATCH_TICK_HZ: u32 = 60;
pub const MATCH_TICK_SECONDS: f32 = 1.0 / MATCH_TICK_HZ as f32;

#[cfg(test)]
fn test_arena() -> &'static Terrain {
    static ARENA: LazyLock<Terrain> =
        LazyLock::new(|| Terrain::from_ron(include_str!("../testdata/combat_arena.ron")).unwrap());
    &ARENA
}
const BASIC_ATTACK_RECOVERY_SECONDS: f32 = 0.37;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum HeroId {
    Brann,
    Sable,
    Ione,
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
}

impl AbilityId {
    pub fn uses_ground_target(self) -> bool {
        matches!(
            self,
            Self::IoneArcingOrb | Self::IoneGroundSlow | Self::IoneStormZone
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Team {
    Tide,
    Gale,
}

impl Team {
    pub fn opponent(self) -> Self {
        match self {
            Self::Tide => Self::Gale,
            Self::Gale => Self::Tide,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StatusEffect {
    Slowed { multiplier: f32, remaining: f32 },
    Shield { amount: f32, remaining: f32 },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum MatchOutcome {
    InProgress,
    TideVictory,
    GaleVictory,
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
pub struct HeroState {
    pub instance: HeroInstanceId,
    pub definition: HeroDefinition,
    pub team: Team,
    pub position: Vec3,
    previous_position: Vec3,
    spawn: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub mana: f32,
    pub stats: HeroStats,
    recent_attackers: [Option<f32>; CAMPAIGN_TEAM_SIZE * 2],
    pub level: u32,
    pub xp: f32,
    pub skill_points: u32,
    pub attack_cooldown: f32,
    ability_states: Vec<AbilityState>,
    pub statuses: Vec<StatusEffect>,
    respawn_at: Option<f32>,
    aim_direction: Vec3,
    aim_position: Option<Vec3>,
    pending_attack: Option<AttackWindup>,
    ability_action: Option<AbilityAction>,
    replica_cast: Option<CastView>,
    cover_ride: Option<modes::arena::cover::CoverRide>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimEvent {
    Death(Death),
    HeroRespawned(Team),
    Damage(Damage),
    ProjectileImpact(ProjectileImpact),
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
}

#[derive(Clone, Copy, Debug)]
pub struct BasicWindupView {
    pub direction: Vec3,
    pub progress: f32,
}

#[derive(Clone, Debug)]
enum MatchTerrain {
    Static(&'static Terrain),
    Arena(Arc<Terrain>),
}

impl Deref for MatchTerrain {
    type Target = Terrain;

    fn deref(&self) -> &Terrain {
        match self {
            Self::Static(map) => map,
            Self::Arena(map) => map,
        }
    }
}

#[derive(Debug)]
pub struct MatchState {
    map: MatchTerrain,
    pub time: f32,
    pub hero: HeroState,
    pub enemy: HeroState,
    other_heroes: Vec<HeroState>,
    campaign_bots: Vec<(HeroInstanceId, bot::Bot)>,
    pub anchor: AnchorState,
    pub events: Vec<SimEvent>,
    pub combat_relationships: bodies::CombatRelationships,
    recent_actions: Vec<(HeroInstanceId, MatchCommand)>,
    pub tide_core: f32,
    pub gale_core: f32,
    replica_core_protection: Option<[bool; 2]>,
    pub outcome: MatchOutcome,
    arena: Option<ArenaScore>,
    barge: Option<BargeObjective>,
    replica_arena: Option<(ArenaTickets, Option<BargeStatus>)>,
    objective_log: objectives::ObjectiveLog,
    zones: Vec<PlacedZone>,
    shockwaves: Vec<Shockwave>,
    bolts: Vec<Bolt>,
    replica_projectiles: Vec<ProjectileFrame>,
    next_effect_id: u32,
    bot: bot::Bot,
    waves: Waves,
    towers: Vec<Tower>,
    pushable_walls: Vec<PushableWall>,
}

#[derive(Clone, Debug)]
struct AttackWindup {
    duration: f32,
    remaining: f32,
    direction: Vec3,
    point: Option<Vec3>,
}

impl AttackWindup {
    fn begin(actor: &mut HeroState) -> bool {
        if actor.attack_cooldown > 0.0
            || actor.health <= 0.0
            || actor.pending_attack.is_some()
            || actor.ability_action.is_some()
        {
            return false;
        }
        let duration = actor.definition.attack_windup;
        actor.pending_attack = Some(Self {
            duration,
            remaining: duration,
            direction: actor.aim_direction,
            point: actor.aim_position,
        });
        actor.attack_cooldown = duration + BASIC_ATTACK_RECOVERY_SECONDS;
        true
    }

    fn advance(pending: &mut Option<Self>, dt: f32) -> Option<Self> {
        let attack = pending.as_mut()?;
        attack.remaining -= dt;
        if attack.remaining > 0.0 {
            return None;
        }
        pending.take()
    }
}

#[derive(Clone, Copy)]
enum BasicTarget {
    Hero(HeroInstanceId),
    Minion(usize),
    Tower(usize),
    Barge,
    Core,
}

impl HeroDefinition {
    pub fn roster() -> &'static [Self] {
        static ROSTER: LazyLock<Vec<HeroDefinition>> = LazyLock::new(|| {
            ron::from_str(include_str!("../../../assets/heroes/roster.ron"))
                .expect("assets/heroes/roster.ron must contain valid hero definitions")
        });
        &ROSTER
    }

    fn for_id(id: HeroId) -> Self {
        Self::roster()
            .iter()
            .find(|hero| hero.id == id)
            .unwrap_or_else(|| panic!("assets/heroes/roster.ron is missing {id:?}"))
            .clone()
    }
}

impl MatchState {
    pub fn new(hero: HeroId) -> Self {
        Self::on_map(hero, Terrain::gale_reach())
    }

    pub fn on_map(hero: HeroId, map: &'static Terrain) -> Self {
        Self::on_match_terrain(hero, MatchTerrain::Static(map))
    }

    fn on_match_terrain(hero: HeroId, terrain: MatchTerrain) -> Self {
        let map = &*terrain;
        Self {
            map: terrain.clone(),
            time: 0.0,
            hero: HeroState::at_spawn(TeamRole::Top.hero(Team::Tide), hero, Team::Tide, map),
            enemy: HeroState::at_spawn(
                TeamRole::Top.hero(Team::Gale),
                HeroId::Sable,
                Team::Gale,
                map,
            ),
            other_heroes: Vec::new(),
            campaign_bots: Vec::new(),
            anchor: AnchorState::Ready,
            events: Vec::new(),
            combat_relationships: bodies::CombatRelationships::default(),
            recent_actions: Vec::new(),
            tide_core: CORE_MAX_HEALTH,
            gale_core: CORE_MAX_HEALTH,
            replica_core_protection: None,
            outcome: MatchOutcome::InProgress,
            arena: None,
            barge: None,
            replica_arena: None,
            zones: Vec::new(),
            shockwaves: Vec::new(),
            bolts: Vec::new(),
            replica_projectiles: Vec::new(),
            next_effect_id: 1,
            objective_log: objectives::ObjectiveLog::default(),
            bot: bot::Bot::default(),
            waves: Waves::default(),
            pushable_walls: Vec::new(),
            towers: map
                .towers
                .iter()
                .enumerate()
                .map(|(id, site)| {
                    let mut tower = Tower::new(site, id as u32);
                    tower.spawn_guard = map.arena_site().is_some();
                    tower
                })
                .collect(),
        }
    }

    pub fn campaign(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
    ) -> Self {
        Self::team_match_on_map(tide, gale, MatchTerrain::Static(Terrain::gale_reach()))
    }

    pub fn arena_on_map(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        map: &'static Terrain,
        tuning: ArenaTuning,
    ) -> Self {
        Self::arena_on_map_with_seed(tide, gale, map, tuning, modes::arena::cover::round_seed())
    }

    pub fn arena_on_map_with_seed(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        map: &'static Terrain,
        tuning: ArenaTuning,
        seed: u64,
    ) -> Self {
        let terrain = if map.arena_site().is_some_and(|site| site.moving_cover) {
            MatchTerrain::Arena(Arc::new(map.with_moving_cover(seed)))
        } else {
            MatchTerrain::Static(map)
        };
        let mut state = Self::team_match_on_map(tide, gale, terrain);
        state.arena = Some(ArenaScore::new(tuning));
        if let Some(site) = map.arena_site() {
            state.barge = site.barge.map(BargeObjective::new);
            for hero in [&mut state.hero, &mut state.enemy]
                .into_iter()
                .chain(&mut state.other_heroes)
            {
                hero.level = site.starting_level;
                hero.skill_points = site.starting_skill_points;
            }
        }
        state
    }

    pub fn arena(tide: [HeroId; CAMPAIGN_TEAM_SIZE], gale: [HeroId; CAMPAIGN_TEAM_SIZE]) -> Self {
        let map = Terrain::the_bellring();
        Self::arena_on_map(
            tide,
            gale,
            map,
            map.arena_site().expect("Arena tuning").tickets,
        )
    }

    pub fn arena_practice(hero: HeroId) -> Self {
        Self::arena_practice_with_seed(hero, modes::arena::cover::round_seed())
    }

    pub fn arena_practice_with_seed(hero: HeroId, seed: u64) -> Self {
        use HeroId::{Brann, Ione, Sable};
        let map = Terrain::the_bellring();
        let mut game = Self::arena_on_map_with_seed(
            [hero, Ione, Sable, Brann, Ione],
            [Brann, Sable, Ione, Sable, Brann],
            map,
            map.arena_site().expect("Arena tuning").tickets,
            seed,
        );
        for role in TeamRole::ALL {
            game.give_control_to_bot(role.hero(Team::Gale));
            if role != TeamRole::Top {
                game.give_control_to_bot(role.hero(Team::Tide));
            }
        }
        game
    }

    pub fn terrain(&self) -> &Terrain {
        &self.map
    }

    pub fn arena_cover_seed(&self) -> Option<u64> {
        self.map.cover_seed()
    }

    pub fn set_replica_cover(&self, seed: u64, now: f32) {
        self.map.update_cover(now, Some(seed));
    }

    pub fn arena_tickets(&self) -> Option<ArenaTickets> {
        self.replica_arena
            .map(|(tickets, _)| tickets)
            .or_else(|| self.arena.as_ref().map(ArenaScore::tickets))
    }

    pub fn arena_barge(&self) -> Option<BargeStatus> {
        if let Some((_, barge)) = self.replica_arena {
            return barge;
        }
        let rules = self.map.arena_site()?.barge?;
        Some(self.barge.as_ref()?.view(self.time, rules))
    }

    pub fn set_replica_arena(&mut self, frame: Option<(ArenaTickets, Option<BargeStatus>)>) {
        self.replica_arena = frame;
    }

    fn team_match_on_map(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        terrain: MatchTerrain,
    ) -> Self {
        let map = &*terrain;
        let mut state = Self::on_match_terrain(tide[0], terrain.clone());
        state.enemy = HeroState::at_spawn(TeamRole::Top.hero(Team::Gale), gale[0], Team::Gale, map);
        for (team, picks) in [(Team::Tide, tide), (Team::Gale, gale)] {
            for (slot, (role, pick)) in TeamRole::ALL.into_iter().zip(picks).enumerate().skip(1) {
                let id = role.hero(team);
                let mut hero = HeroState::at_spawn(id, pick, team, map);
                let space = map.spawn_heading(team).cross(Vec3::Y);
                let offset = [0.0, -1.6, 1.6, -3.2, 3.2][slot];
                hero.spawn = map.move_capsule(hero.spawn, space * offset, false, false);
                hero.position = hero.spawn;
                hero.previous_position = hero.spawn;
                state.other_heroes.push(hero);
            }
        }
        state
    }

    pub fn squad_practice(hero: HeroId) -> Self {
        let allies = [
            hero,
            HeroId::Brann,
            HeroId::Ione,
            HeroId::Brann,
            HeroId::Sable,
        ];
        let mut game = Self::campaign(allies, [HeroId::Sable; CAMPAIGN_TEAM_SIZE]);
        for role in TeamRole::ALL {
            game.give_control_to_bot(role.hero(Team::Gale));
        }
        game
    }

    pub fn heroes(&self) -> impl Iterator<Item = &HeroState> + Clone {
        [&self.hero, &self.enemy]
            .into_iter()
            .chain(&self.other_heroes)
    }

    pub fn hero_instance(&self, id: HeroInstanceId) -> Option<&HeroState> {
        self.heroes().find(|hero| hero.instance == id)
    }

    fn hero_instance_mut(&mut self, id: HeroInstanceId) -> Option<&mut HeroState> {
        [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(&mut self.other_heroes)
            .find(|hero| hero.instance == id)
    }

    fn remember_positions(&mut self) {
        for hero in [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(&mut self.other_heroes)
        {
            hero.previous_position = hero.position;
        }
        self.waves.remember_positions();
    }

    pub fn tick(&mut self, dt: f32) {
        self.remember_positions();
        self.tick_simulation(dt);
    }

    fn tick_simulation(&mut self, dt: f32) {
        self.events.clear();
        if self.outcome != MatchOutcome::InProgress {
            return;
        }
        self.time += dt;
        if let Some(before) = self.map.cover_heights() {
            self.map.update_cover(self.time, None);
            let after = self.map.cover_heights().expect("moving Arena cover");
            for hero in [&mut self.hero, &mut self.enemy]
                .into_iter()
                .chain(&mut self.other_heroes)
            {
                if before != after || hero.cover_ride.is_some() {
                    modes::arena::cover::move_rider(hero, self.map.cover(), &before, &after, dt);
                }
            }
        }
        let was_open = self.anchor.is_open();
        let terrain = self.map.clone();
        let arena_site = self.arena.as_ref().and(terrain.arena_site());
        for hero in [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(&mut self.other_heroes)
        {
            let home = if arena_site.is_some() {
                hero.spawn
            } else {
                self.map.core_position(hero.team) + Vec3::Y
            };
            hero.tick_vitals(dt, home);
        }
        if self.map.anchor_site().is_some() {
            self.anchor.update(
                dt,
                &self.map,
                [&self.hero, &self.enemy]
                    .into_iter()
                    .chain(&self.other_heroes),
                &mut self.events,
            );
        }
        let wave = self.waves.advance(
            dt,
            &self.map,
            &mut [&mut self.hero, &mut self.enemy]
                .into_iter()
                .chain(&mut self.other_heroes)
                .collect::<Vec<_>>(),
            &mut self.events,
            &mut self.towers,
            &self.pushable_walls,
        );
        if !self.core_is_protected(Team::Tide) {
            self.tide_core = (self.tide_core - wave.tide_core).max(0.0);
        }
        if !self.core_is_protected(Team::Gale) {
            self.gale_core = (self.gale_core - wave.gale_core).max(0.0);
        }
        self.run_bot_commands(dt);
        self.advance_bolts(dt);
        self.advance_zones(dt);
        self.advance_shockwaves(dt);
        self.advance_basic_attack(self.hero.instance, dt);
        self.advance_cast_for(self.hero.instance);
        for tower in &mut self.towers {
            if let Some(bolt) = tower.shoot(
                dt,
                &self.map,
                [&self.hero, &self.enemy]
                    .into_iter()
                    .chain(&self.other_heroes),
                &self.waves.units,
            ) {
                self.bolts.push(bolt);
            }
        }
        self.advance_basic_attack(self.enemy.instance, dt);
        self.advance_cast_for(self.enemy.instance);
        for i in 0..self.other_heroes.len() {
            let id = self.other_heroes[i].instance;
            self.advance_basic_attack(id, dt);
            self.advance_cast_for(id);
        }
        self.award_defeat_xp();
        if let Some(site) = arena_site {
            self.award_passive_xp(site.passive_xp_per_second * dt);
        }
        self.record_hero_stats();
        self.defend_attacked_heroes(0);
        let mut gate_scores = Vec::new();
        self.waves.units.retain(|unit| {
            if !unit.is_alive() {
                return false;
            }
            if self.arena.is_some()
                && self.map.arena_site().is_some_and(|arena| {
                    arena.at_gate(
                        unit.team.opponent(),
                        unit.position - Vec3::Y * MINION_RADIUS,
                    )
                })
            {
                gate_scores.push(ArenaScoreEvent::MinionAtGate {
                    id: unit.id(),
                    team: unit.team,
                });
                return false;
            }
            true
        });
        let map = &*terrain;
        if self.respawn_hero(self.enemy.instance) {
            self.enemy.face(map.spawn_heading(self.enemy.team));
            self.enemy.aim_direction = self.enemy.facing;
            self.enemy.aim_position = None;
            self.bot = bot::Bot::default();
            self.events.push(SimEvent::HeroRespawned(self.enemy.team));
        }
        if self.respawn_hero(self.hero.instance) {
            self.events.push(SimEvent::HeroRespawned(self.hero.team));
        }
        for i in 0..self.other_heroes.len() {
            if self.respawn_hero(self.other_heroes[i].instance) {
                let hero = &mut self.other_heroes[i];
                hero.face(map.spawn_heading(hero.team));
                hero.aim_direction = hero.facing;
                hero.aim_position = None;
                self.events.push(SimEvent::HeroRespawned(hero.team));
            }
        }
        for id in self
            .bolts
            .iter_mut()
            .map(|bolt| &mut bolt.id)
            .chain(self.zones.iter_mut().map(|zone| &mut zone.id))
            .chain(self.shockwaves.iter_mut().map(|wave| &mut wave.id))
            .filter(|id| **id == 0)
        {
            *id = self.next_effect_id;
            self.next_effect_id += 1;
        }
        let barge_score = self
            .barge
            .as_mut()
            .zip(arena_site)
            .and_then(|(barge, site)| {
                barge.tick(
                    self.time,
                    dt,
                    site,
                    [&self.hero, &self.enemy]
                        .into_iter()
                        .chain(&self.other_heroes),
                )
            });
        if let Some(arena) = &mut self.arena {
            self.outcome = arena.resolve_tick(
                self.events
                    .iter()
                    .filter_map(|event| match event {
                        SimEvent::Death(death) => Some(ArenaScoreEvent::Defeat(*death)),
                        _ => None,
                    })
                    .chain(gate_scores)
                    .chain(barge_score),
            );
        } else {
            self.outcome = modes::campaign::victory(self.tide_core, self.gale_core);
            self.record_objectives(was_open);
        }
    }

    fn record_hero_stats(&mut self) {
        for index in 0..self.events.len() {
            match self.events[index] {
                SimEvent::Damage(damage) => self.remember_assist_damage(damage),
                SimEvent::Death(death) => self.record_defeat(death),
                _ => {}
            }
        }
    }

    fn remember_assist_damage(&mut self, damage: Damage) {
        let (
            Combatant::Hero {
                id: attacker, team, ..
            },
            Combatant::Hero {
                id: victim,
                team: victim_team,
                ..
            },
        ) = (damage.source, damage.target)
        else {
            return;
        };
        let now = self.time;
        if team != victim_team
            && damage.amount > 0.0
            && let Some(hero) = self.hero_instance_mut(victim)
            && let Some(credit) = hero.recent_attackers.get_mut(usize::from(attacker.0))
        {
            *credit = Some(now);
        }
    }

    fn record_defeat(&mut self, death: Death) {
        const ASSIST_WINDOW_SECONDS: f32 = 10.0;
        let recent_attackers = match death.victim {
            Combatant::Hero { id, .. } => self.hero_instance_mut(id).map(|hero| {
                hero.stats.deaths += 1;
                std::mem::take(&mut hero.recent_attackers)
            }),
            _ => None,
        };
        let Combatant::Hero {
            id: killer, team, ..
        } = death.killer
        else {
            return;
        };
        if team == death.victim.team() {
            return;
        }
        let Some(hero) = self.hero_instance_mut(killer) else {
            return;
        };
        match death.victim {
            Combatant::Hero { .. } => hero.stats.kills += 1,
            Combatant::Minion { .. } => hero.stats.minion_kills += 1,
            _ => {}
        }
        if let Combatant::Hero { id: victim, .. } = death.victim
            && let Some(contributions) = recent_attackers
        {
            let earliest = self.time - ASSIST_WINDOW_SECONDS;
            let mut participants = [killer; CAMPAIGN_TEAM_SIZE];
            let mut count = 1;
            for role in TeamRole::ALL {
                let contributor = role.hero(team);
                if contributor != killer
                    && contributions[usize::from(contributor.0)].is_some_and(|at| at >= earliest)
                    && let Some(hero) = self.hero_instance_mut(contributor)
                {
                    hero.stats.assists += 1;
                    participants[count] = contributor;
                    count += 1;
                }
            }
            self.combat_relationships
                .record_takedown(killer, victim, &participants[..count]);
        }
    }

    pub fn can_scout_hero(&self, team: Team, subject: &HeroState) -> bool {
        const SCOUT_RANGE: f32 = 24.0;
        subject.team == team
            || self.heroes().any(|ally| {
                ally.team == team
                    && ally.is_alive()
                    && ally.position.distance_squared(subject.position) <= SCOUT_RANGE * SCOUT_RANGE
            })
    }

    pub fn basic_windup(&self, team: Team, seconds_before_tick: f32) -> Option<BasicWindupView> {
        let attack = if team == self.hero.team {
            self.hero.pending_attack.as_ref()
        } else {
            self.enemy.pending_attack.as_ref()
        }?;
        let remaining = attack.remaining + seconds_before_tick.max(0.0);
        Some(BasicWindupView {
            direction: attack.direction,
            progress: 1.0 - (remaining / attack.duration).clamp(0.0, 1.0),
        })
    }

    fn advance_basic_attack(&mut self, id: HeroInstanceId, dt: f32) {
        let actor = self.hero_instance_mut(id).expect("active hero");
        if !actor.is_alive() {
            if actor.pending_attack.take().is_some() {
                let source = actor.combatant();
                self.events.push(SimEvent::AttackCanceled { source });
            }
            return;
        }
        if let Some(attack) = AttackWindup::advance(&mut actor.pending_attack, dt) {
            let direction = if actor.definition.id == HeroId::Brann {
                attack.direction
            } else {
                Bolt::direction_to(actor.position, attack.point, attack.direction)
            };
            self.release_attack(id, direction);
        }
    }

    fn release_attack(&mut self, id: HeroInstanceId, direction: Vec3) {
        let shortcut_active = self.shortcut_active();
        let attacker = self.hero_instance(id).expect("active hero");
        let team = attacker.team;
        let origin = attacker.position;
        let killer = attacker.combatant();
        let range = attacker.definition.attack_range;
        let damage = attacker.definition.attack_damage;
        let bolt =
            (attacker.definition.id != HeroId::Brann).then(|| Bolt::basic(attacker, direction));
        self.events.push(SimEvent::AttackReleased {
            source: killer,
            position: origin,
        });
        if let Some(bolt) = bolt {
            self.bolts.push(bolt);
            return;
        }

        let minions = self
            .waves
            .units
            .iter()
            .enumerate()
            .filter(|(_, unit)| unit.team != team && unit.health > 0.0)
            .map(|(i, unit)| (BasicTarget::Minion(i), unit.position));
        let heroes = self
            .heroes()
            .filter(|hero| hero.team != team && hero.is_alive())
            .map(|hero| (BasicTarget::Hero(hero.instance), hero.position));
        let core = (
            BasicTarget::Core,
            self.map.core_position(team.opponent()) + Vec3::Y * CORE_RADIUS,
        );
        let towers = self
            .towers
            .iter()
            .enumerate()
            .filter(|(_, tower)| tower.team != team && tower.health > 0.0)
            .map(|(i, tower)| (BasicTarget::Tower(i), tower.position));
        let barge = self
            .barge
            .as_ref()
            .and_then(|barge| barge.body.as_ref())
            .filter(|body| body.team != team && body.is_alive())
            .map(|body| (BasicTarget::Barge, body.position));
        let target = heroes
            .chain(minions)
            .chain(towers)
            .chain(barge)
            .chain(self.arena.is_none().then_some(core))
            .filter_map(|(target, position)| {
                let offset = position - origin;
                let distance = offset.length();
                (distance <= range && offset.normalize_or_zero().dot(direction) >= 0.35)
                    .then_some((target, position, distance))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((target, position, _)) = target {
            if let Some(contact) = self.map.sphere_cast_in_match(
                origin.to_array(),
                position.to_array(),
                0.02,
                shortcut_active,
            ) {
                self.events.push(AttackResolution::event(
                    killer,
                    AttackOutcome::Blocked,
                    origin.lerp(position, contact),
                ));
                return;
            }
            match target {
                BasicTarget::Hero(id) => {
                    let mut events = std::mem::take(&mut self.events);
                    self.hero_instance_mut(id)
                        .expect("melee target")
                        .receive_hit(killer, damage, &mut events);
                    self.events = events;
                }
                BasicTarget::Minion(i) => {
                    self.waves.units[i].receive_hit(killer, damage, &mut self.events)
                }
                BasicTarget::Tower(i) => {
                    self.towers[i].receive_hit(killer, damage, &mut self.events)
                }
                BasicTarget::Barge => self
                    .barge
                    .as_mut()
                    .unwrap()
                    .body
                    .as_mut()
                    .unwrap()
                    .receive_hit(killer, damage, &mut self.events),
                BasicTarget::Core => {
                    if self.core_is_protected(team.opponent()) {
                        self.events.push(AttackResolution::event(
                            killer,
                            AttackOutcome::Blocked,
                            position,
                        ));
                        return;
                    }
                    let health = if team == Team::Tide {
                        &mut self.gale_core
                    } else {
                        &mut self.tide_core
                    };
                    *health = (*health - damage).max(0.0);
                }
            }
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                position,
            ));
        } else {
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Missed,
                origin,
            ));
        }
    }

    pub fn bolt_positions(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.bolts.iter().map(|bolt| bolt.position)
    }

    pub fn projectile_frames(&self) -> impl Iterator<Item = ProjectileFrame> + '_ {
        self.bolts
            .iter()
            .map(|bolt| ProjectileFrame {
                id: bolt.id,
                previous: bolt.previous.to_array(),
                position: bolt.position.to_array(),
                direction: bolt.direction.to_array(),
                team: bolt.team,
            })
            .chain(self.replica_projectiles.iter().copied())
    }

    pub fn zones(&self) -> &[PlacedZone] {
        &self.zones
    }

    /// Return the last reachable ground point from a zone center toward its edge.
    pub fn zone_reach(&self, center: [f32; 3], edge: [f32; 3]) -> [f32; 3] {
        self.map
            .zone_reach(
                Vec3::from_array(center),
                Vec3::from_array(edge),
                self.shortcut_active(),
            )
            .to_array()
    }

    pub fn shockwaves(&self) -> &[Shockwave] {
        &self.shockwaves
    }

    fn advance_shockwaves(&mut self, dt: f32) {
        let mut heroes = [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(&mut self.other_heroes)
            .collect::<Vec<_>>();
        self.shockwaves.retain_mut(|wave| {
            wave.step(
                dt,
                &self.map,
                self.anchor.is_open(),
                &mut heroes,
                &mut self.waves.units,
                &self.towers,
                &self.pushable_walls,
                self.barge.as_mut().and_then(|barge| barge.body.as_mut()),
                &mut self.events,
            );
            wave.radius < wave.max_radius
        });
    }

    fn strike_hostile_units(
        &mut self,
        killer: Combatant,
        damage: f32,
        reaches: impl Fn(Hurtbox) -> bool,
    ) {
        for hero in [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(&mut self.other_heroes)
            .filter(|hero| hero.team != killer.team() && hero.is_alive() && reaches(hero.hurtbox()))
        {
            hero.receive_hit(killer, damage, &mut self.events);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                hero.position,
            ));
        }
        for unit in
            self.waves.units.iter_mut().filter(|unit| {
                unit.team != killer.team() && unit.is_alive() && reaches(unit.hurtbox())
            })
        {
            unit.receive_hit(killer, damage, &mut self.events);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                unit.position,
            ));
        }
        if let Some(body) = self.barge.as_mut().and_then(|barge| barge.body.as_mut())
            && body.team != killer.team()
            && body.is_alive()
            && reaches(body.hurtbox())
        {
            body.receive_hit(killer, damage, &mut self.events);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                body.position,
            ));
        }
    }

    fn advance_zones(&mut self, dt: f32) {
        let bridge = self.shortcut_active();
        let terrain = self.map.clone();
        let map = &*terrain;
        self.zones.retain_mut(|zone| {
            let killer = zone.owner;
            if map.ground_point(zone.center, bridge).is_none_or(|floor| (floor.y - zone.center.y).abs() > 0.04) {
                return false;
            }
            let active = dt.min(zone.remaining);
            zone.remaining -= active;
            zone.until_pulse -= active;
            let mut pulses = 0;
            while zone.until_pulse <= 0.0 {
                zone.until_pulse += 0.5;
                pulses += 1;
            }
            for _ in 0..pulses {
                for hero in [&mut self.hero, &mut self.enemy].into_iter().chain(&mut self.other_heroes).filter(|hero| {
                    hero.team != killer.team() && hero.is_alive() && zone.reaches(map, hero.position - Vec3::Y, bridge)
                }) {
                    if zone.kind == ZoneKind::Storm {
                        hero.receive_hit(killer, zone.damage, &mut self.events);
                    } else if !hero.statuses.iter().any(|status| matches!(status, StatusEffect::Slowed { multiplier, remaining } if *multiplier <= 0.45 && *remaining >= 0.5)) {
                        hero.statuses.push(StatusEffect::Slowed { multiplier: 0.45, remaining: 0.6 });
                    }
                }
                for unit in self.waves.units.iter_mut().filter(|unit| unit.team != killer.team() && unit.is_alive() && zone.reaches(map, unit.position - Vec3::Y * MINION_RADIUS, bridge)) {
                    if zone.kind == ZoneKind::Storm {
                        unit.receive_hit(killer, zone.damage, &mut self.events);
                    } else {
                        unit.slow_remaining = unit.slow_remaining.max(0.6);
                    }
                }
                if zone.kind == ZoneKind::Storm
                    && let Some(body) = self.barge.as_mut().and_then(|barge| barge.body.as_mut())
                    && body.team != killer.team() && body.is_alive()
                    && zone.reaches(map, body.position - Vec3::Y * BARGE_RADIUS, bridge)
                {
                    body.receive_hit(killer, zone.damage, &mut self.events);
                }
            }
            zone.remaining > 0.0
        });
    }

    pub fn minions(&self) -> &[Minion] {
        &self.waves.units
    }

    pub fn minion(&self, id: u32) -> Option<&Minion> {
        let units = self.minions();
        let index = units.binary_search_by_key(&id, Minion::id).ok()?;
        Some(&units[index])
    }

    pub fn bot_route(&self) -> impl Iterator<Item = Vec3> + '_ {
        std::iter::once(self.enemy.position).chain(self.bot.planned_points())
    }

    pub fn towers(&self) -> &[Tower] {
        &self.towers
    }

    pub fn core_is_protected(&self, team: Team) -> bool {
        self.arena.is_some()
            || self.replica_core_protection.map_or_else(
                || core_protected(&self.towers, team),
                |protected| protected[usize::from(team == Team::Gale)],
            )
    }

    fn enemy_core_center(&self) -> Vec3 {
        self.map.core_position(self.hero.team.opponent()) + Vec3::Y * CORE_RADIUS
    }

    pub fn shortcut_active(&self) -> bool {
        self.map.anchor_site().is_some()
            && (self.anchor.is_open()
                || self
                    .heroes()
                    .any(|hero| hero.is_alive() && self.map.on_bridge(hero.position)))
    }

    pub fn aim_point(&self, camera_origin: [f32; 3], ray_end: [f32; 3]) -> [f32; 3] {
        self.aim_contact(camera_origin, ray_end).point.to_array()
    }

    pub fn aim_contact(&self, camera_origin: [f32; 3], ray_end: [f32; 3]) -> AimContact {
        let start = Vec3::from_array(camera_origin);
        let end = Vec3::from_array(ray_end);
        let mut nearest = self
            .map
            .sphere_cast_in_match(camera_origin, ray_end, 0.01, self.shortcut_active())
            .unwrap_or(1.0);
        let mut target = None;
        let mut consider = |hit: Option<f32>, vitals: TargetVitals| {
            if let Some(hit) = hit.filter(|&hit| hit < nearest) {
                nearest = hit;
                target = Some(vitals);
            }
        };
        let contact = |body: &dyn CombatBody| {
            body.swept_hit(self.hero.team, start, end, body.hurtbox().position, 1.0)
        };
        for hero in self.heroes().filter(|hero| hero.team != self.hero.team) {
            consider(
                contact(hero),
                TargetVitals {
                    kind: TargetKind::Hero(hero.instance),
                    health: hero.health,
                    max_health: hero.definition.health,
                },
            );
        }
        for unit in &self.waves.units {
            consider(
                contact(unit),
                TargetVitals {
                    kind: TargetKind::Minion,
                    health: unit.health,
                    max_health: self.map.minion_health,
                },
            );
        }
        for tower in &self.towers {
            consider(
                contact(tower),
                TargetVitals {
                    kind: TargetKind::Tower(tower.line),
                    health: tower.health,
                    max_health: towers::MAX_HEALTH,
                },
            );
        }
        if let Some(body) = self.arena_barge().and_then(modes::arena::Barge::from_view) {
            consider(
                contact(&body),
                TargetVitals {
                    kind: TargetKind::Barge,
                    health: body.health(),
                    max_health: body.max_health,
                },
            );
        }
        let core = self.enemy_core_center();
        let opposing_health = match self.hero.team {
            Team::Tide => self.gale_core,
            Team::Gale => self.tide_core,
        };
        if self.arena.is_none() && opposing_health > 0.0 {
            consider(
                unit_hit_fraction(start, end, core, core, CORE_RADIUS),
                TargetVitals {
                    kind: TargetKind::Core {
                        protected: self.core_is_protected(self.hero.team.opponent()),
                    },
                    health: opposing_health,
                    max_health: CORE_MAX_HEALTH,
                },
            );
        }
        AimContact {
            point: start.lerp(end, nearest),
            target,
        }
    }

    fn run_bot_commands(&mut self, dt: f32) {
        if self.other_heroes.is_empty() {
            let order = self.bot.decide(
                self.time,
                &self.map,
                self.anchor,
                [&self.enemy, &self.hero],
                bot::Field {
                    minions: &self.waves.units,
                    towers: &self.towers,
                    barge: None,
                },
            );
            self.apply_bot_order(self.enemy.instance, order, dt);
            return;
        }
        let mut bots = std::mem::take(&mut self.campaign_bots);
        for (id, bot) in &mut bots {
            if self.arena.is_some() {
                let hero = self.hero_instance(*id).expect("active bot");
                let rank = hero
                    .abilities()
                    .filter(|(skill, _)| hero.can_rank_up(skill.id))
                    .min_by_key(|(_, state)| state.rank)
                    .map(|(skill, _)| skill.id);
                if let Some(ability) = rank {
                    self.rank_up_for(*id, ability);
                }
            }
            let hero = self.hero_instance(*id).expect("active bot");
            let target = self
                .heroes()
                .filter(|opponent| opponent.team != hero.team)
                .min_by(|a, b| {
                    b.is_alive().cmp(&a.is_alive()).then_with(|| {
                        a.position
                            .distance_squared(hero.position)
                            .total_cmp(&b.position.distance_squared(hero.position))
                    })
                })
                .expect("opposing team");
            let order = bot.decide(
                self.time,
                &self.map,
                self.anchor,
                [hero, target],
                bot::Field {
                    minions: &self.waves.units,
                    towers: &self.towers,
                    barge: self.arena_barge(),
                },
            );
            self.apply_bot_order(*id, order, dt);
        }
        self.campaign_bots = bots;
    }

    pub fn take_control_from_bot(&mut self, id: HeroInstanceId) -> bool {
        let old = self.campaign_bots.len();
        self.campaign_bots.retain(|(active, _)| *active != id);
        self.campaign_bots.len() < old
    }

    pub fn give_control_to_bot(&mut self, id: HeroInstanceId) {
        if !self.other_heroes.is_empty()
            && self.hero_instance(id).is_some()
            && !self.campaign_bots.iter().any(|(active, _)| *active == id)
        {
            self.campaign_bots.push((id, bot::Bot::default()));
        }
    }

    fn apply_bot_order(&mut self, id: HeroInstanceId, order: bot::Order, dt: f32) {
        match order {
            bot::Order::Move(offset) => {
                let direction = offset.to_array();
                let step = 4.2 * dt;
                self.apply_hero_command(id, MatchCommand::Face { direction }, step, true);
                self.apply_hero_command(id, MatchCommand::Move { direction }, step, true);
            }
            bot::Order::Shoot(offset) => {
                let direction = offset.to_array();
                self.apply_hero_command(id, MatchCommand::Face { direction }, 0.0, true);
                if self.apply_hero_command(id, MatchCommand::Aim { direction }, 0.0, true) {
                    self.apply_hero_command(id, MatchCommand::BasicAttack, 0.0, true);
                }
            }
            bot::Order::Cast(ability, point) => {
                let hero = self.hero_instance(id).expect("active bot");
                let direction = (point - hero.position).to_array();
                self.apply_hero_command(id, MatchCommand::Face { direction }, 0.0, true);
                if self.apply_hero_command(
                    id,
                    MatchCommand::AimAt {
                        point: point.to_array(),
                    },
                    0.0,
                    true,
                ) {
                    self.apply_hero_command(id, MatchCommand::Cast { ability }, 0.0, true);
                }
            }
            bot::Order::Wait => {}
        }
    }

    fn advance_bolts(&mut self, dt: f32) {
        let terrain = self.map.clone();
        let map = &*terrain;
        let arena = self.arena.is_some();
        let shortcut_active = self.shortcut_active();
        let mut heroes = [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(&mut self.other_heroes)
            .collect::<Vec<_>>();
        self.bolts.retain_mut(|bolt| {
            let velocity = bolt.direction * bolt.speed;
            let gravity = Vec3::NEG_Y * bolt.gravity;
            let flight_dt = bolt.flight_remaining.map_or(dt, |remaining| remaining.min(dt));
            let step = velocity * flight_dt + gravity * (0.5 * flight_dt * flight_dt);
            let full_step = step.length();
            let distance = full_step.min(bolt.remaining);
            let step_fraction = if full_step > 0.0 {
                distance / full_step
            } else {
                0.0
            };
            let fraction = if dt > 0.0 { step_fraction * (flight_dt / dt) } else { 0.0 };
            let end = bolt.position + step * step_fraction;
            let target_team = bolt.team.opponent();
            let wall = map.sphere_cast_in_match(bolt.position.to_array(), end.to_array(), BOLT_RADIUS, shortcut_active);
            loop {
            let hero_hits = heroes.iter()
                .filter(|hero| bolt.effect.can_hit_hero(hero.instance))
                .filter_map(|hero| {
                    hero.swept_hit(bolt.team, bolt.position, end, hero.previous_position, fraction)
                        .map(|hit| (hit, BasicTarget::Hero(hero.instance)))
                });
            let minions = self
                .waves
                .units
                .iter()
                .enumerate()
                .filter(|(_, unit)| {
                    !(arena && matches!(bolt.source, Combatant::Tower { .. }))
                        && bolt.effect.can_hit_minion(unit.id)
                })
                .filter_map(|(i, unit)| {
                    unit.swept_hit(
                        bolt.team,
                        bolt.position,
                        end,
                        unit.previous_position(),
                        fraction,
                    )
                    .map(|hit| (hit, BasicTarget::Minion(i)))
                });
            let core = map.core_position(target_team) + Vec3::Y * CORE_RADIUS;
            let core_hit = (!arena)
                .then(|| unit_hit_fraction(bolt.position, end, core, core, CORE_RADIUS))
                .flatten();
            let towers = self
                .towers
                .iter()
                .enumerate()
                .filter(|(_, tower)| tower.team == target_team && tower.health > 0.0)
                .filter_map(|(i, tower)| {
                    tower.swept_hit(bolt.team, bolt.position, end, tower.position, 1.0)
                    .map(|hit| (hit, BasicTarget::Tower(i)))
                });
            let barge = self.barge.as_ref().and_then(|barge| barge.body.as_ref())
                .and_then(|body| body.swept_hit(bolt.team, bolt.position, end, body.position, fraction))
                .map(|hit| (hit, BasicTarget::Barge));
            let target = hero_hits
                .chain(minions)
                .chain(towers)
                .chain(barge)
                .chain(core_hit.map(|hit| (hit, BasicTarget::Core)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some(wall) = wall.filter(|wall| target.is_none_or(|hit| *wall <= hit.0)) {
                bolt.resolve(&mut self.events, end, wall, fraction, AttackOutcome::Blocked, true);
                return false;
            }
            let Some((contact, target)) = target else { break; };
            let tick_fraction = contact * fraction;
            let mut continues = false;
                match target {
                    BasicTarget::Hero(id) => {
                        let opponent = heroes.iter_mut().find(|hero| hero.instance == id).expect("projectile target");
                        opponent.receive_hit_at(bolt.source, bolt.damage, tick_fraction, &mut self.events);
                        match &mut bolt.effect {
                            BoltEffect::Pierce { hit_heroes, .. } => {
                                hit_heroes.push(opponent.instance);
                                continues = true;
                            }
                            BoltEffect::Snare(remaining) => opponent.statuses.push(StatusEffect::Slowed {
                                multiplier: 0.45,
                                remaining: *remaining,
                            }),
                            BoltEffect::Stop => {}
                        }
                    }
                    BasicTarget::Minion(i) => {
                        let unit = &mut self.waves.units[i];
                        unit.receive_hit_at(bolt.source, bolt.damage, tick_fraction, &mut self.events);
                        match &mut bolt.effect {
                            BoltEffect::Pierce { hit_minions, .. } => {
                                hit_minions.push(unit.id);
                                continues = true;
                            }
                            BoltEffect::Snare(remaining) => {
                                unit.slow_remaining = unit.slow_remaining.max(*remaining);
                            }
                            BoltEffect::Stop => {}
                        }
                    }
                    BasicTarget::Tower(i) => self.towers[i].receive_hit_at(bolt.source, bolt.damage, tick_fraction, &mut self.events),
                    BasicTarget::Barge => self.barge.as_mut().unwrap().body.as_mut().unwrap()
                        .receive_hit_at(bolt.source, bolt.damage, tick_fraction, &mut self.events),
                    BasicTarget::Core => {
                        if core_protected(&self.towers, target_team) {
                            bolt.resolve(&mut self.events, end, contact, fraction, AttackOutcome::Blocked, true);
                            return false;
                        }
                        let health = match target_team {
                            Team::Tide => &mut self.tide_core,
                            Team::Gale => &mut self.gale_core,
                        };
                        *health = (*health - bolt.damage).max(0.0);
                    }
                }
                bolt.resolve(&mut self.events, end, contact, fraction, AttackOutcome::Hit, !continues);
                if !continues {
                    return false;
                }
            }
            bolt.remaining -= distance;
            if let Some(remaining) = &mut bolt.flight_remaining {
                *remaining -= flight_dt;
            }
            if bolt.remaining <= 0.0 || bolt.flight_remaining.is_some_and(|remaining| remaining <= 0.0) {
                if !matches!(&bolt.effect, BoltEffect::Pierce { hit_heroes, hit_minions } if !hit_heroes.is_empty() || !hit_minions.is_empty()) {
                    bolt.resolve(&mut self.events, end, 1.0, fraction, AttackOutcome::Missed, true);
                }
                return false;
            }
            bolt.previous = bolt.position;
            bolt.position = end;
            let velocity = velocity + gravity * flight_dt;
            if let Some(direction) = velocity.try_normalize() {
                bolt.direction = direction;
                bolt.speed = velocity.length();
            }
            true
        });
    }

    fn rank_up_for(&mut self, id: HeroInstanceId, ability: AbilityId) -> bool {
        let Some(hero) = self.hero_instance_mut(id) else {
            return false;
        };
        if !hero.can_rank_up(ability) {
            return false;
        }
        let Some(index) = hero.ability_index(ability) else {
            return false;
        };
        let state = &mut hero.ability_states[index];
        hero.skill_points -= 1;
        state.rank += 1;
        self.events.push(SimEvent::AbilityRanked(ability));
        true
    }

    fn defend_attacked_heroes(&mut self, first_event: usize) {
        for event in &self.events[first_event..] {
            if let SimEvent::Damage(damage) = *event
                && let Combatant::Hero { id, .. } = damage.source
                && let Some(position) = self
                    .hero_instance(id)
                    .filter(|hero| hero.is_alive())
                    .map(|hero| hero.position)
            {
                self.waves.defend_hero(&self.map, damage, position);
            }
        }
    }
}

impl HeroState {
    fn at_spawn(instance: HeroInstanceId, id: HeroId, team: Team, map: &Terrain) -> Self {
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
            skill_points: 0,
            attack_cooldown: 0.0,
            statuses: Vec::new(),
            respawn_at: None,
            aim_direction: map.spawn_heading(team),
            aim_position: None,
            pending_attack: None,
            ability_action: None,
            replica_cast: None,
            cover_ride: None,
        }
    }

    pub fn aim_direction(&self) -> Vec3 {
        self.aim_direction
    }

    pub fn previous_position(&self) -> Vec3 {
        self.previous_position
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
        Hurtbox {
            position: self.position,
            radius: HERO_CAPSULE_RADIUS,
            team: self.team,
        }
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
        previous - self.health
    }
}

impl HeroState {
    pub fn shield_amount(&self) -> f32 {
        self.statuses
            .iter()
            .filter_map(|status| match status {
                StatusEffect::Shield { amount, remaining } if *remaining > 0.0 => Some(*amount),
                _ => None,
            })
            .sum()
    }

    pub fn is_slowed(&self) -> bool {
        self.speed_multiplier() < 1.0
    }

    pub fn xp_goal(&self) -> f32 {
        self.level as f32 * 100.0
    }

    pub fn can_rank_up(&self, id: AbilityId) -> bool {
        self.skill_points > 0
            && self.abilities().any(|(ability, state)| {
                ability.id == id
                    && ability
                        .ranks
                        .get(state.rank)
                        .is_some_and(|rank| self.level >= rank.level)
            })
    }
    pub fn attack_pose(&self, seconds_before_tick: f32) -> f32 {
        if !self.is_alive() || self.attack_cooldown <= 0.0 {
            return 0.0;
        }
        let remaining = self.attack_cooldown + seconds_before_tick.max(0.0);
        let recovery = BASIC_ATTACK_RECOVERY_SECONDS;
        if remaining > recovery {
            let windup = self.definition.attack_windup;
            (1.0 - (remaining - recovery) / windup)
                .clamp(0.0, 1.0)
                .powi(2)
        } else {
            (remaining / recovery).powi(2)
        }
    }

    fn face(&mut self, direction: Vec3) {
        if self.is_alive()
            && let Some(heading) = direction.with_y(0.0).try_normalize()
        {
            self.facing = heading;
        }
    }

    fn update_respawn(&mut self, now: f32, spawn: Option<Vec3>, next_deadline: f32) -> bool {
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

    pub fn respawn_time_remaining(&self, now: f32) -> f32 {
        if self.is_alive() {
            return 0.0;
        }
        self.respawn_at
            .map_or(HERO_RESPAWN_SECONDS, |deadline| (deadline - now).max(0.0))
    }

    pub fn speed_multiplier(&self) -> f32 {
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

    fn ability_index(&self, ability: AbilityId) -> Option<usize> {
        self.definition
            .abilities
            .iter()
            .position(|definition| definition.id == ability)
    }

    pub fn abilities(&self) -> impl Iterator<Item = (&AbilityDefinition, &AbilityState)> {
        self.definition.abilities.iter().zip(&self.ability_states)
    }
}

fn initial_ability_states(hero: &HeroDefinition) -> Vec<AbilityState> {
    hero.abilities
        .iter()
        .map(|ability| AbilityState {
            rank: usize::from(ability.ranks.first().is_some_and(|rank| rank.level <= 1)),
            cooldown: 0.0,
        })
        .collect()
}

pub mod script;
