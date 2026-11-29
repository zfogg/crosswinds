//! Deterministic, window-free gameplay model. The client and future server both consume this crate.

use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

mod aim;
mod anchor;
mod bot;
mod brann;
pub use brann::Shockwave;
mod casting;
use casting::AbilityAction;
pub use casting::CastView;
mod collision;
mod combat_body;
mod commands;
mod decks;
mod hit_geometry;
pub use combat_body::{
    AttackOutcome, AttackResolution, CombatBody, Combatant, Damage, Death, Hurtbox,
};
pub use commands::MatchCommand;
pub use decks::Deck;
pub use hit_geometry::{
    HeroSilhouette, HitShape, MINION_MODEL_LIFT, hit_shape_rotation, visit_hit_shapes,
};
mod minions;
mod navigation;
mod progression;
mod projectiles;
mod terrain;
mod towers;
mod vitals;
mod zones;
pub use aim::{AimContact, PlacementPreview, TargetKind, TargetVitals};
pub use anchor::{AnchorSite, AnchorState};
use minions::Waves;
pub use minions::{CORE_RADIUS, MINION_RADIUS, Minion};
pub use projectiles::BOLT_RADIUS as PROJECTILE_RADIUS;
use projectiles::{BOLT_RADIUS, Bolt, BoltEffect, unit_hit_fraction};
pub use projectiles::{ProjectileFrame, ProjectileImpact};
pub use terrain::{HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT, Terrain, TerrainBox};
use towers::core_protected;
pub use towers::{TOWER_RADIUS, Tower, TowerLine};
pub use zones::{PlacedZone, ZoneKind};

pub const HERO_RESPAWN_SECONDS: f32 = 2.5;
pub const CORE_MAX_HEALTH: f32 = 1000.0;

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

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum DisplayMode {
    Windowed,
    FullscreenWindowed,
    Fullscreen,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlayerSettings {
    pub move_forward: String,
    pub move_back: String,
    pub move_left: String,
    pub move_right: String,
    pub ability_keys: [String; 4],
    #[serde(default = "default_rank_keys")]
    pub rank_keys: [String; 4],
    pub basic_attack: String,
    pub mouse_sensitivity: f32,
    pub invert_y: bool,
    pub camera_shake: bool,
    pub master_volume: f32,
    pub window_width: u32,
    pub window_height: u32,
    pub window_mode: DisplayMode,
    pub vsync: bool,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            move_forward: "W".into(),
            move_back: "S".into(),
            move_left: "A".into(),
            move_right: "D".into(),
            ability_keys: ["1".into(), "2".into(), "3".into(), "4".into()],
            rank_keys: default_rank_keys(),
            basic_attack: "Space".into(),
            mouse_sensitivity: 1.0,
            invert_y: false,
            camera_shake: true,
            master_volume: 0.8,
            window_width: 1280,
            window_height: 720,
            window_mode: DisplayMode::Windowed,
            vsync: false,
        }
    }
}

fn default_rank_keys() -> [String; 4] {
    ["F1", "F2", "F3", "F4"].map(str::to_owned)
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

#[derive(Clone, Debug)]
pub struct HeroState {
    pub definition: HeroDefinition,
    pub team: Team,
    pub position: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub mana: f32,
    pub level: u32,
    pub xp: f32,
    pub skill_points: u32,
    pub attack_cooldown: f32,
    ability_states: Vec<AbilityState>,
    pub statuses: Vec<StatusEffect>,
    respawn_at: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimEvent {
    Death(Death),
    HeroRespawned(Team),
    Damage(Damage),
    ProjectileImpact(ProjectileImpact),
    AttackResolved(AttackResolution),
    AttackStarted { source: Combatant, position: Vec3 },
    AttackCanceled { source: Combatant },
    AttackReleased { source: Combatant, position: Vec3 },
    MinionStrike { id: u32, landed: bool },
    AbilityStarted(AbilityId),
    AbilityReleased(AbilityId),
    AbilityCanceled(AbilityId),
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

#[derive(Debug)]
pub struct MatchState {
    map: &'static Terrain,
    pub time: f32,
    pub hero: HeroState,
    pub enemy: HeroState,
    pub anchor: AnchorState,
    pub events: Vec<SimEvent>,
    pub tide_core: f32,
    pub gale_core: f32,
    pub outcome: MatchOutcome,
    pub aim_direction: Vec3,
    aim_position: Option<Vec3>,
    bot_aim_direction: Vec3,
    zones: Vec<PlacedZone>,
    shockwaves: Vec<Shockwave>,
    bolts: Vec<Bolt>,
    pending_attack: Option<AttackWindup>,
    ability_action: Option<AbilityAction>,
    bot_attack: Option<AttackWindup>,
    bot: bot::Bot,
    waves: Waves,
    towers: Vec<Tower>,
}

#[derive(Debug)]
struct AttackWindup {
    duration: f32,
    remaining: f32,
    direction: Vec3,
}

impl AttackWindup {
    fn begin(actor: &mut HeroState, pending: &mut Option<Self>, direction: Vec3) -> bool {
        if actor.attack_cooldown > 0.0 || actor.health <= 0.0 || pending.is_some() {
            return false;
        }
        let duration = actor.definition.attack_windup;
        *pending = Some(Self {
            duration,
            remaining: duration,
            direction,
        });
        actor.attack_cooldown = duration + BASIC_ATTACK_RECOVERY_SECONDS;
        true
    }

    fn advance(pending: &mut Option<Self>, dt: f32) -> Option<Vec3> {
        let attack = pending.as_mut()?;
        attack.remaining -= dt;
        if attack.remaining > 0.0 {
            return None;
        }
        pending.take().map(|attack| attack.direction)
    }
}

#[derive(Clone, Copy)]
enum BasicTarget {
    Hero,
    Minion(usize),
    Tower(usize),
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
        let definition = HeroDefinition::for_id(hero);
        let enemy_definition = HeroDefinition::for_id(HeroId::Sable);
        Self {
            map,
            time: 0.0,
            hero: HeroState {
                health: definition.health,
                mana: definition.mana,
                ability_states: initial_ability_states(&definition),
                definition,
                team: Team::Tide,
                position: map.hero_spawn(Team::Tide),
                facing: map.spawn_heading(Team::Tide),
                level: 1,
                xp: 0.0,
                skill_points: 0,
                attack_cooldown: 0.0,
                statuses: Vec::new(),
                respawn_at: None,
            },
            enemy: HeroState {
                health: enemy_definition.health,
                mana: enemy_definition.mana,
                ability_states: initial_ability_states(&enemy_definition),
                definition: enemy_definition,
                team: Team::Gale,
                position: map.hero_spawn(Team::Gale),
                facing: map.spawn_heading(Team::Gale),
                level: 1,
                xp: 0.0,
                skill_points: 0,
                attack_cooldown: 0.0,
                statuses: Vec::new(),
                respawn_at: None,
            },
            anchor: AnchorState::Ready,
            events: Vec::new(),
            tide_core: CORE_MAX_HEALTH,
            gale_core: CORE_MAX_HEALTH,
            outcome: MatchOutcome::InProgress,
            aim_direction: map.spawn_heading(Team::Tide),
            aim_position: None,
            bot_aim_direction: map.spawn_heading(Team::Gale),
            zones: Vec::new(),
            shockwaves: Vec::new(),
            bolts: Vec::new(),
            pending_attack: None,
            ability_action: None,
            bot_attack: None,
            bot: bot::Bot::default(),
            waves: Waves::default(),
            towers: map.towers.iter().map(Tower::new).collect(),
        }
    }

    pub fn tick(&mut self, dt: f32) {
        self.events.clear();
        if self.outcome != MatchOutcome::InProgress {
            return;
        }
        self.time += dt;
        for hero in [&mut self.hero, &mut self.enemy] {
            hero.tick_vitals(dt, self.map.core_position(hero.team) + Vec3::Y);
        }
        self.anchor.update(
            dt,
            self.map,
            (self.hero.health > 0.0).then_some(self.hero.position),
            (self.enemy.health > 0.0).then_some(self.enemy.position),
            &mut self.events,
        );
        let wave = self.waves.tick(
            dt,
            self.map,
            &mut [&mut self.hero, &mut self.enemy],
            &mut self.events,
            &mut self.towers,
        );
        if !self.core_is_protected(Team::Tide) {
            self.tide_core = (self.tide_core - wave.tide_core).max(0.0);
        }
        if !self.core_is_protected(Team::Gale) {
            self.gale_core = (self.gale_core - wave.gale_core).max(0.0);
        }
        let enemy_start = self.enemy.position;
        self.run_bot_commands(dt);
        self.advance_bolts(dt, enemy_start);
        self.advance_zones(dt);
        self.advance_shockwaves(dt);
        self.advance_basic_attack(self.hero.team, dt);
        self.advance_cast();
        for tower in &mut self.towers {
            let hero = if tower.team == self.hero.team {
                &self.enemy
            } else {
                &self.hero
            };
            if let Some(bolt) = tower.shoot(dt, self.map, hero, &self.waves.units) {
                self.bolts.push(bolt);
            }
        }
        self.advance_basic_attack(self.enemy.team, dt);
        self.award_defeat_xp();
        self.defend_attacked_heroes(0);
        self.waves.units.retain(|unit| unit.health > 0.0);
        let map = self.map;
        if self
            .enemy
            .update_respawn(self.time, map.hero_spawn(self.enemy.team))
        {
            self.enemy.face(map.spawn_heading(self.enemy.team));
            self.bot_aim_direction = self.enemy.facing;
            self.bot = bot::Bot::default();
            self.events.push(SimEvent::HeroRespawned(self.enemy.team));
        }
        if self
            .hero
            .update_respawn(self.time, map.hero_spawn(self.hero.team))
        {
            self.events.push(SimEvent::HeroRespawned(self.hero.team));
        }
        self.outcome = if self.gale_core <= 0.0 {
            MatchOutcome::TideVictory
        } else if self.tide_core <= 0.0 {
            MatchOutcome::GaleVictory
        } else {
            MatchOutcome::InProgress
        };
    }

    pub fn basic_windup(&self, team: Team, seconds_before_tick: f32) -> Option<BasicWindupView> {
        let attack = if team == self.hero.team {
            self.pending_attack.as_ref()
        } else {
            self.bot_attack.as_ref()
        }?;
        let remaining = attack.remaining + seconds_before_tick.max(0.0);
        Some(BasicWindupView {
            direction: attack.direction,
            progress: 1.0 - (remaining / attack.duration).clamp(0.0, 1.0),
        })
    }

    fn advance_basic_attack(&mut self, team: Team, dt: f32) {
        let is_player = team == self.hero.team;
        let (actor, pending) = if is_player {
            (&self.hero, &mut self.pending_attack)
        } else {
            (&self.enemy, &mut self.bot_attack)
        };
        if !actor.is_alive() {
            if pending.take().is_some() {
                self.events.push(SimEvent::AttackCanceled {
                    source: actor.combatant(),
                });
            }
            return;
        }
        if let Some(direction) = AttackWindup::advance(pending, dt) {
            self.release_attack(team, direction);
        }
    }

    fn release_attack(&mut self, team: Team, direction: Vec3) {
        let is_player = team == self.hero.team;
        let shortcut_active = self.shortcut_active();
        let (attacker, defender) = if is_player {
            (&self.hero, &mut self.enemy)
        } else {
            (&self.enemy, &mut self.hero)
        };
        self.events.push(SimEvent::AttackReleased {
            source: attacker.combatant(),
            position: attacker.position,
        });
        if attacker.definition.id != HeroId::Brann {
            self.bolts.push(Bolt::basic(attacker, direction));
            return;
        }
        let origin = attacker.position;
        let killer = attacker.combatant();

        let minions = self
            .waves
            .units
            .iter()
            .enumerate()
            .filter(|(_, unit)| unit.team != team && unit.health > 0.0)
            .map(|(i, unit)| (BasicTarget::Minion(i), unit.position));
        let hero = defender
            .is_alive()
            .then_some((BasicTarget::Hero, defender.position));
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
        let target = hero
            .into_iter()
            .chain(minions)
            .chain(towers)
            .chain([core])
            .filter_map(|(target, position)| {
                let offset = position - attacker.position;
                let distance = offset.length();
                (distance <= attacker.definition.attack_range
                    && offset.normalize_or_zero().dot(direction) >= 0.35)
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
            let damage = attacker.definition.attack_damage;
            match target {
                BasicTarget::Hero => defender.receive_hit(killer, damage, &mut self.events),
                BasicTarget::Minion(i) => {
                    self.waves.units[i].receive_hit(killer, damage, &mut self.events)
                }
                BasicTarget::Tower(i) => {
                    self.towers[i].receive_hit(killer, damage, &mut self.events)
                }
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
        self.bolts.iter().map(|bolt| ProjectileFrame {
            previous: bolt.previous.to_array(),
            position: bolt.position.to_array(),
            direction: bolt.direction.to_array(),
            team: bolt.team,
        })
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
        self.shockwaves.retain_mut(|wave| {
            wave.step(
                dt,
                self.map,
                self.anchor.is_open(),
                &mut self.enemy,
                &mut self.waves.units,
                &mut self.events,
            );
            wave.radius < wave.max_radius
        });
    }

    fn strike_hostile_units(&mut self, damage: f32, reaches: impl Fn(Hurtbox) -> bool) {
        let killer = self.hero.combatant();
        if self.enemy.is_alive() && reaches(self.enemy.hurtbox()) {
            self.enemy.receive_hit(killer, damage, &mut self.events);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                self.enemy.position,
            ));
        }
        for unit in self.waves.units.iter_mut().filter(|unit| {
            unit.team != self.hero.team && unit.is_alive() && reaches(unit.hurtbox())
        }) {
            unit.receive_hit(killer, damage, &mut self.events);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                unit.position,
            ));
        }
    }

    fn advance_zones(&mut self, dt: f32) {
        let killer = self.hero.combatant();
        let bridge = self.shortcut_active();
        let map = self.map;
        self.zones.retain_mut(|zone| {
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
                if self.enemy.health > 0.0 && zone.reaches(map, self.enemy.position - Vec3::Y, bridge) {
                    if zone.kind == ZoneKind::Storm {
                        self.enemy.receive_hit(killer, zone.damage, &mut self.events);
                    } else if !self.enemy.statuses.iter().any(|status| matches!(status, StatusEffect::Slowed { multiplier, remaining } if *multiplier <= 0.45 && *remaining >= 0.5)) {
                        self.enemy.statuses.push(StatusEffect::Slowed { multiplier: 0.45, remaining: 0.6 });
                    }
                }
                for unit in self.waves.units.iter_mut().filter(|unit| unit.team != self.hero.team && unit.is_alive() && zone.reaches(map, unit.position - Vec3::Y * MINION_RADIUS, bridge)) {
                    if zone.kind == ZoneKind::Storm {
                        unit.receive_hit(killer, zone.damage, &mut self.events);
                    } else {
                        unit.slow_remaining = unit.slow_remaining.max(0.6);
                    }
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
        core_protected(&self.towers, team)
    }

    fn enemy_core_center(&self) -> Vec3 {
        self.map.core_position(self.hero.team.opponent()) + Vec3::Y * CORE_RADIUS
    }

    pub fn shortcut_active(&self) -> bool {
        self.anchor.is_open()
            || self.map.on_bridge(self.hero.position)
            || self.map.on_bridge(self.enemy.position)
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
        consider(
            contact(&self.enemy),
            TargetVitals {
                kind: TargetKind::Hero,
                health: self.enemy.health,
                max_health: self.enemy.definition.health,
            },
        );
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
        let core = self.enemy_core_center();
        if self.gale_core > 0.0 {
            consider(
                unit_hit_fraction(start, end, core, core, CORE_RADIUS),
                TargetVitals {
                    kind: TargetKind::Core {
                        protected: self.core_is_protected(self.hero.team.opponent()),
                    },
                    health: self.gale_core,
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
        let map = self.map;
        let order = self.bot.decide(
            self.time,
            map,
            self.anchor,
            &self.enemy,
            &self.hero,
            &self.waves.units,
        );
        let team = self.enemy.team;
        match order {
            bot::Order::Move(offset) => {
                let direction = offset.to_array();
                let step = 4.2 * dt;
                self.apply_hero_command(team, MatchCommand::Face { direction }, step);
                self.apply_hero_command(team, MatchCommand::Move { direction }, step);
            }
            bot::Order::Shoot(offset) => {
                let direction = offset.to_array();
                self.apply_hero_command(team, MatchCommand::Face { direction }, 0.0);
                if self.apply_hero_command(team, MatchCommand::Aim { direction }, 0.0) {
                    self.apply_hero_command(team, MatchCommand::BasicAttack, 0.0);
                }
            }
            bot::Order::Wait => {}
        }
    }

    fn advance_bolts(&mut self, dt: f32, enemy_start: Vec3) {
        let map = self.map;
        let shortcut_active = self.shortcut_active();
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
            let (opponent, start) = if target_team == self.enemy.team {
                (&mut self.enemy, enemy_start)
            } else {
                let start = self.hero.position;
                (&mut self.hero, start)
            };
            let wall = map.sphere_cast_in_match(bolt.position.to_array(), end.to_array(), BOLT_RADIUS, shortcut_active);
            loop {
            let hero = if bolt.effect.can_hit_hero() {
                opponent.swept_hit(bolt.team, bolt.position, end, start, fraction)
            } else {
                None
            };
            let minions = self
                .waves
                .units
                .iter()
                .enumerate()
                .filter(|(_, unit)| bolt.effect.can_hit_minion(unit.id))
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
            let core_hit = unit_hit_fraction(bolt.position, end, core, core, CORE_RADIUS);
            let towers = self
                .towers
                .iter()
                .enumerate()
                .filter(|(_, tower)| tower.team == target_team && tower.health > 0.0)
                .filter_map(|(i, tower)| {
                    tower.swept_hit(bolt.team, bolt.position, end, tower.position, 1.0)
                    .map(|hit| (hit, BasicTarget::Tower(i)))
                });
            let target = hero
                .map(|hit| (hit, BasicTarget::Hero))
                .into_iter()
                .chain(minions)
                .chain(towers)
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
                    BasicTarget::Hero => {
                        opponent.receive_hit_at(bolt.source, bolt.damage, tick_fraction, &mut self.events);
                        match &mut bolt.effect {
                            BoltEffect::Pierce { hit_hero, .. } => {
                                *hit_hero = true;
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
                if !matches!(&bolt.effect, BoltEffect::Pierce { hit_hero, hit_minions } if *hit_hero || !hit_minions.is_empty()) {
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

    fn rank_up(&mut self, ability: AbilityId) -> bool {
        if !self.hero.can_rank_up(ability) {
            return false;
        }
        let Some(index) = self.hero.ability_index(ability) else {
            return false;
        };
        let state = &mut self.hero.ability_states[index];
        self.hero.skill_points -= 1;
        state.rank += 1;
        self.events.push(SimEvent::AbilityRanked(ability));
        true
    }

    fn defend_attacked_heroes(&mut self, first_event: usize) {
        for event in &self.events[first_event..] {
            if let SimEvent::Damage(damage) = *event
                && let Combatant::Hero { team, .. } = damage.source
            {
                let attacker = if self.hero.team == team {
                    &self.hero
                } else {
                    &self.enemy
                };
                if attacker.is_alive() {
                    self.waves.defend_hero(self.map, damage, attacker.position);
                }
            }
        }
    }
}

impl CombatBody for HeroState {
    fn facing(&self) -> Vec3 {
        self.facing
    }

    fn combatant(&self) -> Combatant {
        Combatant::Hero {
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

    fn update_respawn(&mut self, now: f32, spawn: Vec3) -> bool {
        if self.is_alive() {
            return false;
        }
        let deadline = *self.respawn_at.get_or_insert(now + HERO_RESPAWN_SECONDS);
        if now < deadline {
            return false;
        }
        self.respawn_at = None;
        self.health = self.definition.health;
        self.mana = self.definition.mana;
        self.position = spawn;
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

    fn speed_multiplier(&self) -> f32 {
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
