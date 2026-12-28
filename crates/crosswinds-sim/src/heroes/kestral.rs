//! Server-authoritative simulation for Kestral, the Rig-Dancer.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, CollisionFootprint, CombatBody, Combatant, Damageable, DeployedZone,
    HERO_CAPSULE_RADIUS, HeroId, HeroInstanceId, HorizontalCollider, MINION_RADIUS, MatchState,
    PushableKind, SimEvent, Slowable, Team, TerrainImpulseSource, ZoneBehavior, concealment_bushes,
    physics::{
        cast_fraction,
        collision::GroundedBody,
        locomotion::{BodyDash, BodyDashKind, BodyInteraction},
    },
};
use parry3d::shape::Ball;

pub const MOORING_RADIUS: f32 = 6.5;
pub const MOORING_CAPSTAN_RADIUS: f32 = 0.42;
const MOORING_DURATION: f32 = 7.5;
const MOORING_HEALTH: f32 = 220.0;
const MOORING_SNAP_DAMAGE: f32 = 50.0;
const MOORING_SNAP_COOLDOWN: f32 = 2.0;

const BELAY_RANGE: f32 = 16.0;
const BELAY_ZIP_SPEED: f32 = 26.0;
const BELAY_VAULT_DISTANCE: f32 = 4.5;
const BELAY_HERO_DAMAGE: f32 = 35.0;
const BELAY_HERO_PULL: f32 = 3.0;
const BELAY_SCENERY_PULL: f32 = 2.4;

const CROSS_CUT_RANGE: f32 = 3.8;
const CROSS_CUT_DAMAGE: f32 = 55.0;
const CROSS_CUT_COOLDOWN_REFUND: f32 = 0.5;
const WALL_SPARK_RANGE: f32 = 9.0;
const WALL_SPARK_SPEED: f32 = 20.0;
const WALL_SPARK_DAMAGE: f32 = 40.0;

const LEEWARD_VAULT_DISTANCE: f32 = 7.5;
const AMBUSH_LASH_BONUS_DAMAGE: f32 = 25.0;
const AMBUSH_LASH_LUNGE: f32 = 1.6;
const ELEVATION_DROP_THRESHOLD: f32 = 0.9;

#[derive(Clone, Copy, Debug, Default)]
pub struct KestralState {
    pub ambush_lash_ready: bool,
    pub cadence_reset_at: f32,
    pub was_in_bush: bool,
    pub highest_y: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum KestralTransition {
    AmbushPrimed,
    BelayZipStarted,
    BelayVaulted,
    BelayYankedCover,
    BelayClashed,
    CrossCutWallSpark,
    LeewardCoverVault,
    LeewardBushSlip,
    MooringPlanted,
    MooringLineSnapped,
    MooringTethered,
    MooringDestroyed,
}

#[derive(Debug)]
pub(crate) struct BelayZip {
    owner: HeroInstanceId,
    anchor: Vec3,
    vault_dir: Vec3,
    vaulting: bool,
    vault_remaining: f32,
}

#[derive(Debug)]
pub(crate) struct WallSpark {
    owner: HeroInstanceId,
    team: Team,
    position: Vec3,
    direction: Vec3,
    remaining_distance: f32,
    damage: f32,
    hit_heroes: Vec<HeroInstanceId>,
    hit_minions: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct TempestMooringBehavior {
    snapped_until: Vec<(HeroInstanceId, f32)>,
}

impl ZoneBehavior for TempestMooringBehavior {
    fn prop_radius(&self) -> f32 {
        MOORING_CAPSTAN_RADIUS
    }

    fn prop_height(&self) -> f32 {
        2.0
    }

    fn destroyed_event(&self) -> SimEvent {
        SimEvent::Kestral(KestralTransition::MooringDestroyed)
    }

    fn skill_source(&self) -> Option<crate::SkillId> {
        Some(crate::SkillId::KestralTempestMooring)
    }
}

pub type TempestMooring = DeployedZone<TempestMooringBehavior>;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TempestMooringFrame {
    pub owner: u8,
    pub team: Team,
    pub center: [f32; 3],
    pub radius: f32,
    pub health: f32,
    pub max_health: f32,
    pub remaining: f32,
}

impl TempestMooring {
    pub fn frame(&self) -> TempestMooringFrame {
        TempestMooringFrame {
            owner: self.owner.0,
            team: self.team,
            center: self.center.to_array(),
            radius: self.radius,
            health: self.health,
            max_health: self.max_health,
            remaining: self.remaining,
        }
    }

    pub fn from_frame(frame: TempestMooringFrame) -> Self {
        DeployedZone {
            id: 0,
            owner: HeroInstanceId(frame.owner),
            team: frame.team,
            center: Vec3::from_array(frame.center),
            radius: frame.radius,
            health: frame.health,
            max_health: frame.max_health,
            remaining: frame.remaining,
            behavior: TempestMooringBehavior {
                snapped_until: Vec::new(),
            },
        }
    }
}

impl MatchState {
    pub fn tempest_moorings(&self) -> &[TempestMooring] {
        &self.tempest_moorings
    }

    pub fn can_scout_tempest_mooring(&self, team: Team, zone: &TempestMooring) -> bool {
        self.can_scout_ground_area(team, zone)
    }

    /// Validate the entire snapshot before replacing any visible mooring state.
    pub fn set_replica_tempest_moorings(&mut self, frames: &[TempestMooringFrame]) -> bool {
        if frames.len() > crate::CAMPAIGN_TEAM_SIZE * 2 {
            return false;
        }
        let mut owners = std::collections::HashSet::new();
        let mut moorings = Vec::with_capacity(frames.len());
        for frame in frames {
            let owner = HeroInstanceId(frame.owner);
            let center = Vec3::from_array(frame.center);
            if !owners.insert(owner)
                || owner.team_role().is_none_or(|(team, _)| team != frame.team)
                || !center.is_finite()
                || !frame.radius.is_finite()
                || frame.radius <= 0.0
                || frame.radius > MOORING_RADIUS * 1.5
                || !frame.max_health.is_finite()
                || frame.max_health <= 0.0
                || frame.max_health > MOORING_HEALTH * 4.0
                || !frame.health.is_finite()
                || frame.health <= 0.0
                || frame.health > frame.max_health
                || !frame.remaining.is_finite()
                || frame.remaining <= 0.0
                || frame.remaining > MOORING_DURATION
            {
                return false;
            }
            moorings.push(TempestMooring::from_frame(*frame));
        }
        self.tempest_moorings = moorings;
        true
    }

    pub fn is_belay_zipping(&self, owner: HeroInstanceId) -> bool {
        self.body_dashes
            .iter()
            .any(|dash| dash.owner == owner && matches!(dash.kind, BodyDashKind::BelayZip(_)))
    }

    pub(crate) fn step_kestral(&mut self, dt: f32) {
        self.update_kestral_passives();
        self.step_wall_sparks(dt);
        self.step_tempest_moorings(dt);
    }

    fn update_kestral_passives(&mut self) {
        let now = self.time;
        let ids: Vec<HeroInstanceId> = self
            .heroes()
            .filter(|hero| hero.definition.id == HeroId::Kestral)
            .map(|hero| hero.instance)
            .collect();
        for id in ids {
            let Some(hero) = self.hero_instance(id) else {
                continue;
            };
            if !hero.is_alive() {
                if let Some(hero) = self.hero_instance_mut(id) {
                    let y = hero.position.y;
                    if let Some(kestral) = hero.kestral_state_mut() {
                        kestral.ambush_lash_ready = false;
                        kestral.was_in_bush = false;
                        kestral.highest_y = y;
                    }
                }
                continue;
            }
            let pos = hero.position;
            let in_bush = concealment_bushes(&self.map).any(|bush| bush.contains(pos));
            let mut primed = false;
            if let Some(hero) = self.hero_instance_mut(id)
                && let Some(kestral) = hero.kestral_state_mut()
            {
                if !kestral.was_in_bush && in_bush {
                    kestral.ambush_lash_ready = true;
                    primed = true;
                }
                kestral.was_in_bush = in_bush;
                if pos.y > kestral.highest_y {
                    kestral.highest_y = pos.y;
                } else if kestral.highest_y - pos.y >= ELEVATION_DROP_THRESHOLD {
                    kestral.ambush_lash_ready = true;
                    kestral.highest_y = pos.y;
                    primed = true;
                }
                if now >= kestral.cadence_reset_at && kestral.cadence_reset_at > 0.0 {
                    kestral.cadence_reset_at = 0.0;
                    hero.attack_serial = 0;
                }
            }
            if primed {
                self.events
                    .push(SimEvent::Kestral(KestralTransition::AmbushPrimed));
            }
        }
    }

    pub(crate) fn cast_belay_line(&mut self, id: HeroInstanceId, direction: Vec3, power: f32) {
        let Some(hero) = self.hero_instance(id).filter(|hero| hero.is_alive()) else {
            return;
        };
        let origin = hero.position;
        let team = hero.team;
        let killer = hero.combatant();
        let dir = direction.with_y(0.0).try_normalize().unwrap_or(hero.facing);
        let end = origin + dir * BELAY_RANGE;
        let shortcut_active = self.shortcut_active();

        let terrain_t = self.map.sphere_cast_with_bridges(
            origin.to_array(),
            end.to_array(),
            0.14,
            shortcut_active,
            self.secondary_shortcut_active(),
        );

        let wall_hit = self
            .pushable_walls
            .iter()
            .filter_map(|wall| {
                let t = wall.sphere_cast(origin, end, 0.14)?;
                Some((t, wall.id(), wall.is_sliding()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));

        let hero_hit = self
            .heroes()
            .filter(|other| Damageable::can_be_damaged_by(*other, team))
            .filter_map(|other| {
                let t = cast_fraction(
                    origin,
                    end - origin,
                    &Ball::new(0.18),
                    other.position,
                    &Ball::new(HERO_CAPSULE_RADIUS),
                )?;
                Some((t, other.instance))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));

        let best_wall_t = wall_hit.map_or(f32::INFINITY, |hit| hit.0);
        let best_hero_t = hero_hit.map_or(f32::INFINITY, |hit| hit.0);
        let best_terrain_t = terrain_t.unwrap_or(f32::INFINITY);

        if best_hero_t <= best_wall_t && best_hero_t <= best_terrain_t && best_hero_t.is_finite() {
            let target_id = hero_hit.unwrap().1;
            let target_pos = self
                .hero_instance(target_id)
                .map(|h| h.position)
                .unwrap_or(end);
            let mut events = std::mem::take(&mut self.events);
            if let Some(target) = self.hero_instance_mut(target_id) {
                target.receive_ability_hit(
                    killer,
                    BELAY_HERO_DAMAGE * power,
                    AbilityId::KestralBelayLine,
                    &mut events,
                );
            }
            self.events = events;
            self.pull_hero(target_id, origin, BELAY_HERO_PULL);
            self.pull_hero(id, target_pos, BELAY_HERO_PULL * 0.75);
            self.events
                .push(SimEvent::Kestral(KestralTransition::BelayClashed));
            return;
        }

        if best_wall_t <= best_terrain_t && best_wall_t.is_finite() {
            let (_, wall_id, is_sliding) = wall_hit.unwrap();
            if is_sliding {
                if self.pull_movable(
                    wall_id,
                    origin,
                    Some(team),
                    TerrainImpulseSource::Ability(AbilityId::KestralBelayLine),
                    BELAY_SCENERY_PULL,
                ) {
                    self.events
                        .push(SimEvent::Kestral(KestralTransition::BelayYankedCover));
                }
                return;
            }
            let anchor = origin.lerp(end, best_wall_t);
            self.body_dashes.push(BodyDash {
                owner: id,
                kind: BodyDashKind::BelayZip(BelayZip {
                    owner: id,
                    anchor,
                    vault_dir: dir,
                    vaulting: false,
                    vault_remaining: BELAY_VAULT_DISTANCE,
                }),
            });
            self.events
                .push(SimEvent::Kestral(KestralTransition::BelayZipStarted));
            return;
        }

        if best_terrain_t.is_finite() {
            let anchor = origin.lerp(end, best_terrain_t);
            self.body_dashes.push(BodyDash {
                owner: id,
                kind: BodyDashKind::BelayZip(BelayZip {
                    owner: id,
                    anchor,
                    vault_dir: dir,
                    vaulting: false,
                    vault_remaining: BELAY_VAULT_DISTANCE,
                }),
            });
            self.events
                .push(SimEvent::Kestral(KestralTransition::BelayZipStarted));
        }
    }

    pub(crate) fn step_belay_zip(&mut self, mut zip: BelayZip, dt: f32) -> Option<BelayZip> {
        let hero = self.hero_instance(zip.owner).filter(|h| h.is_alive())?;
        if !zip.vaulting {
            let to_anchor = (zip.anchor - hero.position).with_y(0.0);
            let dist = to_anchor.length();
            if dist <= 1.15 {
                zip.vaulting = true;
                let vault_dir = hero
                    .movement_intent
                    .with_y(0.0)
                    .try_normalize()
                    .unwrap_or(zip.vault_dir);
                zip.vault_dir = vault_dir;
                if let Some(kestral) = self
                    .hero_instance_mut(zip.owner)
                    .and_then(|hero| hero.kestral_state_mut())
                {
                    kestral.ambush_lash_ready = true;
                }
                self.events
                    .push(SimEvent::Kestral(KestralTransition::BelayVaulted));
                return Some(zip);
            }
            let step_len = (BELAY_ZIP_SPEED * dt).min(dist);
            let step = (to_anchor / dist) * step_len;
            let next = self.hero_motion(hero, step, false, BodyInteraction::Block);
            if next.distance_squared(hero.position) <= 0.0001 {
                zip.vaulting = true;
                if let Some(kestral) = self
                    .hero_instance_mut(zip.owner)
                    .and_then(|hero| hero.kestral_state_mut())
                {
                    kestral.ambush_lash_ready = true;
                }
                self.events
                    .push(SimEvent::Kestral(KestralTransition::BelayVaulted));
            } else if let Some(hero_mut) = self.hero_instance_mut(zip.owner) {
                hero_mut.position = next;
            }
            Some(zip)
        } else {
            let step_len = (18.0 * dt).min(zip.vault_remaining);
            if step_len <= 0.001 {
                return None;
            }
            let step = zip.vault_dir * step_len;
            let next = self.hero_motion(hero, step, true, BodyInteraction::Block);
            let moved = next.distance(hero.position);
            if let Some(hero_mut) = self.hero_instance_mut(zip.owner) {
                hero_mut.position = next;
            }
            zip.vault_remaining -= step_len;
            (moved > 0.001 && zip.vault_remaining > 0.01).then_some(zip)
        }
    }

    pub(crate) fn cast_cross_cut(&mut self, id: HeroInstanceId, direction: Vec3, power: f32) {
        let Some(hero) = self.hero_instance(id).filter(|hero| hero.is_alive()) else {
            return;
        };
        let origin = hero.position;
        let team = hero.team;
        let killer = hero.combatant();
        let dir = direction.with_y(0.0).try_normalize().unwrap_or(hero.facing);
        if let Some(hero_mut) = self.hero_instance_mut(id) {
            hero_mut.attack_cooldown = 0.0;
        }
        let damage = CROSS_CUT_DAMAGE * power;

        let target_heroes: Vec<HeroInstanceId> = self
            .heroes()
            .filter(|other| {
                Damageable::can_be_damaged_by(*other, team)
                    && (other.position - origin).with_y(0.0).length() <= CROSS_CUT_RANGE
                    && (other.position - origin)
                        .with_y(0.0)
                        .normalize_or_zero()
                        .dot(dir)
                        >= 0.10
            })
            .map(|other| other.instance)
            .collect();
        for target_id in target_heroes {
            let mut events = std::mem::take(&mut self.events);
            if let Some(target) = self.hero_instance_mut(target_id) {
                target.receive_ability_hit(killer, damage, AbilityId::KestralCrossCut, &mut events);
            }
            self.events = events;
        }

        let mut events = std::mem::take(&mut self.events);
        for unit in &mut self.waves.units {
            if Damageable::can_be_damaged_by(unit, team)
                && (unit.position - origin).with_y(0.0).length() <= CROSS_CUT_RANGE
                && (unit.position - origin)
                    .with_y(0.0)
                    .normalize_or_zero()
                    .dot(dir)
                    >= 0.10
            {
                unit.receive_ability_hit(killer, damage, AbilityId::KestralCrossCut, &mut events);
            }
        }
        for camp in &mut self.jungle.camps {
            for unit in &mut camp.units {
                if Damageable::can_be_damaged_by(unit, team)
                    && (unit.position - origin).with_y(0.0).length() <= CROSS_CUT_RANGE
                    && (unit.position - origin)
                        .with_y(0.0)
                        .normalize_or_zero()
                        .dot(dir)
                        >= 0.10
                {
                    unit.receive_ability_hit(
                        killer,
                        damage,
                        AbilityId::KestralCrossCut,
                        &mut events,
                    );
                }
            }
        }
        self.events = events;

        // Wall-Spark check: probe the slash arc against terrain or movable cover.
        let probe_end = origin + dir * CROSS_CUT_RANGE;
        let wall_contact = self
            .pushable_walls
            .iter()
            .filter_map(|wall| wall.sphere_contact(origin, probe_end, 0.15))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let terrain_contact = self
            .map
            .sphere_cast_with_bridges(
                origin.to_array(),
                probe_end.to_array(),
                0.15,
                self.shortcut_active(),
                self.secondary_shortcut_active(),
            )
            .map(|t| {
                let hit_pos = origin.lerp(probe_end, t);
                let normal = (-dir).with_y(0.0).normalize_or(Vec3::Z);
                (t, normal, hit_pos)
            });

        let spark_spawn = match (wall_contact, terrain_contact) {
            (Some((wt, wn)), Some((tt, tn, tp))) => {
                if wt <= tt {
                    Some((
                        origin.lerp(probe_end, wt),
                        wn.with_y(0.0).normalize_or(-dir),
                    ))
                } else {
                    Some((tp, tn))
                }
            }
            (Some((wt, wn)), None) => Some((
                origin.lerp(probe_end, wt),
                wn.with_y(0.0).normalize_or(-dir),
            )),
            (None, Some((_, tn, tp))) => Some((tp, tn)),
            (None, None) => None,
        };

        if let Some((spark_pos, spark_dir)) = spark_spawn {
            self.wall_sparks.push(WallSpark {
                owner: id,
                team,
                position: spark_pos,
                direction: spark_dir,
                remaining_distance: WALL_SPARK_RANGE,
                damage: WALL_SPARK_DAMAGE * power,
                hit_heroes: Vec::new(),
                hit_minions: Vec::new(),
            });
            self.events
                .push(SimEvent::Kestral(KestralTransition::CrossCutWallSpark));
        }
    }

    fn step_wall_sparks(&mut self, dt: f32) {
        let sparks = std::mem::take(&mut self.wall_sparks);
        let mut active = Vec::with_capacity(sparks.len());
        for mut spark in sparks {
            let step = (WALL_SPARK_SPEED * dt).min(spark.remaining_distance);
            if step <= 0.001 {
                continue;
            }
            let next_pos = spark.position + spark.direction * step;
            spark.remaining_distance -= step;
            let killer = Combatant::Hero {
                id: spark.owner,
                team: spark.team,
                hero: HeroId::Kestral,
            };

            let hit_heroes: Vec<HeroInstanceId> = self
                .heroes()
                .filter(|other| {
                    Damageable::can_be_damaged_by(*other, spark.team)
                        && !spark.hit_heroes.contains(&other.instance)
                        && (other.position - next_pos).with_y(0.0).length()
                            <= HERO_CAPSULE_RADIUS + 0.85
                })
                .map(|other| other.instance)
                .collect();
            for target_id in hit_heroes {
                spark.hit_heroes.push(target_id);
                let mut events = std::mem::take(&mut self.events);
                if let Some(target) = self.hero_instance_mut(target_id) {
                    target.receive_ability_hit(
                        killer,
                        spark.damage,
                        AbilityId::KestralCrossCut,
                        &mut events,
                    );
                }
                self.events = events;
            }

            let mut events = std::mem::take(&mut self.events);
            for unit in &mut self.waves.units {
                if Damageable::can_be_damaged_by(unit, spark.team)
                    && !spark.hit_minions.contains(&unit.id)
                    && (unit.position - next_pos).with_y(0.0).length() <= MINION_RADIUS + 0.85
                {
                    spark.hit_minions.push(unit.id);
                    unit.receive_ability_hit(
                        killer,
                        spark.damage,
                        AbilityId::KestralCrossCut,
                        &mut events,
                    );
                }
            }
            self.events = events;

            spark.position = next_pos;
            if spark.remaining_distance > 0.01 {
                active.push(spark);
            }
        }
        self.wall_sparks = active;
    }

    pub(crate) fn cast_leeward_vault(&mut self, id: HeroInstanceId, direction: Vec3) {
        let Some(hero) = self.hero_instance(id).filter(|hero| hero.is_alive()) else {
            return;
        };
        let dir = hero
            .movement_intent
            .with_y(0.0)
            .try_normalize()
            .or_else(|| direction.with_y(0.0).try_normalize())
            .unwrap_or(hero.facing);
        let step = dir * LEEWARD_VAULT_DISTANCE;
        let mover = CollisionFootprint::hero(hero.definition.id, hero.position, hero.facing);

        // Allow vaulting cleanly over waist-high movable cover (planter, hollow log, cart, screen).
        let vaulted_cover = self.pushable_walls.iter().any(|wall| {
            matches!(
                wall.kind(),
                PushableKind::Planter
                    | PushableKind::HollowLog
                    | PushableKind::CourierCart
                    | PushableKind::CargoCrate
                    | PushableKind::FoldingScreen
            ) && wall
                .sphere_cast(hero.position, hero.position + step, HERO_CAPSULE_RADIUS)
                .is_some()
        });

        let end = if vaulted_cover {
            let blockers = self
                .blockers()
                .filter_map(|(target, footprint)| match target {
                    crate::physics::locomotion::PushTarget::Combatant(actor)
                        if actor == hero.combatant() =>
                    {
                        None
                    }
                    crate::physics::locomotion::PushTarget::Wall(idx)
                        if matches!(
                            self.pushable_walls[idx].kind(),
                            PushableKind::Planter
                                | PushableKind::HollowLog
                                | PushableKind::CourierCart
                                | PushableKind::CargoCrate
                                | PushableKind::FoldingScreen
                        ) =>
                    {
                        None
                    }
                    _ => Some(footprint),
                });
            let candidate = self.map.move_with_bodies_and_bridges(
                mover,
                step,
                false,
                self.shortcut_active(),
                self.secondary_shortcut_active(),
                GroundedBody::Hero,
                BodyInteraction::Block,
                blockers,
            );
            let overlaps_cover = self.pushable_walls.iter().any(|wall| {
                wall.collision_footprint()
                    .is_some_and(|box_fp| mover.at(candidate).overlaps(box_fp))
            });
            if overlaps_cover {
                self.hero_motion(hero, step, true, BodyInteraction::Block)
            } else {
                candidate
            }
        } else {
            self.hero_motion(hero, step, true, BodyInteraction::Block)
        };

        let in_bush = concealment_bushes(&self.map).any(|bush| bush.contains(end));
        if let Some(hero_mut) = self.hero_instance_mut(id) {
            hero_mut.position = end;
            hero_mut.facing = dir;
            if vaulted_cover && let Some(kestral) = hero_mut.kestral_state_mut() {
                kestral.ambush_lash_ready = true;
            }
            if in_bush {
                if let Some(kestral) = hero_mut.kestral_state_mut() {
                    kestral.ambush_lash_ready = true;
                }
                hero_mut.statuses.push(crate::StatusEffect::Haste {
                    multiplier: 1.30,
                    remaining: 1.5,
                });
            }
        }
        if vaulted_cover {
            self.events
                .push(SimEvent::Kestral(KestralTransition::LeewardCoverVault));
        }
        if in_bush {
            self.events
                .push(SimEvent::Kestral(KestralTransition::LeewardBushSlip));
        }
    }

    pub(crate) fn plant_tempest_mooring(
        &mut self,
        owner: HeroInstanceId,
        center: Vec3,
        power: f32,
    ) -> bool {
        let Some(hero) = self.hero_instance(owner).filter(|hero| hero.is_alive()) else {
            return false;
        };
        let team = hero.team;
        let max_health = MOORING_HEALTH * power;
        self.tempest_moorings.retain(|zone| zone.owner != owner);
        let mut zone = DeployedZone::new(
            owner,
            team,
            center,
            MOORING_RADIUS,
            max_health,
            MOORING_DURATION,
            TempestMooringBehavior {
                snapped_until: Vec::new(),
            },
        );
        zone.id = self.alloc_effect_id();
        self.tempest_moorings.push(zone);
        self.events
            .push(SimEvent::Kestral(KestralTransition::MooringPlanted));
        true
    }

    fn step_tempest_moorings(&mut self, dt: f32) {
        let now = self.time;
        let mut moorings = std::mem::take(&mut self.tempest_moorings);
        moorings.retain_mut(|zone| {
            zone.remaining -= dt;
            if zone.health <= 0.0 {
                self.events
                    .push(SimEvent::Kestral(KestralTransition::MooringDestroyed));
                return false;
            }
            if zone.remaining <= 0.0 {
                return false;
            }
            zone.snapped_until.retain(|(_, until)| *until > now);
            let killer = Combatant::Hero {
                id: zone.owner,
                team: zone.team,
                hero: HeroId::Kestral,
            };
            let crossing: Vec<HeroInstanceId> = self
                .heroes()
                .filter(|hero| {
                    hero.team != zone.team
                        && hero.is_alive()
                        && !zone
                            .snapped_until
                            .iter()
                            .any(|(id, _)| *id == hero.instance)
                        && (hero.position - zone.center).with_y(0.0).length() >= zone.radius - 0.55
                        && (hero.position - zone.center).with_y(0.0).length() <= zone.radius + 0.75
                        && (hero.previous_position - zone.center).with_y(0.0).length()
                            <= zone.radius + 0.55
                })
                .map(|hero| hero.instance)
                .collect();
            for target_id in crossing {
                zone.snapped_until
                    .push((target_id, now + MOORING_SNAP_COOLDOWN));
                let mut events = std::mem::take(&mut self.events);
                if let Some(target) = self.hero_instance_mut(target_id) {
                    target.receive_ability_hit(
                        killer,
                        MOORING_SNAP_DAMAGE,
                        AbilityId::KestralTempestMooring,
                        &mut events,
                    );
                    target.apply_slow(0.50, 1.25);
                }
                self.events = events;
                self.events
                    .push(SimEvent::Kestral(KestralTransition::MooringLineSnapped));
            }
            true
        });
        self.tempest_moorings = moorings;
    }

    pub(crate) fn apply_kestral_melee_post_hit(
        &mut self,
        attacker_id: HeroInstanceId,
        target_hero: Option<HeroInstanceId>,
        direction: Vec3,
    ) {
        let Some(attacker) = self.hero_instance(attacker_id) else {
            return;
        };
        if attacker.definition.id != HeroId::Kestral {
            return;
        }
        let beat = attacker.attack_serial % 3;
        let ambush = attacker
            .kestral_state()
            .is_some_and(|kestral| kestral.ambush_lash_ready);
        let origin = attacker.position;
        let team = attacker.team;
        let killer = attacker.combatant();
        let in_mooring_center = self
            .tempest_moorings
            .iter()
            .find(|m| m.owner == attacker_id && m.is_active() && m.contains(origin))
            .map(|m| m.center);

        if ambush {
            let step = direction.with_y(0.0).normalize_or(attacker.facing) * AMBUSH_LASH_LUNGE;
            let next = self.hero_motion(attacker, step, false, BodyInteraction::Block);
            if let Some(hero_mut) = self.hero_instance_mut(attacker_id) {
                hero_mut.position = next;
            }
        }

        let now = self.time;
        if let Some(hero_mut) = self.hero_instance_mut(attacker_id) {
            if let Some(kestral) = hero_mut.kestral_state_mut() {
                kestral.ambush_lash_ready = false;
                kestral.cadence_reset_at = now + 4.0;
            }
            if in_mooring_center.is_some() {
                hero_mut.attack_cooldown *= 0.70;
            }
        }

        // Beat 1 (Backhand Sweep) cleaves nearby enemy minions/heroes in front.
        if beat == 1 {
            let cleave_damage = 35.0;
            let mut events = std::mem::take(&mut self.events);
            for unit in &mut self.waves.units {
                if Damageable::can_be_damaged_by(unit, team)
                    && (unit.position - origin).with_y(0.0).length() <= 3.3
                    && (unit.position - origin)
                        .with_y(0.0)
                        .normalize_or_zero()
                        .dot(direction)
                        >= 0.25
                {
                    unit.receive_hit(killer, cleave_damage, &mut events);
                }
            }
            self.events = events;
        }

        if let Some(target_id) = target_hero {
            // Refund 0.5s on Cross-Cut when hitting an enemy hero.
            if let Some(hero_mut) = self.hero_instance_mut(attacker_id)
                && let Some(idx) = hero_mut.ability_index(AbilityId::KestralCrossCut)
            {
                hero_mut.ability_states[idx].cooldown =
                    (hero_mut.ability_states[idx].cooldown - CROSS_CUT_COOLDOWN_REFUND).max(0.0);
            }

            let mut bonus = if beat == 2 { 15.0 } else { 0.0 };
            if ambush {
                bonus += AMBUSH_LASH_BONUS_DAMAGE;
            }
            let mut events = std::mem::take(&mut self.events);
            if let Some(target) = self.hero_instance_mut(target_id) {
                if bonus > 0.0 {
                    target.receive_hit(killer, bonus, &mut events);
                }
                if ambush {
                    target.apply_slow(0.65, 1.25);
                }
            }
            self.events = events;

            // Beat 2 (Riptide Finisher) inside Tempest Mooring tethers the enemy back toward center.
            if beat == 2
                && let Some(center) = in_mooring_center
            {
                let mut events = std::mem::take(&mut self.events);
                if let Some(target) = self.hero_instance_mut(target_id) {
                    target.receive_ability_hit(
                        killer,
                        30.0,
                        AbilityId::KestralTempestMooring,
                        &mut events,
                    );
                }
                self.events = events;
                self.pull_hero(target_id, center, 1.8);
                self.events
                    .push(SimEvent::Kestral(KestralTransition::MooringTethered));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_arena;

    #[test]
    fn set_replica_tempest_moorings_validates_bounds_and_uniqueness() {
        let mut game = MatchState::on_map(HeroId::Kestral, test_arena());
        let valid = TempestMooringFrame {
            owner: 0,
            team: Team::Tide,
            center: [1.0, 0.0, 2.0],
            radius: MOORING_RADIUS,
            health: MOORING_HEALTH,
            max_health: MOORING_HEALTH,
            remaining: MOORING_DURATION,
        };
        assert!(game.set_replica_tempest_moorings(&[valid]));
        assert_eq!(game.tempest_moorings().len(), 1);

        // Reject NaN center, wrong team for owner slot, duplicate owners, out-of-bounds health/remaining/radius
        let mut bad_nan = valid;
        bad_nan.center[0] = f32::NAN;
        assert!(!game.set_replica_tempest_moorings(&[bad_nan]));

        let mut wrong_team = valid;
        wrong_team.team = Team::Gale;
        assert!(!game.set_replica_tempest_moorings(&[wrong_team]));

        assert!(!game.set_replica_tempest_moorings(&[valid, valid]));

        let mut bad_health = valid;
        bad_health.health = bad_health.max_health + 1.0;
        assert!(!game.set_replica_tempest_moorings(&[bad_health]));

        let mut bad_remaining = valid;
        bad_remaining.remaining = MOORING_DURATION + 1.0;
        assert!(!game.set_replica_tempest_moorings(&[bad_remaining]));

        let mut bad_radius = valid;
        bad_radius.radius = 0.0;
        assert!(!game.set_replica_tempest_moorings(&[bad_radius]));

        // Previous valid state was preserved across rejected snapshots
        assert_eq!(game.tempest_moorings().len(), 1);
        assert!(game.set_replica_tempest_moorings(&[]));
        assert!(game.tempest_moorings().is_empty());
    }
}
