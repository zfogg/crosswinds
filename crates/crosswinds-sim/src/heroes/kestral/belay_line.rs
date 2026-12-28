//! Kestral's primary skill: Belay Line (wall zip + vault, cover yank, hero clash).

use glam::Vec3;
use parry3d::shape::Ball;

use super::KestralTransition;
use crate::{
    AbilityId, AbilityMeta, AbilityReach, CombatBody, Damageable, HERO_CAPSULE_RADIUS,
    HeroInstanceId, MatchState, SimEvent, SkillShape, TerrainImpulseSource,
    physics::{
        cast_fraction,
        locomotion::{BodyDash, BodyDashKind, BodyInteraction},
    },
};

const BELAY_RANGE: f32 = 16.0;
const BELAY_ZIP_SPEED: f32 = 26.0;
const BELAY_VAULT_DISTANCE: f32 = 4.5;
const BELAY_HERO_DAMAGE: f32 = 35.0;
const BELAY_HERO_PULL: f32 = 3.0;
const BELAY_SCENERY_PULL: f32 = 2.4;

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::KestralBelayLine,
    telemetry_name: "kestral_belay_line",
    metric_name: "kestral_belay_line",
    metric_index: 16,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::GrappleLine, "16 m"),
    tooltip: "Snap a taut 16m line to zip off walls, yank loose cover, or clash blades-first into a foe.",
    sound_cue: 16,
};

#[derive(Debug)]
pub(crate) struct BelayZip {
    owner: HeroInstanceId,
    anchor: Vec3,
    vault_dir: Vec3,
    vaulting: bool,
    vault_remaining: f32,
}

impl MatchState {
    pub fn is_belay_zipping(&self, owner: HeroInstanceId) -> bool {
        self.body_dashes
            .iter()
            .any(|dash| dash.owner == owner && matches!(dash.kind, BodyDashKind::BelayZip(_)))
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

        let terrain_t =
            self.map
                .sphere_cast_in_match(origin.to_array(), end.to_array(), 0.14, shortcut_active);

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
}
