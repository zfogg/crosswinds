//! Server-authoritative simulation for Vesper, the Bell-Warden.
//!
//! Organized with one module per passive and active skill:
//! - [`resonant_chime`] — Passive: Resonant Chime aura + 3-stack crescendo heal
//! - [`tolling_bolt`] — Primary (`LineShot`): enemy root + damage, or ally heal + haste
//! - [`dampening_squall`] — Secondary (`DebuffZone`): entry silence + anti-heal/slow zone
//! - [`gale_repulse`] — Tertiary (`RingArea`): radial knockback peel + ally shield & slow cleanse
//! - [`eye_of_the_bell`] — Ultimate (`BuffDebuffZone`): destructible sanctuary zone

pub mod dampening_squall;
pub mod eye_of_the_bell;
pub mod gale_repulse;
pub mod resonant_chime;
pub mod tolling_bolt;

use serde::{Deserialize, Serialize};

use crate::{AttackStyle, HeroId, HeroKit, MatchState, PassiveMeta, SkillId};

pub use dampening_squall::{
    DAMPENING_SQUALL_ANTI_HEAL, DAMPENING_SQUALL_DURATION, DAMPENING_SQUALL_META,
    DAMPENING_SQUALL_RADIUS, DAMPENING_SQUALL_RANGE, DAMPENING_SQUALL_SILENCE_SECONDS,
    DAMPENING_SQUALL_SLOW_MOD, DampeningSquallDebuff,
};
pub use eye_of_the_bell::{
    EYE_OF_THE_BELL_META, SANCTUARY_ALLY_HEAL, SANCTUARY_BELL_RADIUS, SANCTUARY_DURATION,
    SANCTUARY_ENEMY_DAMAGE, SANCTUARY_HEALTH, SANCTUARY_RADIUS, SANCTUARY_RANGE,
    SANCTUARY_SILENCE_SECONDS, SanctuaryAllyAura, SanctuaryBehavior, SanctuaryEnemyAura,
    SanctuaryZone, SanctuaryZoneFrame,
};
pub use gale_repulse::{
    GALE_REPULSE_DAMAGE, GALE_REPULSE_KNOCKBACK, GALE_REPULSE_META, GALE_REPULSE_RADIUS,
    GALE_REPULSE_SHIELD, GALE_REPULSE_SHIELD_SECONDS,
};
pub use resonant_chime::{
    RESONANT_CHIME_DURATION, RESONANT_CHIME_HEAL, RESONANT_CHIME_RADIUS, VESPER_PASSIVE,
    VesperState,
};
pub use tolling_bolt::{
    TOLLING_BOLT_ALLY_HASTE, TOLLING_BOLT_ALLY_HASTE_SECONDS, TOLLING_BOLT_DAMAGE,
    TOLLING_BOLT_HEAL, TOLLING_BOLT_META, TOLLING_BOLT_ROOT_SECONDS, TOLLING_BOLT_SPEED,
};

pub struct VesperKit;

impl HeroKit for VesperKit {
    fn id(&self) -> HeroId {
        HeroId::Vesper
    }

    fn slug(&self) -> &'static str {
        "vesper"
    }

    fn attack_style(&self) -> AttackStyle {
        AttackStyle::Ranged
    }

    fn collision_radii(&self) -> (f32, f32) {
        (0.48, 0.23)
    }

    fn passive_skill(&self) -> SkillId {
        SkillId::VesperResonantChime
    }

    fn passive(&self) -> &'static PassiveMeta {
        &VESPER_PASSIVE
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum VesperTransition {
    ChimeCrescendo,
    TollingBoltHeal,
    GaleRepulse,
    SanctuaryPlanted,
    SanctuaryDestroyed,
}

impl MatchState {
    pub(crate) fn step_vesper(&mut self, dt: f32) {
        self.step_sanctuary_zones(dt);
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use crate::{
        AbilityId, HeroId, MATCH_TICK_SECONDS, MatchCommand, MatchState, Player, RandomSeed,
        SimEvent, StatModifiers, StatusEffect, Team, TeamRole, VesperTransition,
    };

    fn vesper_team_match() -> (
        MatchState,
        crate::HeroInstanceId,
        crate::HeroInstanceId,
        crate::HeroInstanceId,
    ) {
        let mut game = MatchState::campaign_with_seed(
            [
                HeroId::Vesper,
                HeroId::Sable,
                HeroId::Brann,
                HeroId::Ione,
                HeroId::Pip,
            ],
            [
                HeroId::Brann,
                HeroId::Sable,
                HeroId::Ione,
                HeroId::Pip,
                HeroId::Kestral,
            ],
            RandomSeed::from_u64(39_102),
        );
        game.bots.clear();
        let vesper_id = TeamRole::Top.hero(Team::Tide);
        let ally_id = TeamRole::Mid.hero(Team::Tide);
        let enemy_id = TeamRole::Top.hero(Team::Gale);

        game.grant_xp(1500.0);
        for ability in [
            AbilityId::VesperTollingBolt,
            AbilityId::VesperDampeningSquall,
            AbilityId::VesperGaleRepulse,
            AbilityId::VesperEyeOfTheBell,
        ] {
            assert!(game.apply_command(MatchCommand::RankUp { ability }));
        }
        let anchor = Vec3::new(0.0, 1.0, 0.0);
        game.hero_instance_mut(vesper_id).unwrap().position = anchor;
        game.hero_instance_mut(ally_id).unwrap().position = anchor + Vec3::new(3.0, 0.0, 0.0);
        game.hero_instance_mut(enemy_id).unwrap().position = anchor + Vec3::new(-3.0, 0.0, 0.0);
        game.tick(MATCH_TICK_SECONDS);
        (game, vesper_id, ally_id, enemy_id)
    }

    fn release(game: &mut MatchState, ability: AbilityId) {
        assert!(game.cast(ability));
        for _ in 0..60 {
            game.tick(MATCH_TICK_SECONDS);
            if game.events.contains(&SimEvent::AbilityReleased(ability)) {
                return;
            }
        }
        panic!("{ability:?} did not release");
    }

    #[test]
    fn tolling_bolt_heals_ally_respecting_anti_heal_and_grants_haste() {
        let (mut game, _vesper_id, ally_id, _) = vesper_team_match();
        let ally = game.hero_instance_mut(ally_id).unwrap();
        ally.health = 250.0;
        ally.add_stat_mod(
            "test_anti_heal",
            StatModifiers {
                healing_received_mult: -0.40,
                ..Default::default()
            },
            5.0,
        );
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::X.to_array(),
        }));
        release(&mut game, AbilityId::VesperTollingBolt);

        let mut healed = false;
        for _ in 0..30 {
            game.tick(MATCH_TICK_SECONDS);
            if game
                .events
                .iter()
                .any(|ev| matches!(ev, SimEvent::Vesper(VesperTransition::TollingBoltHeal)))
            {
                healed = true;
                break;
            }
        }
        assert!(healed, "Tolling Bolt must heal allied hero on contact");
        let ally_after = game.hero_instance(ally_id).unwrap();
        // 55.0 * 0.60 = 33.0 HP restored under 40% anti-heal.
        let gained = ally_after.health - 250.0;
        assert!(
            (gained - 33.0).abs() < 1.0,
            "expected ~33.0 healed under 40% anti-heal, got {gained}"
        );
        assert!(Player::speed_multiplier(ally_after) > 1.15);
    }

    #[test]
    fn gale_repulse_knockback_scales_with_body_pushable_steadfast() {
        let (mut game, vesper_id, ally_id, brann_id) = vesper_team_match();
        let origin = game.hero_instance(vesper_id).unwrap().position;
        // Move ally clear of the knockback lane along +X / -X.
        game.hero_instance_mut(ally_id).unwrap().position = origin + Vec3::new(0.0, 0.0, 10.0);
        let sable_id = TeamRole::Jungler.hero(Team::Gale);
        game.hero_instance_mut(sable_id).unwrap().position = origin + Vec3::new(2.5, 0.0, 0.0);
        let brann = game.hero_instance_mut(brann_id).unwrap();
        brann.position = origin + Vec3::new(-2.5, 0.0, 0.0);
        brann.statuses.push(StatusEffect::Shield {
            amount: 120.0,
            remaining: 3.0,
        });

        release(&mut game, AbilityId::VesperGaleRepulse);

        let sable_pushed =
            (game.hero_instance(sable_id).unwrap().position.x - (origin.x + 2.5)).abs();
        let brann_pushed =
            (game.hero_instance(brann_id).unwrap().position.x - (origin.x - 2.5)).abs();
        assert!(sable_pushed > 2.5, "Sable pushed {sable_pushed}m");
        assert!(
            brann_pushed < sable_pushed * 0.6,
            "Steadfast Brann ({brann_pushed}m) must be pushed far less than Sable ({sable_pushed}m)"
        );
    }

    #[test]
    fn gale_repulse_respects_cc_immunity_for_knockback() {
        use crate::CrowdControllable;

        let (mut game, vesper_id, ally_id, enemy_id) = vesper_team_match();
        let origin = game.hero_instance(vesper_id).unwrap().position;
        game.hero_instance_mut(ally_id).unwrap().position = origin + Vec3::new(0.0, 0.0, 10.0);
        let enemy_start = origin + Vec3::new(-2.5, 0.0, 0.0);
        let enemy = game.hero_instance_mut(enemy_id).unwrap();
        enemy.position = enemy_start;
        enemy.grant_cc_immunity(5.0);
        let health_before = enemy.health;

        release(&mut game, AbilityId::VesperGaleRepulse);

        let enemy_after = game.hero_instance(enemy_id).unwrap();
        assert_eq!(
            enemy_after.position, enemy_start,
            "CC-immune enemy must not be displaced by Gale Repulse"
        );
        assert!(
            enemy_after.health < health_before,
            "CC-immune enemy should still take Gale Repulse damage"
        );
    }

    #[test]
    fn resonant_chime_respects_vertical_deck_guard() {
        let (mut game, vesper_id, ally_id, _) = vesper_team_match();
        let origin = game.hero_instance(vesper_id).unwrap().position;
        let ally = game.hero_instance_mut(ally_id).unwrap();
        ally.position = origin + Vec3::new(2.0, 4.0, 0.0);
        ally.health = 250.0;

        game.on_vesper_ability_cast(vesper_id);
        game.on_vesper_ability_cast(vesper_id);
        game.on_vesper_ability_cast(vesper_id);

        let ally_after = game.hero_instance(ally_id).unwrap();
        assert_eq!(
            ally_after.health, 250.0,
            "ally > 3.0m vertically away must not receive Resonant Chime crescendo heal"
        );
        assert!(
            (Player::speed_multiplier(ally_after) - 1.0).abs() < 1e-4,
            "ally > 3.0m vertically away must not receive Resonant Chime speed aura"
        );
    }

    #[test]
    fn plant_sanctuary_zone_rejects_dead_owner() {
        let (mut game, vesper_id, _, _) = vesper_team_match();
        let origin = game.hero_instance(vesper_id).unwrap().position;
        game.hero_instance_mut(vesper_id).unwrap().health = 0.0;
        assert!(!game.plant_sanctuary_zone(vesper_id, origin, 1.0));
        assert!(game.sanctuary_zones().is_empty());
    }
}
