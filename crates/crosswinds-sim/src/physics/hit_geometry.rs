use glam::{Quat, Vec3};
use parry3d::{
    math::Vector,
    shape::{Ball, Cuboid, Cylinder},
};
use serde::{Deserialize, Serialize};

use crate::{Combatant, HeroDefinition, HeroId, MinionKind, bodies::minions::geometry as minion};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct HeroSilhouette {
    pub width: f32,
    pub helmet_y: f32,
    pub depth: f32,
}

impl HeroSilhouette {
    pub fn for_hero(hero: HeroId) -> Self {
        HeroDefinition::roster()
            .iter()
            .find(|definition| definition.id == hero)
            .expect("hero has a roster entry")
            .silhouette
    }
}

pub const MINION_MODEL_LIFT: f32 = 0.12;

#[cfg(test)]
pub(crate) fn body_contact(
    direction: Vec3,
    origin: Vec3,
    delta: Vec3,
    visit_shapes: impl FnOnce(&mut dyn FnMut(HitShape)),
) -> Option<f32> {
    body_contact_radius(
        direction,
        origin,
        delta,
        crate::PROJECTILE_RADIUS,
        visit_shapes,
    )
}

pub(crate) fn body_contact_radius(
    direction: Vec3,
    origin: Vec3,
    delta: Vec3,
    radius: f32,
    visit_shapes: impl FnOnce(&mut dyn FnMut(HitShape)),
) -> Option<f32> {
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    let yaw = hit_shape_rotation(direction);
    let ray = RelativeSweep {
        from: yaw.conjugate() * origin,
        step: yaw.conjugate() * delta,
        radius,
    };
    if ray.from.length_squared() > 4.0 && ray.from.length() > ray.step.length() + 2.0 {
        return None;
    }
    let mut closest: Option<f32> = None;
    visit_shapes(&mut |shape| {
        if let Some(hit) = ray.contact(shape) {
            closest = Some(closest.map_or(hit, |previous| previous.min(hit)));
        }
    });
    closest
}

/// Contact fraction and outward surface normal in world orientation.
pub(crate) fn body_contact_details(
    direction: Vec3,
    origin: Vec3,
    delta: Vec3,
    radius: f32,
    visit_shapes: impl FnOnce(&mut dyn FnMut(HitShape)),
) -> Option<(f32, Vec3)> {
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    let yaw = hit_shape_rotation(direction);
    let ray = RelativeSweep {
        from: yaw.conjugate() * origin,
        step: yaw.conjugate() * delta,
        radius,
    };
    if ray.from.length_squared() > 4.0 && ray.from.length() > ray.step.length() + 2.0 {
        return None;
    }
    let mut closest: Option<(f32, Vec3)> = None;
    visit_shapes(&mut |shape| {
        if let Some((fraction, normal)) = ray.contact_details(shape)
            && closest.is_none_or(|previous| fraction < previous.0)
        {
            closest = Some((fraction, yaw * normal));
        }
    });
    closest
}

pub fn hit_shape_rotation(direction: Vec3) -> Quat {
    Quat::from_rotation_y((-direction.x).atan2(-direction.z))
}

#[derive(Clone, Copy, Debug)]
pub enum HitShape {
    Ellipsoid {
        center: Vec3,
        size: Vec3,
    },
    Box {
        center: Vec3,
        rotation: Quat,
        size: Vec3,
    },
    Cylinder {
        center: Vec3,
        radius: f32,
        height: f32,
    },
}

pub fn visit_hit_shapes(actor: Combatant, mut visit: impl FnMut(HitShape)) {
    use HitShape::{Box, Cylinder, Ellipsoid};
    let v = Vec3::new;
    match actor {
        Combatant::Hero { hero, .. } => {
            let HeroSilhouette {
                width,
                helmet_y,
                depth,
            } = HeroSilhouette::for_hero(hero);
            for (center, size) in [
                (v(0.0, 0.30, 0.0), v(width, 0.83, depth)),
                (v(0.0, -0.06, 0.0), v(width * 0.78, 0.30, depth)),
                (v(0.0, helmet_y, 0.0), v(0.40, 0.46, 0.39)),
            ] {
                visit(Ellipsoid { center, size });
            }
            for side in [-1.0, 1.0] {
                let shoulder = side * (width * 0.45 + 0.075);
                let kit = hero.kit();
                let armor = kit.shoulder_armor_width();
                let leg = side * width * 0.21;
                let thickness = width * 0.30;
                let (shoulder_y, shoulder_height, arm_y, arm_height) = kit.hit_geometry_verticals();
                for (center, size) in [
                    (
                        v(shoulder, shoulder_y, 0.0),
                        v(armor, shoulder_height, 0.33),
                    ),
                    (
                        v(shoulder + side * 0.07, arm_y, -0.02),
                        v(0.20, arm_height, 0.23),
                    ),
                    (v(leg, -0.43, 0.0), v(thickness, 0.72, thickness)),
                ] {
                    visit(Ellipsoid { center, size });
                }
                visit(Box {
                    center: v(leg, -0.84, -0.06),
                    size: v(thickness, 0.20, 0.34),
                    rotation: Quat::IDENTITY,
                });
            }
        }
        // A bare combatant stores identity only. Live minions provide their actual
        // kind through CombatBody::visit_hit_shapes.
        Combatant::Minion { .. } => visit_minion_hit_shapes(MinionKind::Warrior, &mut visit),
        Combatant::Barge { .. } => visit(Box {
            center: Vec3::ZERO,
            size: v(1.6, 1.0, 2.8),
            rotation: Quat::IDENTITY,
        }),
        Combatant::Tower { .. } => {
            let y = crate::TOWER_RADIUS;
            for (height_at, radius, height) in
                [(0.125, 0.70, 0.25), (1.15, 0.58, 0.12), (0.29, 0.58, 0.12)]
            {
                visit(Cylinder {
                    center: Vec3::Y * (height_at - y),
                    radius,
                    height,
                });
            }
            visit(Box {
                center: Vec3::Y * (0.68 - y),
                size: v(0.58, 0.95, 0.58),
                rotation: Quat::IDENTITY,
            });
            visit(Box {
                center: Vec3::Y * (1.46 - y),
                size: Vec3::splat(0.43),
                rotation: Quat::from_euler(glam::EulerRot::XYZ, 0.58, 0.78, 0.0),
            });
        }
        Combatant::Neutral { kind, .. } => visit_neutral_hit_shapes(kind, &mut visit),
    }
}

pub(crate) fn visit_neutral_hit_shapes(kind: crate::NeutralKind, visit: &mut dyn FnMut(HitShape)) {
    let radius = kind.radius();
    let height = match kind {
        crate::NeutralKind::GaleWisp => radius * 2.2,
        crate::NeutralKind::SquallHerald => radius * 2.4,
        crate::NeutralKind::TempestLeviathan => radius * 2.6,
        _ => radius * 2.0,
    };
    visit(HitShape::Ellipsoid {
        center: Vec3::Y * (height * 0.22),
        size: Vec3::new(radius * 2.0, height, radius * 2.0),
    });
}

pub(crate) fn visit_minion_hit_shapes(kind: MinionKind, visit: &mut dyn FnMut(HitShape)) {
    let center = |local| Vec3::Y * MINION_MODEL_LIFT + local * minion::SCALE;
    visit(HitShape::Ellipsoid {
        center: center(Vec3::ZERO),
        size: minion::hull_size(kind) * minion::SCALE,
    });
    visit(HitShape::Box {
        center: center(minion::EYE_CENTER),
        size: Vec3::splat(minion::EYE_EDGE * minion::SCALE),
        rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_4),
    });
    match kind {
        MinionKind::Warrior => {
            let diameter = minion::SHIELD_RADIUS * 2.0;
            for side in [-1.0, 1.0] {
                visit(HitShape::Box {
                    center: center(minion::shield_center(side)),
                    size: Vec3::new(diameter, minion::SHIELD_DEPTH, diameter)
                        * minion::SHIELD_SCALE
                        * minion::SCALE,
                    rotation: Quat::from_rotation_y(side * minion::SHIELD_YAW)
                        * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                });
            }
        }
        MinionKind::Mage => visit(HitShape::Ellipsoid {
            center: center(minion::MAGE_ORB_CENTER),
            size: Vec3::splat(2.0 * minion::MAGE_ORB_RADIUS * minion::SCALE),
        }),
        MinionKind::Archer => {
            for side in [-1.0, 1.0] {
                visit(HitShape::Box {
                    center: center(minion::archer_fin_center(side)),
                    size: minion::ARCHER_FIN_SIZE * minion::SCALE,
                    rotation: Quat::from_rotation_y(side * minion::ARCHER_FIN_YAW),
                });
            }
        }
    }
}

#[derive(Clone, Copy)]
struct RelativeSweep {
    from: Vec3,
    step: Vec3,
    radius: f32,
}

impl RelativeSweep {
    fn ellipsoid(self, center: Vec3, size: Vec3) -> Option<f32> {
        let axes = size * 0.5 + Vec3::splat(self.radius);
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

    fn contact(self, shape: HitShape) -> Option<f32> {
        match shape {
            HitShape::Ellipsoid { center, size } => self.ellipsoid(center, size),
            HitShape::Box {
                center,
                size,
                rotation,
            } => {
                let inverse = rotation.conjugate();
                super::cast_fraction(
                    inverse * (self.from - center),
                    inverse * self.step,
                    &Ball::new(self.radius),
                    Vec3::ZERO,
                    &Cuboid::new(Vector::from_array(size.to_array()) * 0.5),
                )
            }
            HitShape::Cylinder {
                center,
                radius,
                height,
            } => super::cast_fraction(
                self.from,
                self.step,
                &Ball::new(self.radius),
                center,
                &Cylinder::new(height * 0.5, radius),
            ),
        }
    }

    fn contact_details(self, shape: HitShape) -> Option<(f32, Vec3)> {
        match shape {
            HitShape::Ellipsoid { center, size } => {
                let fraction = self.ellipsoid(center, size)?;
                let axes = size * 0.5 + Vec3::splat(self.radius);
                let normal = ((self.from + self.step * fraction - center) / (axes * axes))
                    .try_normalize()
                    .or_else(|| (-self.step).try_normalize())?;
                Some((fraction, normal))
            }
            HitShape::Box {
                center,
                size,
                rotation,
            } => {
                let inverse = rotation.conjugate();
                let hit = super::cast(
                    inverse * (self.from - center),
                    inverse * self.step,
                    &Ball::new(self.radius),
                    Vec3::ZERO,
                    &Cuboid::new(Vector::from_array(size.to_array()) * 0.5),
                )?;
                Some((
                    hit.time_of_impact,
                    rotation * Vec3::from_array(hit.normal2.to_array()),
                ))
            }
            HitShape::Cylinder {
                center,
                radius,
                height,
            } => {
                let hit = super::cast(
                    self.from,
                    self.step,
                    &Ball::new(self.radius),
                    center,
                    &Cylinder::new(height * 0.5, radius),
                )?;
                Some((hit.time_of_impact, Vec3::from_array(hit.normal2.to_array())))
            }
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
            id: crate::HeroInstanceId(0),
            team: Team::Tide,
            hero: HeroId::Sable,
        };
        let minion = Combatant::Minion {
            team: Team::Tide,
            id: 0,
        };
        let tower = Combatant::Tower {
            team: Team::Tide,
            id: 0,
        };
        for (actor, height, clearance) in [
            (sable, 0.30, 0.60),
            (minion, 0.12, 0.65),
            (tower, -0.05, 0.60),
        ] {
            let from = Vec3::new(-2.0, height, 0.0);
            let step = Vec3::X * 4.0;
            let contact = |from| {
                body_contact(Vec3::NEG_Z, from, step, |visit| {
                    visit_hit_shapes(actor, visit)
                })
            };
            assert!(contact(from).is_some());
            assert!(contact(from + Vec3::Z * clearance).is_none());
        }
    }

    #[test]
    fn projectile_radius_changes_contact_without_inflating_the_target() {
        let contact = |radius| {
            body_contact_radius(
                Vec3::NEG_Z,
                Vec3::new(-2.0, 0.0, 0.34),
                Vec3::X * 4.0,
                radius,
                |visit| {
                    visit(HitShape::Ellipsoid {
                        center: Vec3::ZERO,
                        size: Vec3::splat(0.4),
                    });
                },
            )
        };
        assert!(contact(crate::PROJECTILE_RADIUS).is_none());
        assert!(contact(0.18).is_some());
    }

    #[test]
    fn contact_details_report_outward_normals_for_each_shape() {
        let shapes = [
            HitShape::Ellipsoid {
                center: Vec3::ZERO,
                size: Vec3::splat(1.0),
            },
            HitShape::Box {
                center: Vec3::ZERO,
                size: Vec3::splat(1.0),
                rotation: Quat::IDENTITY,
            },
            HitShape::Cylinder {
                center: Vec3::ZERO,
                radius: 0.5,
                height: 1.0,
            },
        ];
        for shape in shapes {
            let (fraction, normal) = body_contact_details(
                Vec3::NEG_Z,
                Vec3::new(-2.0, 0.0, 0.0),
                Vec3::X * 4.0,
                0.1,
                |visit| visit(shape),
            )
            .unwrap();
            assert!((0.0..1.0).contains(&fraction));
            assert!(normal.dot(Vec3::NEG_X) > 0.99, "{shape:?}: {normal:?}");
        }
    }

    #[test]
    fn pip_can_be_hit_on_the_head_but_not_in_the_empty_space_above_it() {
        let pip = Combatant::Hero {
            id: crate::HeroInstanceId(0),
            team: Team::Tide,
            hero: HeroId::Pip,
        };
        let contact = |height| {
            body_contact(
                Vec3::NEG_Z,
                Vec3::new(-2.0, height, 0.0),
                Vec3::X * 4.0,
                |visit| visit_hit_shapes(pip, visit),
            )
        };
        assert!(contact(0.55).is_some());
        assert!(contact(1.0).is_none());
        let footprint = crate::CollisionFootprint::hero(HeroId::Pip, Vec3::ZERO, Vec3::NEG_Z);
        assert_eq!(footprint.top, 0.75);
    }

    #[test]
    fn the_helmet_can_be_hit_above_the_old_body_sphere() {
        let hero = Combatant::Hero {
            id: crate::HeroInstanceId(0),
            team: Team::Tide,
            hero: HeroId::Ione,
        };
        let from = Vec3::new(-2.0, 1.03, 0.0);
        let contact = body_contact(Vec3::NEG_Z, from, Vec3::X * 4.0, |visit| {
            visit_hit_shapes(hero, visit)
        })
        .unwrap();
        assert!((0.4..0.5).contains(&contact));
    }

    #[test]
    fn minion_projectiles_use_each_role_silhouette() {
        let contact = |kind, from: Vec3, step| {
            body_contact(Vec3::NEG_Z, from, step, |visit| {
                visit_minion_hit_shapes(kind, visit)
            })
        };
        for kind in [MinionKind::Warrior, MinionKind::Mage, MinionKind::Archer] {
            let hull = Vec3::new(-2.0, MINION_MODEL_LIFT, 0.0);
            assert!(
                contact(kind, hull, Vec3::X * 4.0).is_some(),
                "{kind:?} hull"
            );
            let orb = Vec3::Y * MINION_MODEL_LIFT + minion::MAGE_ORB_CENTER * minion::SCALE;
            assert_eq!(
                contact(kind, orb - Vec3::X * 2.0, Vec3::X * 4.0).is_some(),
                kind == MinionKind::Mage,
                "{kind:?} orb height",
            );
        }
        for (kind, attachment) in [
            (
                MinionKind::Warrior,
                minion::shield_center(1.0) + Vec3::Y * 0.22,
            ),
            (
                MinionKind::Archer,
                minion::archer_fin_center(1.0) + Vec3::Z * 0.15,
            ),
        ] {
            let point = Vec3::Y * MINION_MODEL_LIFT + attachment * minion::SCALE;
            let from = Vec3::new(2.0, point.y, point.z);
            assert!(
                contact(kind, from, point - from).is_some(),
                "{kind:?} attachment"
            );
        }
    }

    #[test]
    fn resting_minion_hit_shapes_fit_side_by_side_at_contact_distance() {
        for kind in [MinionKind::Warrior, MinionKind::Mage, MinionKind::Archer] {
            visit_minion_hit_shapes(kind, &mut |shape| {
                let edge = match shape {
                    HitShape::Ellipsoid { center, size } => center.x.abs() + size.x * 0.5,
                    HitShape::Box {
                        center,
                        size,
                        rotation,
                    } => center.x.abs() + (rotation.inverse() * Vec3::X).abs().dot(size * 0.5),
                    HitShape::Cylinder { center, radius, .. } => center.x.abs() + radius,
                };
                assert!(
                    edge <= crate::MINION_RADIUS,
                    "{kind:?} exceeds its half-width: {edge}"
                );
            });
        }
    }
}
