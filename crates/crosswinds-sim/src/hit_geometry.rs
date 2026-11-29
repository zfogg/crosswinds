use glam::{Quat, Vec3};
use parry3d::{
    math::Vector,
    shape::{Ball, Cuboid, Cylinder},
};

use crate::{Combatant, HeroId, PROJECTILE_RADIUS, terrain::cast_fraction};

#[derive(Clone, Copy)]
pub struct HeroSilhouette {
    pub width: f32,
    pub helmet_y: f32,
    pub depth: f32,
}

impl HeroSilhouette {
    pub fn for_hero(hero: HeroId) -> Self {
        let (width, helmet_y, depth) = match hero {
            HeroId::Brann => (0.83, 0.86, 0.53),
            HeroId::Sable => (0.56, 0.82, 0.38),
            HeroId::Ione => (0.59, 0.98, 0.41),
        };
        Self {
            width,
            helmet_y,
            depth,
        }
    }
}

pub const MINION_MODEL_LIFT: f32 = 0.12;

pub(crate) fn body_contact(
    actor: Combatant,
    direction: Vec3,
    origin: Vec3,
    delta: Vec3,
) -> Option<f32> {
    let yaw = Quat::from_rotation_y((-direction.x).atan2(-direction.z));
    let ray = RelativeSweep {
        from: yaw.conjugate() * origin,
        step: yaw.conjugate() * delta,
    };
    if ray.from.length_squared() > 4.0 && ray.from.length() > ray.step.length() + 2.0 {
        return None;
    }
    match actor {
        Combatant::Hero { hero, .. } => ray.hero(hero),
        Combatant::Minion { .. } => ray.minion(),
        Combatant::Tower { .. } => ray.tower(),
    }
}

#[derive(Clone, Copy)]
struct RelativeSweep {
    from: Vec3,
    step: Vec3,
}

impl RelativeSweep {
    fn ellipsoid(self, center: Vec3, size: Vec3) -> Option<f32> {
        let axes = size * 0.5 + Vec3::splat(PROJECTILE_RADIUS);
        let origin = (self.from - center) / axes;
        let step = self.step / axes;
        let distance = origin.length_squared() - 1.0;
        if distance <= 0.0 {
            return Some(0.0);
        }
        let a = step.length_squared();
        let b = origin.dot(step);
        let discriminant = b * b - a * distance;
        if b >= 0.0 || discriminant < 0.0 {
            return None;
        }
        let hit = distance / (-b + discriminant.sqrt());
        (hit <= 1.0).then_some(hit)
    }

    fn box_part(self, center: Vec3, size: Vec3) -> Option<f32> {
        cast_fraction(
            self.from,
            self.step,
            &Ball::new(PROJECTILE_RADIUS),
            center,
            &Cuboid::new(Vector::from_array(size.to_array()) * 0.5),
        )
    }

    fn cylinder(self, center_y: f32, radius: f32, height: f32) -> Option<f32> {
        cast_fraction(
            self.from,
            self.step,
            &Ball::new(PROJECTILE_RADIUS),
            Vec3::Y * center_y,
            &Cylinder::new(height * 0.5, radius),
        )
    }

    fn hero(self, hero: HeroId) -> Option<f32> {
        let HeroSilhouette {
            width,
            helmet_y,
            depth,
        } = HeroSilhouette::for_hero(hero);
        let v = Vec3::new;
        let trunk = [
            self.ellipsoid(v(0.0, 0.30, 0.0), v(width, 0.83, depth)),
            self.ellipsoid(v(0.0, -0.06, 0.0), v(width * 0.78, 0.30, depth)),
            self.ellipsoid(v(0.0, helmet_y, 0.0), v(0.40, 0.46, 0.39)),
        ];
        let limbs = [-1.0, 1.0].into_iter().flat_map(|side| {
            let shoulder = side * (width * 0.45 + 0.075);
            let armor = if hero == HeroId::Brann { 0.39 } else { 0.24 };
            let leg = side * width * 0.21;
            let thickness = width * 0.30;
            [
                self.ellipsoid(v(shoulder, 0.56, 0.0), v(armor, 0.28, 0.33)),
                self.ellipsoid(v(shoulder + side * 0.07, 0.29, -0.02), v(0.20, 0.59, 0.23)),
                self.ellipsoid(v(leg, -0.43, 0.0), v(thickness, 0.72, thickness)),
                self.box_part(v(leg, -0.84, -0.06), v(thickness, 0.20, 0.34)),
            ]
        });
        trunk
            .into_iter()
            .chain(limbs)
            .flatten()
            .min_by(f32::total_cmp)
    }

    fn minion(self) -> Option<f32> {
        let lift = MINION_MODEL_LIFT;
        let v = Vec3::new;
        [
            self.ellipsoid(v(0.0, lift, 0.0), v(0.53, 0.44, 0.67)),
            self.box_part(v(0.0, lift + 0.04, -0.29), v(0.20, 0.20, 0.17)),
            self.box_part(v(-0.27, lift + 0.02, 0.08), v(0.24, 0.09, 0.32)),
            self.box_part(v(0.27, lift + 0.02, 0.08), v(0.24, 0.09, 0.32)),
        ]
        .into_iter()
        .flatten()
        .min_by(f32::total_cmp)
    }

    fn tower(self) -> Option<f32> {
        let y = crate::TOWER_RADIUS;
        [
            self.cylinder(0.125 - y, 0.70, 0.25),
            self.box_part(Vec3::Y * (0.68 - y), Vec3::new(0.58, 0.95, 0.58)),
            self.cylinder(1.15 - y, 0.58, 0.12),
            self.cylinder(0.29 - y, 0.58, 0.12),
            Self {
                from: self.from - Vec3::Y * (1.46 - y),
                ..self
            }
            .rotated(Quat::from_euler(glam::EulerRot::XYZ, 0.58, 0.78, 0.0))
            .box_part(Vec3::ZERO, Vec3::splat(0.43)),
        ]
        .into_iter()
        .flatten()
        .min_by(f32::total_cmp)
    }

    fn rotated(self, rotation: Quat) -> Self {
        let inverse = rotation.conjugate();
        Self {
            from: inverse * self.from,
            step: inverse * self.step,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Team;

    use super::*;

    #[test]
    fn shots_graze_past_the_empty_space_beside_each_model() {
        let sable = Combatant::Hero {
            team: Team::Tide,
            hero: HeroId::Sable,
        };
        let minion = Combatant::Minion {
            team: Team::Tide,
            id: 0,
        };
        let tower = Combatant::Tower { team: Team::Tide };
        for (actor, height, clearance) in [
            (sable, 0.30, 0.60),
            (minion, 0.12, 0.51),
            (tower, -0.05, 0.60),
        ] {
            let from = Vec3::new(-2.0, height, 0.0);
            let step = Vec3::X * 4.0;
            assert!(body_contact(actor, Vec3::NEG_Z, from, step).is_some());
            assert!(body_contact(actor, Vec3::NEG_Z, from + Vec3::Z * clearance, step).is_none());
        }
    }

    #[test]
    fn the_helmet_can_be_hit_above_the_old_body_sphere() {
        let hero = Combatant::Hero {
            team: Team::Tide,
            hero: HeroId::Ione,
        };
        let from = Vec3::new(-2.0, 1.03, 0.0);
        let contact = body_contact(hero, Vec3::NEG_Z, from, Vec3::X * 4.0).unwrap();
        assert!((0.4..0.5).contains(&contact));
    }
}
