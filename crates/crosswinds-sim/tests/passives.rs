mod common;

use crosswinds_sim::{
    AbilityId, BodyPushable, HeroId, MatchCommand, MatchState, PassiveTriggerKind, Player,
    SimEvent, Slowable,
};
use glam::Vec3;

#[test]
fn brann_deadweight_momentum_builds_ballast_and_triggers_anchor_slam() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(2.0, 1.0, 0.0);
    game.tick(1.0 / 60.0);

    // Put Guard Stance on cooldown so Anchor Slam's 1.0s refund is observable.
    common::release(&mut game, AbilityId::BrannGuardStance);
    assert!(
        game.hero.push_transfer() < 0.2,
        "Steadfast reduces push_transfer while shielded"
    );
    for _ in 0..15 {
        game.tick(1.0 / 60.0);
    }
    let guard_cd_before = game.hero.ability_states()[1].cooldown;

    // 3 melee hits build 3 Ballast stacks.
    for _ in 0..3 {
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(2.0, 1.0, 0.0);
        game.hero.attack_cooldown = 0.0;
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::X.to_array(),
        }));
        assert!(game.apply_command(MatchCommand::BasicAttack {}));
        for _ in 0..36 {
            game.tick(1.0 / 60.0);
        }
    }
    assert_eq!(game.brann_ballast_stacks(game.hero.instance), 3);

    // 4th melee hit triggers Anchor Slam: +20 bonus damage, slow, and 1.0s Guard cooldown refund.
    let hp_before = game.enemy.health;
    game.hero.attack_cooldown = 0.0;
    assert!(game.apply_command(MatchCommand::BasicAttack {}));
    let mut slammed = false;
    for _ in 0..36 {
        game.tick(1.0 / 60.0);
        slammed |= game.events.iter().any(|e| {
            matches!(
                e,
                SimEvent::PassiveTriggered {
                    kind: PassiveTriggerKind::BrannAnchorSlam,
                    ..
                }
            )
        });
    }
    assert!(slammed, "4th hit should trigger Anchor Slam");
    assert!(game.enemy.is_slowed());
    assert!(game.enemy.health <= hp_before - 74.9);
    assert!(game.hero.ability_states()[1].cooldown < guard_cd_before - 0.9);
}

#[test]
fn sable_rigging_rhythm_fires_twin_shot_and_grants_tailwind_on_slowed_target() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-4.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(4.0, 1.0, 0.0);
    game.tick(1.0 / 60.0);

    // Slow enemy with Snaring Line, which also arms Twin-Rig Shot.
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::SableSnaringLine);
    for _ in 0..25 {
        game.tick(1.0 / 60.0);
    }
    assert!(game.enemy.is_slowed());
    assert!(game.hero.skill_is_ready(
        crosswinds_sim::SkillId::SableRiggingRhythm,
        crosswinds_sim::SkillType::SkillPassive,
    ));

    let hp_before = game.enemy.health;
    assert!(game.apply_command(MatchCommand::BasicAttack {}));
    let mut fired_twin = false;
    let mut tailwind = false;
    for _ in 0..35 {
        game.tick(1.0 / 60.0);
        for e in &game.events {
            if matches!(
                e,
                SimEvent::PassiveTriggered {
                    kind: PassiveTriggerKind::SableTwinRigFired,
                    ..
                }
            ) {
                fired_twin = true;
            }
            if matches!(
                e,
                SimEvent::PassiveTriggered {
                    kind: PassiveTriggerKind::SableTailwind,
                    ..
                }
            ) {
                tailwind = true;
            }
        }
    }
    assert!(fired_twin, "Twin-Rig Shot should fire after an ability");
    assert!(tailwind, "Hitting a slowed target should grant Tailwind");
    // 1.0x + 0.45x basic attack damage (~60.9)
    assert!(game.enemy.health <= hp_before - 60.0);
    assert!(game.hero.speed_multiplier() > 1.1);
}

#[test]
fn ione_static_charge_detonates_arc_flash_and_doubles_in_own_zone() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    game.hero.position = Vec3::new(-4.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(4.0, 1.0, 0.0);
    game.tick(1.0 / 60.0);

    // Place Ground Slow centered 1m in front of Ione (Eye of the Storm -> 2 Static stacks per basic).
    assert!(game.apply_command(MatchCommand::AimAt {
        point: [game.hero.position.x + 1.0, 0.0, game.hero.position.z],
    }));
    common::release(&mut game, AbilityId::IoneGroundSlow);
    for _ in 0..15 {
        game.tick(1.0 / 60.0);
    }
    assert!(
        game.hero
            .is_in_own_zone(&game, crosswinds_sim::SkillId::IoneGroundSlow)
    );
    assert!(
        game.hero
            .is_in_own_zone(&game, crosswinds_sim::SkillId::IoneStaticCharge)
    );
    assert!(
        !game
            .hero
            .is_in_own_zone(&game, crosswinds_sim::SkillId::IoneStormZone)
    );
    game.hero.mana = 200.0;

    // 1st basic inside own zone grants 2 Static stacks.
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    assert!(game.apply_command(MatchCommand::BasicAttack {}));
    for _ in 0..35 {
        game.tick(1.0 / 60.0);
    }
    assert_eq!(
        game.ione_static_stacks(game.hero.instance, game.enemy.instance),
        2
    );

    // 2nd basic triggers Arc Flash (+35 bonus damage and +15 mana).
    let hp_before = game.enemy.health;
    let mana_before = game.hero.mana;
    game.hero.attack_cooldown = 0.0;
    assert!(game.apply_command(MatchCommand::BasicAttack {}));
    let mut arc_flash = false;
    for _ in 0..35 {
        game.tick(1.0 / 60.0);
        arc_flash |= game.events.iter().any(|e| {
            matches!(
                e,
                SimEvent::PassiveTriggered {
                    kind: PassiveTriggerKind::IoneArcFlash,
                    ..
                }
            )
        });
    }
    assert!(arc_flash, "3rd Static stack should trigger Arc Flash");
    assert!(game.enemy.health <= hp_before - (38.0 + 35.0) + 0.1);
    assert!(game.hero.mana > mana_before + 10.0);
}
