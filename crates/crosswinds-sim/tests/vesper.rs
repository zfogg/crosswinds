mod common;

use crosswinds_sim::{
    ABILITY_META, AbilityId, CcKind, CleanseFilter, CrowdControllable, Damageable, HeroDefinition,
    HeroId, MATCH_TICK_SECONDS, MatchCommand, MatchState, PassiveTriggerKind, Player, RandomSeed,
    SANCTUARY_RADIUS, SimEvent, SkillId, SkillShape, SkillType, Slowable, Team, VesperTransition,
    ZoneKind,
};
use glam::Vec3;

fn vesper_arena_match() -> MatchState {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Vesper,
        common::arena(),
        RandomSeed::from_u64(39_001),
    );
    game.grant_xp(1500.0);
    for ability in [
        AbilityId::VesperTollingBolt,
        AbilityId::VesperDampeningSquall,
        AbilityId::VesperGaleRepulse,
        AbilityId::VesperEyeOfTheBell,
    ] {
        assert!(game.apply_command(MatchCommand::RankUp { ability }));
    }
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(5.0, 1.0, 0.0);
    game.tick(MATCH_TICK_SECONDS);
    game
}

#[test]
fn vesper_roster_and_skill_shapes_use_debuff_and_buff_debuff_zones() {
    let def = HeroDefinition::catalog()
        .get(HeroId::Vesper)
        .expect("Vesper in roster.ron");
    assert_eq!(def.name, "Vesper, the Bell-Warden");
    assert_eq!(HeroId::Vesper.kit().slug(), "vesper");
    assert_eq!(
        HeroId::Vesper.kit().passive_skill(),
        SkillId::VesperResonantChime
    );
    assert_eq!(
        AbilityId::VesperTollingBolt.meta().reach.shape(),
        SkillShape::LineShot
    );
    assert_eq!(
        AbilityId::VesperDampeningSquall.meta().reach.shape(),
        SkillShape::DebuffZone
    );
    assert_eq!(
        AbilityId::VesperGaleRepulse.meta().reach.shape(),
        SkillShape::RingArea
    );
    assert_eq!(
        AbilityId::VesperEyeOfTheBell.meta().reach.shape(),
        SkillShape::BuffDebuffZone
    );
    assert!(
        ABILITY_META
            .iter()
            .any(|m| m.reach.shape() == SkillShape::DebuffZone)
    );
    assert!(
        ABILITY_META
            .iter()
            .any(|m| m.reach.shape() == SkillShape::BuffDebuffZone)
    );
}

#[test]
fn resonant_chime_builds_stacks_grants_haste_and_crescendo_heals() {
    let mut game = vesper_arena_match();
    let vesper_id = game.hero.instance;
    game.hero.health = 320.0;
    let base_speed = game.hero.effective_stats().move_speed_scale;

    // 1st cast: Tolling Bolt aimed away -> 1 chime stack + Resonant Chime aura.
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::Z.to_array(),
    }));
    common::release(&mut game, AbilityId::VesperTollingBolt);
    assert_eq!(game.vesper_chime_stacks(vesper_id), 1);
    assert!(game.hero.effective_stats().move_speed_scale > base_speed + 0.14);
    assert!(game.hero.effective_stats().cooldown_haste >= 17.0);
    assert!(game.events.iter().any(|ev| matches!(
        ev,
        SimEvent::PassiveTriggered {
            owner,
            kind: PassiveTriggerKind::VesperResonantChime,
            ..
        } if *owner == vesper_id
    )));

    // Wait for recovery window (0.18s) before 2nd cast.
    for _ in 0..16 {
        game.tick(MATCH_TICK_SECONDS);
    }

    // 2nd cast: Gale Repulse -> 2 stacks, priming Resonant Chime passive ready state.
    common::release(&mut game, AbilityId::VesperGaleRepulse);
    assert_eq!(game.vesper_chime_stacks(vesper_id), 2);
    assert!(
        game.hero
            .skill_is_ready(SkillId::VesperResonantChime, SkillType::SkillPassive)
    );

    // Wait for recovery window (0.18s) before 3rd cast.
    for _ in 0..16 {
        game.tick(MATCH_TICK_SECONDS);
    }

    // 3rd cast: Dampening Squall -> consumes 3rd stack and triggers Chime Crescendo heal!
    let hp_before = game.hero.health;
    assert!(game.apply_command(MatchCommand::AimAt {
        point: [0.0, 0.0, 6.0],
    }));
    common::release(&mut game, AbilityId::VesperDampeningSquall);
    assert_eq!(game.vesper_chime_stacks(vesper_id), 0);
    assert!(
        game.events
            .iter()
            .any(|ev| matches!(ev, SimEvent::Vesper(VesperTransition::ChimeCrescendo)))
    );
    assert!(game.hero.health > hp_before + 25.0);
}

#[test]
fn tolling_bolt_roots_enemy_and_blocks_movement() {
    let mut game = vesper_arena_match();
    let enemy_hp_before = game.enemy.health;
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::VesperTollingBolt);
    let mut saw_root = false;
    for _ in 0..30 {
        game.tick(MATCH_TICK_SECONDS);
        if game.events.iter().any(|ev| {
            matches!(
                ev,
                SimEvent::CrowdControlApplied {
                    kind: CcKind::Root,
                    ..
                }
            )
        }) {
            saw_root = true;
            break;
        }
    }
    assert!(saw_root, "Tolling Bolt must root enemy hero");
    assert!(game.enemy.health < enemy_hp_before - 40.0);
    assert!(game.enemy.cc_mask().rooted);

    // Movement command while rooted must keep the rooted hero stationary.
    let enemy_id = game.enemy.instance;
    let rooted_pos = game.enemy.position;
    game.step_campaign([(
        enemy_id,
        MatchCommand::Move {
            direction: [0.0, 0.0, 1.0],
        },
    )]);
    assert!(
        game.enemy.position.distance(rooted_pos) < 0.001,
        "rooted hero must not move: before={rooted_pos:?}, after={:?}",
        game.enemy.position
    );
}

#[test]
fn dampening_squall_silences_once_and_applies_anti_heal_and_slow_stat_debuff() {
    let mut game = vesper_arena_match();
    let enemy_pos = game.enemy.position;
    assert!(game.apply_command(MatchCommand::AimAt {
        point: [enemy_pos.x, 0.0, enemy_pos.z],
    }));
    common::release(&mut game, AbilityId::VesperDampeningSquall);
    assert_eq!(game.zones().len(), 1);
    assert_eq!(game.zones()[0].kind, ZoneKind::DampeningSquall);
    assert!(
        game.ground_areas()
            .any(|area| area.skill_source() == Some(SkillId::VesperDampeningSquall))
    );

    // Step 1.2s (> 2 pulses): enemy must be silenced once on entry without re-stacking DR repeatedly.
    let mut silence_events = 0;
    for _ in 0..72 {
        game.tick(MATCH_TICK_SECONDS);
        silence_events += game
            .events
            .iter()
            .filter(|ev| {
                matches!(
                    ev,
                    SimEvent::CrowdControlApplied {
                        kind: CcKind::Silence,
                        ..
                    }
                )
            })
            .count();
    }
    assert_eq!(
        silence_events, 1,
        "Dampening Squall must silence each enemy once per zone cast"
    );
    let enemy_stats = game.enemy.effective_stats();
    assert!(
        (enemy_stats.healing_received_scale - 0.60).abs() < 0.01,
        "expected 40% anti-heal, got {}",
        enemy_stats.healing_received_scale
    );
    assert!(enemy_stats.move_speed_scale < 0.85);
}

#[test]
fn gale_repulse_peels_enemy_shields_vesper_and_cleanses_only_slows() {
    let mut game = vesper_arena_match();
    game.enemy.position = Vec3::new(2.5, 1.0, 0.0);
    // Apply a slow AND a root to Vesper to verify Gale Repulse cleanses ONLY slows.
    game.hero.apply_slow(0.5, 3.0);
    game.hero.apply_cc(CcKind::Root, 2.0);
    assert!(game.hero.is_slowed());
    assert!(game.hero.cc_mask().rooted);

    let enemy_hp_before = game.enemy.health;
    common::release(&mut game, AbilityId::VesperGaleRepulse);
    let pushed_dist = game.enemy.position.x - 2.5;
    assert!(pushed_dist > 2.8, "enemy pushed {pushed_dist}m");
    assert!(game.enemy.health < enemy_hp_before - 30.0);
    assert!(game.enemy.is_slowed());
    assert!(game.hero.shield_amount() >= 44.0);
    assert!(!game.hero.is_slowed(), "Gale Repulse must cleanse slows");
    assert!(
        game.hero.cc_mask().rooted,
        "SlowsOnly cleanse must preserve hard CC"
    );
    assert!(game.events.iter().any(|ev| matches!(
        ev,
        SimEvent::CrowdControlCleansed {
            filter: CleanseFilter::SlowsOnly,
            removed,
            ..
        } if *removed >= 1
    )));
}

#[test]
fn eye_of_the_bell_buffs_vesper_debuffs_enemy_and_can_be_destroyed() {
    let mut game = vesper_arena_match();
    let center = Vec3::new(1.5, 0.0, 0.0);
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.hero.health = 320.0;
    game.enemy.position = Vec3::new(3.0, 1.0, 0.0);
    let enemy_hp_before = game.enemy.health;

    assert!(game.apply_command(MatchCommand::AimAt {
        point: [center.x, 0.0, center.z],
    }));
    common::release(&mut game, AbilityId::VesperEyeOfTheBell);

    assert_eq!(game.sanctuary_zones().len(), 1);
    assert_eq!(game.sanctuary_zones()[0].radius, SANCTUARY_RADIUS);
    assert!(game.hero.is_in_own_zone(&game, SkillId::VesperEyeOfTheBell));
    assert!(
        game.events
            .iter()
            .any(|ev| matches!(ev, SimEvent::Vesper(VesperTransition::SanctuaryPlanted)))
    );

    // Initial toll silences enemy and applies simultaneous ally buff + enemy debuff.
    let vesper_stats = game.hero.effective_stats();
    let enemy_stats = game.enemy.effective_stats();
    assert!(vesper_stats.armor >= 25.0);
    assert!(vesper_stats.cooldown_haste >= 20.0);
    assert!(enemy_stats.armor <= -15.0);
    assert!((enemy_stats.healing_received_scale - 0.65).abs() < 0.01);
    assert!(game.enemy.cc_mask().silenced);

    // Advance 1.1s so the 1.0s periodic heal/damage pulse fires.
    for _ in 0..66 {
        game.tick(MATCH_TICK_SECONDS);
    }
    assert!(
        game.hero.health > 335.0,
        "Sanctuary must pulse ally healing"
    );
    assert!(
        game.enemy.health < enemy_hp_before - 18.0,
        "Sanctuary must pulse enemy damage"
    );

    // Verify Damageable allegiance contract and destruction via enemy attacks.
    assert!(game.sanctuary_zones()[0].can_be_damaged_by(Team::Gale));
    assert!(!game.sanctuary_zones()[0].can_be_damaged_by(Team::Tide));

    let enemy_id = game.enemy.instance;
    let bell_center = game.sanctuary_zones()[0].center;
    game.enemy.position = bell_center + Vec3::new(2.2, 1.0, 0.0);
    let mut destroyed = false;
    for _ in 0..10 {
        game.enemy.attack_cooldown = 0.0;
        game.step_campaign([
            (
                enemy_id,
                MatchCommand::Aim {
                    direction: Vec3::NEG_X.to_array(),
                },
            ),
            (enemy_id, MatchCommand::BasicAttack),
        ]);
        for _ in 0..30 {
            game.step_campaign([]);
            if game
                .events
                .iter()
                .any(|ev| matches!(ev, SimEvent::Vesper(VesperTransition::SanctuaryDestroyed)))
            {
                destroyed = true;
                break;
            }
        }
        if destroyed {
            break;
        }
    }
    assert!(destroyed, "Enemy attacks must destroy Eye of the Bell");
    assert!(game.sanctuary_zones().is_empty());
}
