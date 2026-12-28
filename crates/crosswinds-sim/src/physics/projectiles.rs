use glam::Vec3;
use parry3d::shape::Ball;
use serde::{Deserialize, Serialize};

use super::cast_fraction;

use crate::{
    AbilityId, AttackOutcome, AttackResolution, Combatant, DamageKind, HeroInstanceId, Player,
    SimEvent, SkillId, Team, Terrain,
};

pub const BOLT_RADIUS: f32 = 0.096;
pub(crate) const BASIC_BOLT_SPEED: f32 = 30.0;
const MAX_TRACKED_SPEED: f32 = 10.0;
const ORB_TARGET_HEIGHT: f32 = 0.65;
const ORB_GRAVITY: f32 = 19.0;
const ORB_TRACE_STEP: f32 = 1.0 / 60.0;

pub(crate) fn tracked_velocity(displacement: Vec3, dt: f32) -> Vec3 {
    if dt <= 0.0 || displacement.length_squared() > (MAX_TRACKED_SPEED * dt).powi(2) {
        // Dashes and respawns are discontinuities, not movement to extrapolate.
        Vec3::ZERO
    } else {
        displacement / dt
    }
}

pub(crate) fn intercept(
    origin: Vec3,
    target: Vec3,
    velocity: Vec3,
    delay: f32,
    speed: f32,
) -> Vec3 {
    let offset_at_release = target + velocity * delay - origin;
    // At interception the distance to the target equals bolt speed times flight time.
    let speed_difference = speed.powi(2) - velocity.length_squared();
    let motion = offset_at_release.dot(velocity);
    let flight = (motion
        + (motion.powi(2) + speed_difference * offset_at_release.length_squared()).sqrt())
        / speed_difference;
    target + velocity * (delay + flight)
}

#[derive(Debug)]
pub(crate) struct Bolt {
    pub id: u32,
    pub team: Team,
    pub source: Combatant,
    pub position: Vec3,
    pub previous: Vec3,
    pub direction: Vec3,
    pub speed: f32,
    pub gravity: f32,
    pub remaining: f32,
    pub flight_remaining: Option<f32>,
    pub damage: f32,
    pub ability: Option<AbilityId>,
    pub effect: BoltEffect,
    pub delivery: Option<DeliveryShot>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DeliveryShot {
    Basic,
    Priority,
    Ricochet,
}

#[derive(Default, Debug)]
pub(crate) enum BoltEffect {
    #[default]
    Stop,
    Pierce {
        hit_heroes: Vec<HeroInstanceId>,
        hit_minions: Vec<u32>,
    },
    Snare {
        slow_duration: f32,
        root_duration: Option<f32>,
    },
    Parcel(f32),
}

impl BoltEffect {
    pub fn can_hit_hero(&self, id: HeroInstanceId) -> bool {
        !matches!(self, Self::Pierce { hit_heroes, .. } if hit_heroes.contains(&id))
    }

    pub fn can_hit_minion(&self, id: u32) -> bool {
        !matches!(self, Self::Pierce { hit_minions, .. } if hit_minions.contains(&id))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ProjectileKind {
    Fireball,
    Parcel,
    PriorityParcel,
    ParcelPost,
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectileFrame {
    pub id: u32,
    pub previous: [f32; 3],
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub team: Team,
    pub kind: ProjectileKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileImpact {
    pub source: Combatant,
    pub from: Vec3,
    pub center: Vec3,
    pub direction: Vec3,
    pub team: Team,
    pub tick_fraction: f32,
    pub stopped: bool,
    pub outcome: AttackOutcome,
    pub kind: ProjectileKind,
    pub target: Option<crate::ImpactMarkTarget>,
}

impl Bolt {
    pub(crate) fn damage_kind(&self) -> DamageKind {
        if let Some(ability) = self.ability {
            DamageKind::Ability(ability)
        } else if matches!(
            self.delivery,
            Some(DeliveryShot::Priority | DeliveryShot::Ricochet)
        ) {
            DamageKind::Passive(SkillId::PipPriorityParcel)
        } else {
            DamageKind::default_for_source(self.source)
        }
    }

    pub(crate) fn kind(&self) -> ProjectileKind {
        if matches!(
            self.delivery,
            Some(DeliveryShot::Priority | DeliveryShot::Ricochet)
        ) {
            ProjectileKind::PriorityParcel
        } else if matches!(self.effect, BoltEffect::Parcel(_)) {
            ProjectileKind::ParcelPost
        } else if self.delivery.is_some() {
            ProjectileKind::Parcel
        } else {
            ProjectileKind::Fireball
        }
    }
    pub(crate) fn direction_to(origin: Vec3, point: Option<Vec3>, fallback: Vec3) -> Vec3 {
        point
            .and_then(|point| (point - origin).try_normalize())
            .unwrap_or(fallback)
    }

    pub(crate) fn radius(&self) -> f32 {
        if matches!(self.effect, BoltEffect::Parcel(_)) {
            0.18
        } else {
            BOLT_RADIUS
        }
    }

    pub(crate) fn resolve(
        &self,
        events: &mut Vec<SimEvent>,
        end: Vec3,
        contact: f32,
        step_fraction: f32,
        outcome: AttackOutcome,
        stopped: bool,
    ) {
        self.resolve_target(events, end, contact, step_fraction, outcome, stopped, None);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn resolve_target(
        &self,
        events: &mut Vec<SimEvent>,
        end: Vec3,
        contact: f32,
        step_fraction: f32,
        outcome: AttackOutcome,
        stopped: bool,
        target: Option<crate::ImpactMarkTarget>,
    ) {
        let center = self.position.lerp(end, contact);
        events.push(SimEvent::ProjectileImpact(ProjectileImpact {
            source: self.source,
            from: self.position,
            center,
            direction: self.direction,
            team: self.team,
            tick_fraction: contact * step_fraction,
            stopped,
            outcome,
            kind: self.kind(),
            target,
        }));
        events.push(AttackResolution::event(self.source, outcome, center));
    }

    pub(crate) fn basic(hero: &(impl Player + ?Sized), direction: Vec3) -> Self {
        Self {
            id: 0,
            team: hero.team(),
            source: hero.combatant(),
            position: hero.position(),
            previous: hero.position(),
            direction,
            speed: BASIC_BOLT_SPEED,
            gravity: 0.0,
            remaining: hero.definition().attack_range,
            flight_remaining: None,
            damage: hero.effective_stats().attack_damage,
            ability: None,
            effect: BoltEffect::Stop,
            delivery: None,
        }
    }

    pub(crate) fn arcing_orb(hero: &(impl Player + ?Sized), arc: OrbArc, power: f32) -> Self {
        let direction = arc.velocity.try_normalize().unwrap_or(Vec3::NEG_Y);
        let mut bolt = Self::basic(hero, direction);
        bolt.speed = arc.velocity.length();
        bolt.gravity = ORB_GRAVITY;
        bolt.remaining = f32::INFINITY;
        bolt.flight_remaining = Some(arc.duration);
        bolt.damage *= 1.85 * power;
        bolt
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct OrbArc {
    origin: Vec3,
    velocity: Vec3,
    duration: f32,
}

impl OrbArc {
    pub fn new(origin: Vec3, ground: Vec3) -> Self {
        let offset = ground + Vec3::Y * ORB_TARGET_HEIGHT - origin;
        let duration = (offset.length() / 13.0).clamp(0.42, 1.25);
        let velocity = offset / duration + Vec3::Y * (ORB_GRAVITY * duration * 0.5);
        Self {
            origin,
            velocity,
            duration,
        }
    }

    pub fn terrain_clear(self, map: &Terrain, shortcut: bool) -> bool {
        let steps = (self.duration / ORB_TRACE_STEP).ceil() as u32;
        let mut from = self.origin;
        for step in 1..=steps {
            let time = (step as f32 * ORB_TRACE_STEP).min(self.duration);
            let to = self.position_at(time);
            if map
                .sphere_cast_in_match(from.to_array(), to.to_array(), BOLT_RADIUS, shortcut)
                .is_some()
            {
                return false;
            }
            from = to;
        }
        true
    }

    pub fn markers(self) -> impl Iterator<Item = Vec3> {
        const SEGMENTS: u32 = 24;
        (0..=SEGMENTS)
            .map(move |index| self.position_at(self.duration * index as f32 / SEGMENTS as f32))
    }

    fn position_at(self, time: f32) -> Vec3 {
        self.origin + self.velocity * time - Vec3::Y * (0.5 * ORB_GRAVITY * time * time)
    }
}

/// Tests the bolt against a moving sphere in relative space. The end of the
/// segment is clipped to the bolt's remaining range before this query.
#[cfg(test)]
fn hero_hit_fraction(from: Vec3, to: Vec3, hero_from: Vec3, hero_to: Vec3) -> Option<f32> {
    unit_hit_fraction(from, to, hero_from, hero_to, crate::HERO_CAPSULE_RADIUS)
}

pub(crate) fn unit_hit_fraction(
    from: Vec3,
    to: Vec3,
    unit_from: Vec3,
    unit_to: Vec3,
    radius: f32,
) -> Option<f32> {
    unit_hit_fraction_radius(from, to, unit_from, unit_to, radius, BOLT_RADIUS)
}

pub(crate) fn unit_hit_fraction_radius(
    from: Vec3,
    to: Vec3,
    unit_from: Vec3,
    unit_to: Vec3,
    radius: f32,
    projectile_radius: f32,
) -> Option<f32> {
    cast_fraction(
        from - unit_from,
        (to - from) - (unit_to - unit_from),
        &Ball::new(projectile_radius),
        Vec3::ZERO,
        &Ball::new(radius),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AbilityId, CombatBody, HeroId, HeroSilhouette, MatchCommand, MatchState, test_arena,
    };

    #[test]
    fn shoulder_reticle_hits_stationary_heroes_at_close_and_long_range() {
        use crate::script::{CAMERA_FOCUS_HEIGHT, LookAngles, shoulder_offset};
        for distance in [1.2_f32, 2.0, 5.0, 8.0] {
            let mut game = MatchState::on_map(HeroId::Sable, test_arena());
            game.hero.position = Vec3::new(-6.0, 1.0, 0.0);
            game.enemy.position =
                game.hero.position + Vec3::new(distance, 0.0, shoulder_offset(0.0));
            game.enemy.previous_position = game.enemy.position;
            let pose = LookAngles::new(
                -std::f32::consts::FRAC_PI_2,
                -CAMERA_FOCUS_HEIGHT.atan2(distance),
            )
            .aim_pose(game.terrain(), game.hero.position, false, 0.0);
            let contact = game.aim_contact(
                pose.translation.to_array(),
                (pose.translation + pose.forward() * 55.0).to_array(),
            );
            assert!(
                matches!(
                    contact.target.map(|t| t.kind),
                    Some(crate::TargetKind::Hero(_))
                ),
                "{distance}"
            );
            let hp = game.enemy.health;
            assert!(game.apply_command(MatchCommand::AimAt {
                point: contact.point.to_array()
            }));
            assert!(game.apply_command(MatchCommand::BasicAttack));
            for _ in 0..60 {
                game.advance_basic_attack(game.hero.instance, 1.0 / 60.0);
                game.advance_bolts(1.0 / 60.0);
            }
            assert!(game.enemy.health < hp, "miss at {distance}");
        }
    }

    #[test]
    fn piercing_shot_uses_the_latest_aim_from_the_release_position() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        let ability = AbilityId::SablePiercingShot;
        let initial = game.hero.position;
        let target = initial + Vec3::X * 8.0;
        game.step([
            MatchCommand::RankUp { ability },
            MatchCommand::AimAt {
                point: target.to_array(),
            },
            MatchCommand::Cast { ability },
        ]);
        for _ in 0..30 {
            game.step([
                MatchCommand::Move {
                    direction: Vec3::Z.to_array(),
                },
                MatchCommand::Aim {
                    direction: Vec3::NEG_X.to_array(),
                },
            ]);
            if let Some(bolt) = game
                .bolts
                .iter()
                .find(|bolt| bolt.source == game.hero.combatant())
            {
                assert!(bolt.position.distance(initial) > 0.2);
                assert!(bolt.direction.dot(Vec3::NEG_X) > 0.99999);
                return;
            }
        }
        panic!("piercing shot never released");
    }

    #[test]
    fn incoming_bolt_uses_the_players_movement_during_the_tick() {
        let hero = HeroId::Ione;
        let helmet_y = HeroSilhouette::for_hero(hero).helmet_y;
        let run = |player_z, movement| {
            let mut game = MatchState::on_map(hero, test_arena());
            game.hero.position = Vec3::new(0.0, 1.0, player_z);
            let mut bolt = Bolt::basic(&game.enemy, Vec3::X);
            bolt.position = Vec3::new(-0.62, 1.0 + helmet_y, 0.0);
            game.bolts.push(bolt);
            game.step(movement);
            game.events.into_iter().find_map(|event| match event {
                SimEvent::ProjectileImpact(impact) => Some(impact),
                _ => None,
            })
        };

        let movement = |direction: Vec3| {
            Some(MatchCommand::Move {
                direction: direction.to_array(),
            })
        };
        assert!(run(0.34, None).is_none());
        let hit = run(0.34, movement(Vec3::NEG_Z))
            .expect("the helmet intersects the incoming sweep during this tick");
        assert_eq!(hit.outcome, AttackOutcome::Hit);
        assert!((0.5..1.0).contains(&hit.tick_fraction));
        assert_eq!(run(0.22, None).unwrap().outcome, AttackOutcome::Hit);
        assert!(run(0.22, movement(Vec3::Z)).is_none());
    }

    #[test]
    fn hero_basic_projectile_emits_a_surface_mark_on_a_body() {
        let mut game = MatchState::on_map(HeroId::Ione, test_arena());
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let mut bolt = Bolt::basic(&game.enemy, Vec3::X);
        bolt.position = Vec3::new(-0.62, 1.2, 0.0);
        game.bolts.push(bolt);
        game.step([]);
        let hit = game
            .events
            .iter()
            .find_map(|event| match *event {
                SimEvent::ImpactMark {
                    target: crate::ImpactMarkTarget::Body(Combatant::Hero { id, .. }),
                    point,
                    normal,
                    ..
                } if id == game.hero.instance => Some((point, normal)),
                _ => None,
            })
            .expect("a hero projectile hitting a body emits an attached mark");
        assert!(hit.0.is_finite());
        assert!(hit.1.dot(Vec3::NEG_X) > 0.7, "surface normal: {:?}", hit.1);
    }

    #[test]
    fn hero_basic_projectiles_mark_ground_and_movable_cover() {
        for hero in [HeroId::Sable, HeroId::Ione, HeroId::Pip] {
            let mut ground = MatchState::on_map(hero, test_arena());
            let mut bolt = Bolt::basic(&ground.hero, Vec3::NEG_Y);
            bolt.position = Vec3::new(0.0, 1.0, 0.0);
            ground.bolts.push(bolt);
            ground.advance_bolts(0.15);
            assert!(ground.events.iter().any(|event| matches!(event,
                SimEvent::ImpactMark { target: crate::ImpactMarkTarget::Terrain(_), normal, .. } if normal.dot(Vec3::Y) > 0.9
            )), "{hero:?} should mark the ground");

            let mut cover = MatchState::on_map(hero, test_arena());
            let wall = cover
                .add_pushable_wall(
                    crate::TerrainBox {
                        center: [0.0, 1.0, 5.0],
                        size: [2.0, 2.0, 0.5],
                    },
                    0.2,
                )
                .unwrap();
            let wall_id = cover.pushable_walls()[wall].id();
            let mut bolt = Bolt::basic(&cover.hero, Vec3::Z);
            bolt.position = Vec3::new(0.0, 1.0, 3.0);
            cover.bolts.push(bolt);
            cover.advance_bolts(0.15);
            assert!(cover.events.iter().any(|event| matches!(event,
                SimEvent::ImpactMark { target: crate::ImpactMarkTarget::Movable(id), normal, .. } if *id == wall_id && normal.dot(Vec3::NEG_Z) > 0.9
            )), "{hero:?} should mark movable cover");
        }
    }

    #[test]
    fn melee_basic_attack_marks_the_struck_body() {
        let mut game = MatchState::on_map(HeroId::Brann, test_arena());
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(1.5, 1.0, 0.0);
        let target = game.enemy.instance;
        game.release_attack(game.hero.instance, Vec3::X);
        assert!(game.events.iter().any(|event| matches!(event,
            SimEvent::ImpactMark { target: crate::ImpactMarkTarget::Body(Combatant::Hero { id, .. }), normal, .. }
                if *id == target && normal.dot(Vec3::NEG_X) > 0.7
        )));
    }

    #[test]
    fn moving_target_crosses_between_ticks() {
        let start = Vec3::ZERO;
        let end = Vec3::X * 10.0;
        let target = Vec3::X * 5.0;
        assert!(
            hero_hit_fraction(start, end, target - Vec3::Z * 4.0, target + Vec3::Z * 4.0,)
                .is_some()
        );
        assert!(hero_hit_fraction(start, end, target - Vec3::Z * 8.0, target + Vec3::Z,).is_none());
    }
}
