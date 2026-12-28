//! Vesper Slot 3 — Gale Repulse (`SkillShape::RingArea`).
//!
//! Defensive radial knockback peel around Vesper:
//! - Enemies within 4.8m take damage, are knocked back outward (respecting [`BodyPushable`]),
//!   and are briefly slowed via [`CrowdControllable`].
//! - Vesper and allied heroes within 4.8m receive a ward shield and have slows cleansed via
//!   [`CrowdControllable::cleanse`].

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, BodyPushable, CcKind, CcOutcome, CleanseFilter,
    CombatBody, CrowdControllable, Damageable, HeroInstanceId, MatchState, SimEvent, SkillShape,
    StatusEffect, heroes::vesper::VesperTransition, physics::locomotion::BodyInteraction,
};

pub const GALE_REPULSE_RADIUS: f32 = 4.8;
pub const GALE_REPULSE_DAMAGE: f32 = 35.0;
pub const GALE_REPULSE_KNOCKBACK: f32 = 3.8;
pub const GALE_REPULSE_SLOW_MULTIPLIER: f32 = 0.70;
pub const GALE_REPULSE_SLOW_SECONDS: f32 = 1.2;
pub const GALE_REPULSE_SHIELD: f32 = 45.0;
pub const GALE_REPULSE_SHIELD_SECONDS: f32 = 2.5;
const BASE_HERO_PUSH_TRANSFER: f32 = 0.32;

pub const GALE_REPULSE_META: AbilityMeta = AbilityMeta {
    id: AbilityId::VesperGaleRepulse,
    telemetry_name: "vesper_repulse",
    metric_name: "vesper_gale_repulse",
    metric_index: 22,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::RingArea, "4.8 m"),
    tooltip: "Unleash a 4.8m bell-shock that knocks back and slows nearby foes while shielding allies and cleansing slows.",
    sound_cue: 22,
};

impl MatchState {
    pub(crate) fn cast_gale_repulse(&mut self, id: HeroInstanceId, power: f32, ap_scale: f32) {
        let Some((origin, team, killer, facing)) = self.hero_instance(id).map(|hero| {
            (
                hero.position,
                hero.team,
                hero.combatant(),
                hero.facing.with_y(0.0).try_normalize().unwrap_or(Vec3::Z),
            )
        }) else {
            return;
        };

        let radius_sq = GALE_REPULSE_RADIUS * GALE_REPULSE_RADIUS;
        let damage = GALE_REPULSE_DAMAGE * power * ap_scale;
        let shield_amount = GALE_REPULSE_SHIELD * power * ap_scale;

        // Collect affected hero IDs deterministically (seat order via MatchState::heroes()).
        let mut enemy_targets = Vec::new();
        let mut ally_targets = Vec::new();
        for hero in self.heroes() {
            if !hero.is_alive() {
                continue;
            }
            let offset = (hero.position - origin).with_y(0.0);
            if (hero.position.y - origin.y).abs() > 3.0 || offset.length_squared() > radius_sq {
                continue;
            }
            if hero.team == team {
                ally_targets.push(hero.instance);
            } else {
                let dir = offset.try_normalize().unwrap_or(facing);
                let push_scale = (hero.push_transfer() / BASE_HERO_PUSH_TRANSFER).clamp(0.25, 2.0);
                enemy_targets.push((hero.instance, dir, GALE_REPULSE_KNOCKBACK * push_scale));
            }
        }

        // Peel enemy heroes: damage, knock back respecting terrain & BodyPushable, and slow.
        for (target_id, dir, knockback) in enemy_targets {
            let displaced = self
                .hero_instance(target_id)
                .filter(|target| !target.cc.is_cc_immune())
                .map(|target| {
                    self.hero_motion(target, dir * knockback, false, BodyInteraction::Block)
                });
            let mut events = std::mem::take(&mut self.events);
            if let Some(target) = self.hero_instance_mut(target_id) {
                if let Some(displaced) = displaced {
                    target.position = displaced;
                }
                target.receive_ability_hit(
                    killer,
                    damage,
                    AbilityId::VesperGaleRepulse,
                    &mut events,
                );
                if matches!(
                    target.apply_cc_with_events(
                        killer,
                        CcKind::Slow {
                            multiplier: GALE_REPULSE_SLOW_MULTIPLIER,
                        },
                        GALE_REPULSE_SLOW_SECONDS,
                        &mut events,
                    ),
                    CcOutcome::Applied { .. }
                ) {
                    events.push(SimEvent::AbilityControl(AbilityId::VesperGaleRepulse));
                }
            }
            self.events = events;
        }

        // Peel enemy minions within the ring.
        let mut events = std::mem::take(&mut self.events);
        for unit in &mut self.waves.units {
            if !Damageable::can_be_damaged_by(unit, team) {
                continue;
            }
            let offset = (unit.position - origin).with_y(0.0);
            if (unit.position.y - origin.y).abs() > 3.0 || offset.length_squared() > radius_sq {
                continue;
            }
            unit.receive_ability_hit(killer, damage, AbilityId::VesperGaleRepulse, &mut events);
            unit.apply_cc(
                CcKind::Slow {
                    multiplier: GALE_REPULSE_SLOW_MULTIPLIER,
                },
                GALE_REPULSE_SLOW_SECONDS,
            );
        }
        self.events = events;

        // Shield Vesper and nearby allies, and cleanse slows.
        let mut shielded_any = false;
        for ally_id in ally_targets {
            let mut events = std::mem::take(&mut self.events);
            if let Some(ally) = self.hero_instance_mut(ally_id) {
                ally.statuses.push(StatusEffect::Shield {
                    amount: shield_amount,
                    remaining: GALE_REPULSE_SHIELD_SECONDS,
                });
                shielded_any = true;
                events.push(SimEvent::AbilityShield {
                    ability: AbilityId::VesperGaleRepulse,
                    amount: shield_amount,
                });
                let removed = ally.cleanse(CleanseFilter::SlowsOnly);
                if removed > 0 {
                    events.push(SimEvent::CrowdControlCleansed {
                        target: ally.combatant(),
                        filter: CleanseFilter::SlowsOnly,
                        removed,
                    });
                }
            }
            self.events = events;
        }
        if shielded_any {
            self.events.push(SimEvent::ShieldApplied);
        }
        self.events
            .push(SimEvent::Vesper(VesperTransition::GaleRepulse));
    }
}
