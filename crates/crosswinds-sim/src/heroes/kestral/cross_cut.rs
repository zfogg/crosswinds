//! Kestral's secondary skill: Cross-Cut (crescent slash + wall-spark rebound).

use glam::Vec3;

use super::KestralTransition;
use crate::{
    AbilityId, AbilityMeta, AbilityReach, CombatBody, Combatant, Damageable, HERO_CAPSULE_RADIUS,
    HeroId, HeroInstanceId, MINION_RADIUS, MatchState, SimEvent, SkillShape, Team,
};

const CROSS_CUT_RANGE: f32 = 3.8;
const CROSS_CUT_DAMAGE: f32 = 55.0;
pub(super) const CROSS_CUT_COOLDOWN_REFUND: f32 = 0.5;
const WALL_SPARK_RANGE: f32 = 9.0;
const WALL_SPARK_SPEED: f32 = 20.0;
const WALL_SPARK_DAMAGE: f32 = 40.0;

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::KestralCrossCut,
    telemetry_name: "kestral_cross_cut",
    metric_name: "kestral_cross_cut",
    metric_index: 17,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::ArcSlash, "3.8 m"),
    tooltip: "Reset your swing and carve a 3.8m crescent; blade sparks rebound cleanly off walls and cover.",
    sound_cue: 17,
};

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

impl MatchState {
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
            .sphere_cast_in_match(
                origin.to_array(),
                probe_end.to_array(),
                0.15,
                self.shortcut_active(),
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

    pub(super) fn step_wall_sparks(&mut self, dt: f32) {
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
}
