mod common;

use crosswinds_sim::{
    AbilityId, AbilityRejection, ActiveChannel, BodyPushable, CcKind, CcOutcome, ChannelInterrupt,
    ChannelKind, CleanseFilter, CombatBody, CrowdControllable, DR_MIN_DURATION_SECONDS,
    DR_WINDOW_SECONDS, HeroId, InterruptPolicy, MATCH_TICK_SECONDS, MatchCommand, MatchState,
    Player, SimEvent, Slowable, StatModifiers, StatusEffect,
};
use glam::Vec3;

#[test]
fn stat_contributors_scale_vitals_damage_armor_cooldown_haste_speed_and_push() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Brann,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(42),
    );
    let base = game.hero.effective_stats();
    assert_eq!(base.max_health, game.hero.definition.health);
    assert_eq!(base.max_mana, game.hero.definition.mana);
    assert_eq!(base.attack_damage, game.hero.definition.attack_damage);
    assert_eq!(base.armor, 0.0);
    assert_eq!(base.cooldown_haste, 0.0);

    // Apply a tagged stat modifier buff.
    game.hero.add_stat_mod(
        "test_relic",
        StatModifiers {
            flat_health: 200.0,
            flat_mana: 100.0,
            flat_mana_regen: 12.0,
            flat_attack_damage: 25.0,
            ability_power_mult: 0.25,
            armor: 100.0,
            cooldown_haste: 100.0,
            move_speed_mult: 0.25,
            healing_received_mult: -0.40,
            push_transfer_bonus: 0.20,
        },
        5.0,
    );
    let boosted = game.hero.effective_stats();
    assert!((boosted.max_health - (base.max_health + 200.0)).abs() < 0.001);
    assert!((boosted.max_mana - (base.max_mana + 100.0)).abs() < 0.001);
    assert!((boosted.mana_regen - (base.mana_regen + 12.0)).abs() < 0.001);
    assert!((boosted.attack_damage - (base.attack_damage + 25.0)).abs() < 0.001);
    assert!((boosted.ability_power_scale - 1.25).abs() < 0.001);
    assert!((boosted.push_transfer - (base.push_transfer + 0.20)).abs() < 0.001);
    assert!((game.hero.push_transfer() - boosted.push_transfer).abs() < 0.001);

    // Armor mitigation halves raw incoming damage at 100 armor.
    let hp_before = game.hero.health;
    let dealt = game.hero.take_damage(100.0);
    assert!((dealt - 50.0).abs() < 0.001);
    assert!((game.hero.health - (hp_before - 50.0)).abs() < 0.001);

    // Anti-heal (-40%) scales HeroState::heal to 60%.
    let healed = game.hero.heal(100.0);
    assert!((healed - 60.0).abs() < 0.001);

    // Mana regen uses effective mana_regen and caps at boosted max_mana.
    game.hero.mana = base.max_mana;
    game.tick(1.0);
    assert!((game.hero.mana - (base.max_mana + 20.0)).abs() < 0.05);

    // Cooldown haste (100) halves ability cooldowns on release, and ability_power_mult scales damage.
    game.hero.position = Vec3::new(-4.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(-2.0, 1.0, 0.0);
    let enemy_hp = game.enemy.health;
    common::release(&mut game, AbilityId::BrannAnchorSweep);
    assert!(
        (game.enemy.health - (enemy_hp - 76.0 * 1.25)).abs() < 0.01,
        "expected AP-scaled sweep damage: got {}",
        enemy_hp - game.enemy.health
    );
    let slot = game
        .hero
        .abilities()
        .position(|(def, _)| def.id == AbilityId::BrannAnchorSweep)
        .unwrap();
    let base_cd = game.hero.definition.abilities[slot].ranks[0].cooldown;
    let actual_cd = game.hero.abilities().nth(slot).unwrap().1.cooldown;
    assert!(
        (actual_cd - base_cd * 0.5).abs() < 0.1,
        "expected 50% cooldown with 100 haste: base={base_cd}, actual={actual_cd}"
    );

    // Clear AnchorSweep recovery window before testing basic attack.
    game.tick(0.3);

    // Melee basic attack uses effective attack_damage (+25 AD).
    let enemy_hp = game.enemy.health;
    game.hero.attack_cooldown = 0.0;
    game.hero.position = Vec3::new(-3.5, 1.0, 0.0);
    game.enemy.position = Vec3::new(-2.0, 1.0, 0.0);
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    assert!(game.attack());
    for _ in 0..30 {
        game.tick(MATCH_TICK_SECONDS);
    }
    assert!(
        (game.enemy.health - (enemy_hp - boosted.attack_damage)).abs() < 0.01,
        "expected boosted melee AD {}",
        boosted.attack_damage
    );

    // Movement speed multiplier increases authoritative displacement.
    let start = Vec3::new(0.0, 1.0, 0.0);
    game.hero.position = start;
    assert!(game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    let boosted_step = game.hero.position.distance(start);
    game.hero.statuses.clear();
    game.hero.position = start;
    assert!(game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    let base_step = game.hero.position.distance(start);
    assert!((boosted_step / base_step - 1.25).abs() < 0.01);

    // Expiring flat_health/flat_mana stat mods clamp vitals back to base caps on tick.
    game.hero.add_stat_mod(
        "temp_hp",
        StatModifiers {
            flat_health: 200.0,
            flat_mana: 100.0,
            ..Default::default()
        },
        0.5,
    );
    game.hero.health = base.max_health + 180.0;
    game.hero.mana = base.max_mana + 80.0;
    game.tick(0.6);
    assert_eq!(game.hero.health, base.max_health);
    assert_eq!(game.hero.mana, base.max_mana);
}

#[test]
fn hard_cc_gates_movement_attacks_casts_and_interrupts_windups() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Sable,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(7),
    );
    let hero_id = game.hero.instance;
    let source = game.enemy.combatant();
    let ability = AbilityId::SablePiercingShot;
    common::unlock(&mut game, ability);

    // Root blocks movement, allows basic attack and cast.
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Root, 1.5),
        CcOutcome::Applied { .. }
    ));
    assert!(game.hero.cc_mask().rooted);
    let start = game.hero.position;
    assert!(!game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    assert_eq!(game.hero.position, start);
    assert!(game.cast(ability));
    // Silence mid-windup cancels the in-progress cast and rejects new casts.
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Silence, 1.5),
        CcOutcome::Applied { .. }
    ));
    game.tick(MATCH_TICK_SECONDS);
    assert!(
        game.events
            .iter()
            .any(|event| matches!(event, SimEvent::AbilityCanceled(id) if *id == ability))
    );
    assert!(!game.apply_command(MatchCommand::Cast { ability }));
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::AbilityRejected {
            ability: rejected,
            reason: AbilityRejection::CrowdControlled,
        } if *rejected == ability
    )));
    // Cleanse root only? HardCcOnly clears both root & silence. Let's test silence allows movement & basic attacks.
    assert_eq!(game.cleanse_hero(hero_id, CleanseFilter::HardCcOnly), 2);
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Silence, 1.5),
        CcOutcome::Applied { .. }
    ));
    assert!(game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    assert!(game.attack());

    // Stun cancels pending basic attack windup and blocks Move, BasicAttack, and Cast.
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Stun, 1.5),
        CcOutcome::Applied { .. }
    ));
    game.tick(MATCH_TICK_SECONDS);
    assert!(
        game.events
            .iter()
            .any(|event| matches!(event, SimEvent::AttackCanceled { .. }))
    );
    assert!(!game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    assert!(!game.apply_command(MatchCommand::BasicAttack));
    assert!(!game.apply_command(MatchCommand::Cast { ability }));
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::AbilityRejected {
            ability: rejected,
            reason: AbilityRejection::CrowdControlled,
        } if *rejected == ability
    )));
}

#[test]
fn diminishing_returns_immunity_and_cleanse_filters_work_deterministically() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Brann,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(99),
    );
    let hero_id = game.hero.instance;
    let source = game.enemy.combatant();

    // 1st hard CC: 1.0x
    assert_eq!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Stun, 1.0),
        CcOutcome::Applied {
            effective_duration: 1.0,
            dr_stacks: 0,
        }
    );
    game.tick(1.1);
    assert!(!game.hero.cc_mask().stunned);

    // 2nd hard CC within 10s: 0.65x
    assert_eq!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Root, 1.0),
        CcOutcome::Applied {
            effective_duration: 0.65,
            dr_stacks: 1,
        }
    );
    game.tick(0.7);

    // 3rd hard CC within 10s: 0.40x, floored at 0.35s for a 0.6s stun
    assert_eq!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Stun, 0.6),
        CcOutcome::Applied {
            effective_duration: DR_MIN_DURATION_SECONDS,
            dr_stacks: 2,
        }
    );

    // Wait out rolling 10s DR window -> DR resets.
    game.tick(DR_WINDOW_SECONDS + 0.1);
    assert_eq!(game.hero.cc_dr_stacks(), 0);

    // Immunity blocks both slow and hard CC without advancing DR.
    game.hero.grant_cc_immunity(2.0);
    assert!(game.hero.cc_mask().cc_immune);
    assert!(!game.hero.apply_slow(0.5, 1.5));
    assert_eq!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Slow { multiplier: 0.5 }, 1.5),
        CcOutcome::BlockedByImmunity
    );
    assert_eq!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Stun, 1.5),
        CcOutcome::BlockedByImmunity
    );
    assert_eq!(game.hero.cc_dr_stacks(), 0);
    game.tick(2.1);
    assert!(!game.hero.cc_mask().cc_immune);

    // Cleanse filters remove only the targeted CC class and preserve buffs.
    game.hero.statuses.push(StatusEffect::Haste {
        multiplier: 1.25,
        remaining: 5.0,
    });
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Slow { multiplier: 0.5 }, 3.0),
        CcOutcome::Applied { .. }
    ));
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Root, 3.0),
        CcOutcome::Applied { .. }
    ));
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Silence, 3.0),
        CcOutcome::Applied { .. }
    ));

    // SlowsOnly clears slow, preserves root & silence.
    assert_eq!(game.cleanse_hero(hero_id, CleanseFilter::SlowsOnly), 1);
    assert!(!game.hero.cc_mask().slowed);
    assert!(game.hero.cc_mask().rooted);
    assert!(game.hero.cc_mask().silenced);
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::CrowdControlCleansed {
            filter: CleanseFilter::SlowsOnly,
            removed: 1,
            ..
        }
    )));

    // Re-apply slow, then HardCcOnly clears root & silence while keeping slow.
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Slow { multiplier: 0.5 }, 3.0),
        CcOutcome::Applied { .. }
    ));
    assert_eq!(game.cleanse_hero(hero_id, CleanseFilter::HardCcOnly), 2);
    assert!(game.hero.cc_mask().slowed);
    assert!(!game.hero.cc_mask().rooted);
    assert!(!game.hero.cc_mask().silenced);

    // AllCc clears slow + stun while keeping Haste buff.
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Stun, 2.0),
        CcOutcome::Applied { .. }
    ));
    assert_eq!(game.cleanse_hero(hero_id, CleanseFilter::AllCc), 2);
    assert!(!game.hero.cc_mask().has_any_cc());
    assert!(
        game.hero
            .statuses
            .iter()
            .any(|s| matches!(s, StatusEffect::Haste { .. }))
    );
}

#[test]
fn brann_shockwave_inner_ring_stuns_enemy_hero_and_emits_cc_event() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Brann,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(13),
    );
    game.hero.position = Vec3::new(-4.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(-2.0, 1.0, 0.0);
    game.grant_xp(1500.0);
    assert!(game.apply_command(MatchCommand::RankUp {
        ability: AbilityId::BrannShockwave,
    }));
    common::release(&mut game, AbilityId::BrannShockwave);
    let mut saw_stun_event = false;
    for _ in 0..20 {
        game.tick(MATCH_TICK_SECONDS);
        if game.events.iter().any(|event| {
            matches!(
                event,
                SimEvent::CrowdControlApplied {
                    kind: CcKind::Stun,
                    ..
                }
            )
        }) {
            saw_stun_event = true;
            break;
        }
    }
    assert!(
        saw_stun_event,
        "BrannShockwave inner ring should emit CrowdControlApplied(Stun)"
    );
    assert!(game.enemy.cc_mask().stunned);
}

#[test]
fn channel_action_completes_or_cancels_according_to_interrupt_policy() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Sable,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(21),
    );
    let hero_id = game.hero.instance;
    let source = game.enemy.combatant();

    // Uninterrupted Recall completes cleanly.
    assert!(game.start_hero_channel(hero_id, ActiveChannel::recall(1.0)));
    game.tick(0.5);
    assert!(game.hero.active_channel().is_some());
    game.tick(0.55);
    assert!(game.hero.active_channel().is_none());
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::ChannelCompleted {
            hero,
            kind: ChannelKind::Recall
        } if *hero == hero_id
    )));

    // Recall cancels on movement.
    assert!(game.start_hero_channel(hero_id, ActiveChannel::recall(4.0)));
    assert!(game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    assert!(game.hero.active_channel().is_none());
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::ChannelInterrupted {
            hero,
            kind: ChannelKind::Recall,
            reason: ChannelInterrupt::Moved
        } if *hero == hero_id
    )));

    // Recall cancels on damage, and soft Slow does NOT interrupt it.
    assert!(game.start_hero_channel(hero_id, ActiveChannel::recall(4.0)));
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Slow { multiplier: 0.6 }, 1.0),
        CcOutcome::Applied { .. }
    ));
    assert!(
        game.hero.active_channel().is_some(),
        "soft slow should not cancel Recall"
    );
    let mut events = std::mem::take(&mut game.events);
    game.hero.receive_hit(source, 25.0, &mut events);
    game.events = events;
    assert!(game.hero.active_channel().is_none());
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::ChannelInterrupted {
            hero,
            kind: ChannelKind::Recall,
            reason: ChannelInterrupt::Damaged
        } if *hero == hero_id
    )));

    // Recall cancels on hard CC.
    assert!(game.start_hero_channel(hero_id, ActiveChannel::recall(4.0)));
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Silence, 1.0),
        CcOutcome::Applied { .. }
    ));
    assert!(game.hero.active_channel().is_none());
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::ChannelInterrupted {
            hero,
            kind: ChannelKind::Recall,
            reason: ChannelInterrupt::HardCc(CcKind::Silence)
        } if *hero == hero_id
    )));
    assert_eq!(game.cleanse_hero(hero_id, CleanseFilter::AllCc), 2);

    // Hard-CC-only channel survives movement and damage, cancels on stun.
    assert!(game.start_hero_channel(
        hero_id,
        ActiveChannel::new(ChannelKind::Recall, 3.0, InterruptPolicy::hard_cc_only()),
    ));
    assert!(game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    game.hero.take_damage(15.0);
    assert!(game.hero.active_channel().is_some());
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Stun, 1.0),
        CcOutcome::Applied { .. }
    ));
    assert!(game.hero.active_channel().is_none());
}

#[test]
fn rank_3_snaring_line_applies_both_slow_and_root_and_emits_cc_events() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Sable,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(31),
    );
    game.grant_xp(1500.0);
    for _ in 0..3 {
        assert!(game.apply_command(MatchCommand::RankUp {
            ability: AbilityId::SableSnaringLine,
        }));
    }
    game.enemy.position = Vec3::new(0.0, 1.0, 0.0);
    common::release(&mut game, AbilityId::SableSnaringLine);
    let mut saw_slow = false;
    let mut saw_root = false;
    for _ in 0..25 {
        game.tick(MATCH_TICK_SECONDS);
        for event in &game.events {
            if let SimEvent::CrowdControlApplied { kind, .. } = event {
                match kind {
                    CcKind::Slow { .. } => saw_slow = true,
                    CcKind::Root => saw_root = true,
                    _ => {}
                }
            }
        }
        if saw_slow && saw_root {
            break;
        }
    }
    assert!(saw_slow && saw_root);
    assert!(game.enemy.cc_mask().slowed);
    assert!(game.enemy.cc_mask().rooted);
}

#[test]
fn failed_casts_preserve_channel_while_valid_direct_cast_and_shockwave_interrupt_with_events() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Sable,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(55),
    );
    let hero_id = game.hero.instance;
    let source = game.enemy.combatant();
    let locked_ability = AbilityId::SablePiercingShot;

    // Start Recall; attempting a locked cast must NOT cancel Recall.
    assert!(game.start_hero_channel(hero_id, ActiveChannel::recall(4.0)));
    assert!(!game.apply_command(MatchCommand::Cast {
        ability: locked_ability,
    }));
    assert!(
        game.hero.active_channel().is_some(),
        "failed cast (locked ability) must not cancel active Recall"
    );
    assert!(
        !game
            .events
            .iter()
            .any(|event| matches!(event, SimEvent::ChannelInterrupted { .. }))
    );

    // Root blocks movement but does NOT interrupt stationary channels.
    assert!(matches!(
        game.apply_cc_to_hero(source, hero_id, CcKind::Root, 1.0),
        CcOutcome::Applied { .. }
    ));
    assert!(
        game.hero.active_channel().is_some(),
        "Root must not interrupt Recall"
    );

    // Unlocking and invoking MatchState::cast() directly DOES interrupt Recall and emit ChannelInterrupted.
    common::unlock(&mut game, locked_ability);
    game.events.clear();
    assert!(game.cast(locked_ability));
    assert!(game.hero.active_channel().is_none());
    assert!(game.events.iter().any(|event| matches!(
        event,
        SimEvent::ChannelInterrupted {
            hero,
            kind: ChannelKind::Recall,
            reason: ChannelInterrupt::AttackOrCast,
        } if *hero == hero_id
    )));

    // BrannShockwave inner-ring stun on a hero in a hard_cc_only channel emits ChannelInterrupted.
    let mut brann_game = MatchState::on_map_with_seed(
        HeroId::Brann,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(56),
    );
    brann_game.hero.position = Vec3::new(-4.0, 1.0, 0.0);
    brann_game.enemy.position = Vec3::new(-2.0, 1.0, 0.0);
    let enemy_id = brann_game.enemy.instance;
    assert!(brann_game.start_hero_channel(
        enemy_id,
        ActiveChannel::new(ChannelKind::Recall, 4.0, InterruptPolicy::hard_cc_only()),
    ));
    brann_game.grant_xp(1500.0);
    assert!(brann_game.apply_command(MatchCommand::RankUp {
        ability: AbilityId::BrannShockwave,
    }));
    common::release(&mut brann_game, AbilityId::BrannShockwave);
    let mut saw_interrupt = false;
    for _ in 0..20 {
        brann_game.tick(MATCH_TICK_SECONDS);
        if brann_game.events.iter().any(|event| {
            matches!(
                event,
                SimEvent::ChannelInterrupted {
                    hero,
                    kind: ChannelKind::Recall,
                    reason: ChannelInterrupt::HardCc(CcKind::Stun),
                } if *hero == enemy_id
            )
        }) {
            saw_interrupt = true;
            break;
        }
    }
    assert!(
        saw_interrupt,
        "Shockwave stun must emit ChannelInterrupted for hard_cc_only channel"
    );
    assert!(brann_game.enemy.active_channel().is_none());
}

#[test]
fn lethal_hits_and_non_finite_durations_do_not_apply_cc_or_emit_spurious_events() {
    let mut game = MatchState::on_map_with_seed(
        HeroId::Sable,
        common::arena(),
        crosswinds_sim::RandomSeed::from_u64(77),
    );
    // NaN / non-positive durations are rejected safely.
    assert_eq!(
        game.enemy.apply_cc(CcKind::Stun, f32::NAN),
        CcOutcome::IgnoredWeaker
    );
    assert!(!game.enemy.cc_mask().stunned);
    game.enemy.grant_cc_immunity(f32::NAN);
    assert!(!game.enemy.cc_mask().cc_immune);

    // Lethal Snaring Line hit must NOT apply slow/CC to the dead hero or emit CrowdControlApplied.
    game.enemy.position = Vec3::new(0.0, 1.0, 0.0);
    game.enemy.health = 5.0;
    common::release(&mut game, AbilityId::SableSnaringLine);
    let mut saw_cc_on_corpse = false;
    for _ in 0..25 {
        game.tick(MATCH_TICK_SECONDS);
        if game
            .events
            .iter()
            .any(|event| matches!(event, SimEvent::CrowdControlApplied { .. }))
        {
            saw_cc_on_corpse = true;
        }
        if !game.enemy.is_alive() {
            break;
        }
    }
    assert!(!game.enemy.is_alive());
    assert!(
        !saw_cc_on_corpse,
        "lethal Snaring Line must not emit CrowdControlApplied on dead target"
    );
    assert!(!game.enemy.cc_mask().has_any_cc());
    assert_eq!(game.enemy.cc_dr_stacks(), 0);
}
