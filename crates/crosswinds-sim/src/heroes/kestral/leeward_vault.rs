//! Kestral's tertiary skill: Leeward Vault (cover-clearing tumble + bush slip).

use glam::Vec3;

use super::KestralTransition;
use crate::{
    AbilityId, AbilityMeta, AbilityReach, CollisionFootprint, CombatBody, HERO_CAPSULE_RADIUS,
    HeroInstanceId, HorizontalCollider, MatchState, PushableKind, SimEvent, SkillShape,
    concealment_bushes,
    physics::{collision::GroundedBody, locomotion::BodyInteraction},
};

const LEEWARD_VAULT_DISTANCE: f32 = 7.5;

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::KestralLeewardVault,
    telemetry_name: "kestral_leeward_vault",
    metric_name: "kestral_leeward_vault",
    metric_index: 18,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::VaultLeap, "7.5 m"),
    tooltip: "Tumble 7.5m through the gale, vaulting low cover or slipping unseen into coastal brush.",
    sound_cue: 18,
};

impl MatchState {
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
                                | PushableKind::FoldingScreen
                        ) =>
                    {
                        None
                    }
                    _ => Some(footprint),
                });
            let candidate = self.map.move_with_bodies(
                mover,
                step,
                false,
                self.anchor.is_open(),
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
}
