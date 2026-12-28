use std::collections::BTreeSet;

use crosswinds_sim::{
    AEGIS_STASIS_DURATION_SECONDS, AnchorState, BREEZE_STRIDE_MOVE_BONUS,
    BREEZE_STRIDE_OOC_SECONDS, BountySource, CcKind, CcOutcome, ChannelAction, ChannelInterrupt,
    ChannelKind, CombatBody, Combatant, CrowdControllable, Death, HEAVY_CLEATS_PUSH_BONUS, HeroId,
    ItemCatalog, ItemCategory, ItemId, ItemPassiveId, MATCH_TICK_HZ, MatchCommand, MatchState,
    PASSIVE_GOLD_PER_SECOND_ARENA, PASSIVE_GOLD_PER_SECOND_CAMPAIGN, RECALL_DURATION_SECONDS,
    RandomSeed, RecallChannel, RelicId, SELL_REFUND_PERCENT, SPELLBLADE_BONUS_DAMAGE,
    STARTING_GOLD_ARENA, STARTING_GOLD_CAMPAIGN, STORM_BLINK_COMBAT_LOCKOUT_SECONDS,
    STORM_BLINK_RANGE, SimEvent, Team, TeamRole, TowerLine, concealment_bushes,
    recommended_items_for_hero, shutdown_bonus_gold,
};
use glam::Vec3;

#[test]
fn items_ron_catalog_is_valid_complete_and_deterministic() {
    let catalog = ItemCatalog::global();
    assert!(
        (16..=20).contains(&catalog.len()),
        "expected 16..=20 items, found {}",
        catalog.len()
    );

    let mut slugs = BTreeSet::new();
    let mut tags = BTreeSet::new();
    let mut categories = BTreeSet::new();
    let mut passives = BTreeSet::new();

    for def in catalog.iter() {
        assert!(!def.slug.is_empty());
        assert!(!def.name.is_empty());
        assert!(!def.short_tag.is_empty());
        assert!(!def.tooltip.is_empty());
        assert!(def.cost > 0);
        assert!(
            slugs.insert(def.slug.as_str()),
            "duplicate slug {}",
            def.slug
        );
        assert!(
            tags.insert(def.short_tag.as_str()),
            "duplicate short_tag {}",
            def.short_tag
        );
        categories.insert(def.category.telemetry_name());
        if def.passive != ItemPassiveId::None {
            passives.insert(def.passive);
        }

        let component_sum: u32 = def
            .builds_from
            .iter()
            .map(|&comp_id| {
                let comp = catalog
                    .get(comp_id)
                    .unwrap_or_else(|| panic!("missing builds_from component {comp_id:?}"));
                assert_ne!(comp.id, def.id, "item cannot build from itself");
                comp.cost
            })
            .sum();
        assert!(
            def.cost >= component_sum,
            "upgrade {} costs {} which is less than component sum {}",
            def.slug,
            def.cost,
            component_sum
        );
    }

    for category in ItemCategory::ALL {
        assert!(
            categories.contains(category.telemetry_name()),
            "missing category {category:?}"
        );
    }
    for passive in [
        ItemPassiveId::AntiHealOnHit,
        ItemPassiveId::HeavyCleats,
        ItemPassiveId::SpellbladeProc,
        ItemPassiveId::BreezeStride,
    ] {
        assert!(passives.contains(&passive), "missing passive {passive:?}");
    }

    for hero in HeroId::ALL {
        let recs = recommended_items_for_hero(hero);
        assert!(!recs.is_empty());
        for &id in recs {
            assert!(
                catalog.get(id).is_some(),
                "recommended item {id:?} missing for {hero:?}"
            );
        }
    }
}

#[test]
fn bounty_pipeline_awards_last_hit_assist_global_and_shutdown_gold() {
    let mut duel = MatchState::new_with_seed(HeroId::Brann, RandomSeed::from_u64(77));
    assert_eq!(shutdown_bonus_gold(4), 200);
    assert_eq!(shutdown_bonus_gold(2), 0);
    assert_eq!(shutdown_bonus_gold(99), 500);

    // Verify BountySource values across Hero, Minion, Tower, and Barge.
    let hero_bounty = duel.enemy.combatant().gold_bounty();
    assert_eq!(hero_bounty.killer_gold, 300);
    assert_eq!(hero_bounty.assist_pool, 150);
    assert_eq!(hero_bounty.global_team_gold, 0);
    assert_eq!(duel.enemy.combatant().xp_bounty(), 75.0);

    let minion = Combatant::Minion {
        team: Team::Gale,
        id: 10,
    };
    assert_eq!(minion.gold_bounty().killer_gold, 21);
    assert_eq!(minion.gold_bounty().assist_pool, 7);
    assert_eq!(minion.xp_bounty(), 24.0);

    let tower = Combatant::Tower {
        team: Team::Gale,
        id: 1,
    };
    assert_eq!(tower.gold_bounty().killer_gold, 100);
    assert_eq!(tower.gold_bounty().global_team_gold, 150);
    assert_eq!(tower.xp_bounty(), 40.0);

    let barge = Combatant::Barge {
        team: Team::Gale,
        id: 2,
    };
    assert_eq!(barge.gold_bounty().killer_gold, 75);
    assert_eq!(barge.gold_bounty().assist_pool, 50);
    assert_eq!(barge.gold_bounty().global_team_gold, 50);
    assert_eq!(barge.xp_bounty(), 50.0);

    // Hero kill + shutdown bonus (3-kill streak => +100g => 400g total).
    duel.hero.position = Vec3::new(0.0, 1.0, 0.0);
    duel.enemy.position = Vec3::new(0.0, 1.0, -2.0);
    duel.hero.facing = Vec3::NEG_Z;
    duel.enemy.health = 10.0;
    duel.enemy.kill_streak = 3;
    let gold_before = duel.hero.inventory.gold;
    assert!(duel.apply_command(MatchCommand::Aim {
        direction: [0.0, 0.0, -1.0],
    }));
    assert!(duel.apply_command(MatchCommand::BasicAttack));
    let mut saw_gold_awarded = false;
    for _ in 0..30 {
        duel.step([]);
        if duel.events.iter().any(|e| {
            matches!(
                e,
                SimEvent::GoldAwarded { hero, amount }
                    if *hero == duel.hero.instance && *amount == 400
            )
        }) {
            saw_gold_awarded = true;
            break;
        }
    }
    assert!(
        saw_gold_awarded,
        "expected 300g kill + 100g shutdown = 400g"
    );
    assert!(duel.hero.inventory.gold >= gold_before + 400);
    assert_eq!(duel.hero.kill_streak, 1);
    assert_eq!(duel.enemy.kill_streak, 0);

    // 5v5 campaign tower kill awards global_team_gold (150g) to all allied teammates.
    let mut campaign = MatchState::campaign_with_seed(
        [
            HeroId::Sable,
            HeroId::Brann,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Kestral,
        ],
        [
            HeroId::Sable,
            HeroId::Brann,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Kestral,
        ],
        RandomSeed::from_u64(42),
    );
    let gale_tower_pos = campaign
        .towers()
        .iter()
        .find(|t| t.team == Team::Gale && t.line == TowerLine::Outer)
        .expect("gale outer tower")
        .position;
    let killer_id = TeamRole::Top.hero(Team::Tide);
    let ally_id = TeamRole::Mid.hero(Team::Tide);
    let ally_before = campaign.hero_instance(ally_id).unwrap().inventory.gold;
    campaign.hero.position = Vec3::new(
        gale_tower_pos.x - 6.0,
        gale_tower_pos.y + 0.1,
        gale_tower_pos.z,
    );
    campaign.hero.health = 5000.0;
    let mut tower_destroyed = false;
    for _ in 0..900 {
        let dir = (gale_tower_pos - campaign.hero.position).normalize_or_zero();
        campaign.step_campaign([
            (
                killer_id,
                MatchCommand::Aim {
                    direction: dir.to_array(),
                },
            ),
            (killer_id, MatchCommand::BasicAttack),
        ]);
        if campaign.events.iter().any(|e| {
            matches!(
                e,
                SimEvent::Death(Death {
                    victim: Combatant::Tower {
                        team: Team::Gale,
                        ..
                    },
                    ..
                })
            )
        }) {
            tower_destroyed = true;
            break;
        }
        campaign.hero.health = 5000.0;
    }
    assert!(tower_destroyed, "expected Gale tower destruction");
    assert!(
        campaign.hero_instance(ally_id).unwrap().inventory.gold >= ally_before + 150,
        "allied teammate must receive 150g global tower bounty"
    );
}

#[test]
fn passive_gold_drip_is_deterministic_in_campaign_and_arena() {
    let mut campaign = MatchState::new_with_seed(HeroId::Sable, RandomSeed::from_u64(11));
    assert_eq!(campaign.hero.inventory.gold, STARTING_GOLD_CAMPAIGN);
    for _ in 0..(MATCH_TICK_HZ * 5) {
        campaign.step([]);
    }
    let expected_campaign =
        STARTING_GOLD_CAMPAIGN + (PASSIVE_GOLD_PER_SECOND_CAMPAIGN * 5.0) as u32;
    assert_eq!(campaign.hero.inventory.gold, expected_campaign);

    let mut arena = MatchState::arena_practice_with_seed(HeroId::Sable, 11);
    assert_eq!(arena.hero.inventory.gold, STARTING_GOLD_ARENA);
    for _ in 0..(MATCH_TICK_HZ * 4) {
        arena.step([]);
    }
    let expected_arena = STARTING_GOLD_ARENA + (PASSIVE_GOLD_PER_SECOND_ARENA * 4.0) as u32;
    assert!(
        arena.hero.inventory.gold >= expected_arena,
        "arena gold {} should include at least {} passive drip",
        arena.hero.inventory.gold,
        expected_arena
    );
}

#[test]
fn shop_buy_upgrade_discount_sell_and_undo_prevent_exploits() {
    let mut game = MatchState::new_with_seed(HeroId::Brann, RandomSeed::from_u64(19));
    game.hero.inventory.gold = 1500;
    let boots = ItemId(4); // Rigger's Boots (300g)
    let iron_cleats = ItemId(5); // Iron Cleats (1000g, builds_from: [4])

    // Buy component at spawn -> 1500 - 300 = 1200g
    assert!(game.apply_command(MatchCommand::BuyItem { item: boots }));
    assert_eq!(game.hero.inventory.gold, 1200);
    assert_eq!(game.hero.inventory.items[0], Some(boots));

    // 100% undo while still at base
    assert!(game.apply_command(MatchCommand::SellItem { slot: 0 }));
    assert_eq!(game.hero.inventory.gold, 1500);
    assert_eq!(game.hero.inventory.items[0], None);

    // Re-buy boots, then leave base -> undo window locks in (70% sell value)
    assert!(game.apply_command(MatchCommand::BuyItem { item: boots }));
    assert_eq!(game.hero.inventory.gold, 1200);
    let spawn = game.hero.position;
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.step([]); // Ticks vitals outside base -> clears undo window
    // Cannot buy or sell outside base while alive!
    assert!(!game.apply_command(MatchCommand::BuyItem { item: iron_cleats }));
    assert!(!game.apply_command(MatchCommand::SellItem { slot: 0 }));

    // Return to base and upgrade boots -> Iron Cleats costs 1000 - 300 = 700g
    game.hero.position = spawn;
    assert_eq!(game.hero.inventory.effective_cost(iron_cleats), Some(700));
    let gold_before_upgrade = game.hero.inventory.gold;
    assert!(game.apply_command(MatchCommand::BuyItem { item: iron_cleats }));
    assert_eq!(game.hero.inventory.gold, gold_before_upgrade - 700);
    assert_eq!(game.hero.inventory.items[0], Some(iron_cleats));

    // Selling Iron Cleats immediately before leaving base refunds 700 (new spend) + 210 (70% of old boots) = 910,
    // NOT 1000 (preventing a 90g free-gold exploit!).
    let expected_refund = 700 + 300 * SELL_REFUND_PERCENT / 100;
    assert_eq!(
        game.hero.inventory.sell_value(0),
        Some((expected_refund, true))
    );
    let gold_before_sell = game.hero.inventory.gold;
    assert!(game.apply_command(MatchCommand::SellItem { slot: 0 }));
    assert_eq!(game.hero.inventory.gold, gold_before_sell + expected_refund);

    // Dead hero can buy items anywhere on the map.
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.hero.health = 0.0;
    assert!(game.apply_command(MatchCommand::BuyItem { item: boots }));

    // Buy + 100%-undo must be strictly HP/MP-neutral (no instant full-heal exploit!).
    let mut heal_check = MatchState::new_with_seed(HeroId::Brann, RandomSeed::from_u64(23));
    heal_check.hero.inventory.gold = 3000;
    heal_check.hero.health = 200.0;
    heal_check.hero.mana = 50.0;
    assert!(heal_check.apply_command(MatchCommand::BuyItem { item: ItemId(12) })); // Aegis Plate +320 HP
    assert!(heal_check.apply_command(MatchCommand::SellItem { slot: 0 })); // Immediate undo
    assert!(
        (heal_check.hero.health - 200.0).abs() < 0.01,
        "buy+undo must not heal hero (got {})",
        heal_check.hero.health
    );
    assert!(
        (heal_check.hero.mana - 50.0).abs() < 0.01,
        "buy+undo must not restore mana (got {})",
        heal_check.hero.mana
    );
    assert_eq!(heal_check.hero.inventory.gold, 3000);
}

#[test]
fn equipped_items_and_passives_drive_effective_stats_and_combat() {
    let mut game = MatchState::new_with_seed(HeroId::Brann, RandomSeed::from_u64(31));
    let base_stats = game.hero.effective_stats();
    game.hero.inventory.gold = 10_000;

    // Iron Cleats (id 5): +20 armor, +14% MS, +0.10 push_transfer + HeavyCleats (+0.15 push_transfer)
    assert!(game.apply_command(MatchCommand::BuyItem { item: ItemId(5) }));
    let after_cleats = game.hero.effective_stats();
    assert!((after_cleats.armor - (base_stats.armor + 20.0)).abs() < 0.001);
    assert!(
        (after_cleats.push_transfer - (base_stats.push_transfer + 0.10 + HEAVY_CLEATS_PUSH_BONUS))
            .abs()
            < 0.001
    );

    // Gale Striders (id 6): BreezeStride gives +10% move speed while out of combat.
    assert!(game.apply_command(MatchCommand::BuyItem { item: ItemId(6) }));
    let ooc_speed = game.hero.effective_stats().move_speed_scale;
    game.hero.take_damage(10.0);
    let combat_speed = game.hero.effective_stats().move_speed_scale;
    assert!(
        (ooc_speed - combat_speed - BREEZE_STRIDE_MOVE_BONUS).abs() < 0.001,
        "expected BreezeStride delta {}, got ooc={} combat={}",
        BREEZE_STRIDE_MOVE_BONUS,
        ooc_speed,
        combat_speed
    );
    // Advance past out-of-combat timer -> bonus returns
    for _ in 0..((BREEZE_STRIDE_OOC_SECONDS * MATCH_TICK_HZ as f32) as usize + 5) {
        game.step([]);
    }
    assert!((game.hero.effective_stats().move_speed_scale - ooc_speed).abs() < 0.001);

    // Saltblade (id 9): AntiHealOnHit reduces enemy healing_received_scale by 40%
    assert!(game.apply_command(MatchCommand::BuyItem { item: ItemId(9) }));
    // Storm Glaive (id 8): SpellbladeProc adds bonus damage on next basic attack after cast
    assert!(game.apply_command(MatchCommand::BuyItem { item: ItemId(8) }));

    // Position Brann next to enemy, cast Guard Stance to arm Spellblade, then basic attack.
    let guard = game.hero.definition.abilities[1].id;
    assert!(game.apply_command(MatchCommand::RankUp { ability: guard }));
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(0.0, 1.0, -2.0);
    game.hero.facing = Vec3::NEG_Z;
    assert!(game.apply_command(MatchCommand::Aim {
        direction: [0.0, 0.0, -1.0],
    }));
    assert!(game.apply_command(MatchCommand::Cast { ability: guard }));
    for _ in 0..40 {
        game.step([]);
        if game.hero.inventory.is_spellblade_ready() {
            break;
        }
    }
    assert!(
        game.hero.inventory.is_spellblade_ready(),
        "casting an ability with Storm Glaive must arm Spellblade"
    );

    let enemy_hp_before = game.enemy.health;
    let expected_raw = game.hero.effective_stats().attack_damage + SPELLBLADE_BONUS_DAMAGE;
    // Wait for Guard Stance recovery to finish before initiating the Spellblade-empowered attack.
    let mut attacked = false;
    for _ in 0..30 {
        if game.apply_command(MatchCommand::BasicAttack) {
            attacked = true;
            break;
        }
        game.step([]);
    }
    assert!(
        attacked,
        "basic attack should start once cast recovery ends"
    );
    for _ in 0..30 {
        game.step([]);
        if game.enemy.health < enemy_hp_before {
            break;
        }
    }
    let dealt = enemy_hp_before - game.enemy.health;
    assert!(
        (dealt - expected_raw).abs() < 0.5,
        "expected Spellblade hit ~{expected_raw}, dealt {dealt}"
    );
    assert!(!game.hero.inventory.is_spellblade_ready());
    // AntiHealOnHit should now be active on enemy!
    assert!(
        (game.enemy.effective_stats().healing_received_scale - 0.60).abs() < 0.001,
        "Saltblade hit must apply -40% healing received"
    );
}

#[test]
fn active_relics_execute_deterministically() {
    // 1. PurifyCharm cleanses hard CC while stunned and grants 1.25s CC immunity.
    let mut game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::from_u64(51));
    assert!(game.apply_command(MatchCommand::SelectRelic {
        relic: RelicId::PurifyCharm,
    }));
    let enemy = game.enemy.combatant();
    assert!(matches!(
        game.apply_cc_to_hero(enemy, game.hero.instance, CcKind::Stun, 2.0),
        CcOutcome::Applied { .. }
    ));
    assert!(game.hero.cc_mask().stunned);
    assert!(game.apply_command(MatchCommand::UseRelic));
    assert!(!game.hero.cc_mask().stunned);
    assert!(game.hero.cc_mask().cc_immune);
    assert_eq!(
        game.apply_cc_to_hero(enemy, game.hero.instance, CcKind::Root, 1.5),
        CcOutcome::BlockedByImmunity
    );

    // 2. StormBlink teleports forward, blocked for 3s after taking damage.
    let mut blink_game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::from_u64(52));
    assert!(blink_game.apply_command(MatchCommand::SelectRelic {
        relic: RelicId::StormBlink,
    }));
    blink_game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    assert!(blink_game.apply_command(MatchCommand::Aim {
        direction: [0.0, 0.0, -1.0],
    }));
    blink_game.hero.take_damage(15.0);
    assert!(
        !blink_game.apply_command(MatchCommand::UseRelic),
        "StormBlink must be blocked within 3s of taking damage"
    );
    for _ in 0..((STORM_BLINK_COMBAT_LOCKOUT_SECONDS * MATCH_TICK_HZ as f32) as usize + 5) {
        blink_game.step([]);
    }
    let before = blink_game.hero.position;
    assert!(blink_game.apply_command(MatchCommand::UseRelic));
    assert!(
        blink_game.hero.position.distance(before) > 3.0,
        "StormBlink should blink hero forward"
    );

    // 2b. StormBlink respects dynamic blockers (towers) and open Storm Bridge via hero_motion.
    let mut bridge_blink = MatchState::new_with_seed(HeroId::Sable, RandomSeed::from_u64(55));
    assert!(bridge_blink.apply_command(MatchCommand::SelectRelic {
        relic: RelicId::StormBlink,
    }));
    bridge_blink.anchor = AnchorState::Open { remaining: 20.0 };
    let tower_pos = bridge_blink
        .towers()
        .iter()
        .find(|t| t.team == Team::Gale && t.line == TowerLine::Outer)
        .expect("gale outer tower")
        .position;
    // Start exactly STORM_BLINK_RANGE away so an unguarded blink would land inside the tower core.
    bridge_blink.hero.position = Vec3::new(
        tower_pos.x - STORM_BLINK_RANGE,
        tower_pos.y + 0.1,
        tower_pos.z,
    );
    assert!(bridge_blink.apply_command(MatchCommand::Aim {
        direction: [1.0, 0.0, 0.0],
    }));
    assert!(bridge_blink.apply_command(MatchCommand::UseRelic));
    let horizontal_dist = (bridge_blink.hero.position - tower_pos)
        .with_y(0.0)
        .length();
    assert!(
        horizontal_dist >= 0.95,
        "StormBlink must stop outside tower collision footprint (horizontal_dist={horizontal_dist})"
    );

    // 3. AegisBell enters stasis: immune to damage & CC, blocks movement/attacks.
    let mut aegis_game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::from_u64(53));
    assert!(aegis_game.apply_command(MatchCommand::SelectRelic {
        relic: RelicId::AegisBell,
    }));
    assert!(aegis_game.apply_command(MatchCommand::UseRelic));
    assert!(aegis_game.hero.in_stasis());
    assert_eq!(aegis_game.hero.take_damage(200.0), 0.0);
    assert!(!aegis_game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    assert!(!aegis_game.apply_command(MatchCommand::BasicAttack));
    for _ in 0..((AEGIS_STASIS_DURATION_SECONDS * MATCH_TICK_HZ as f32) as usize + 5) {
        aegis_game.step([]);
    }
    assert!(!aegis_game.hero.in_stasis());

    // 4. StormLantern reveals enemy concealed in a nearby bush.
    let mut lantern_game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::from_u64(54));
    assert!(lantern_game.apply_command(MatchCommand::SelectRelic {
        relic: RelicId::StormLantern,
    }));
    let bush = concealment_bushes(lantern_game.terrain())
        .next()
        .expect("gale reach bush");
    lantern_game.enemy.position = bush.center + Vec3::Y;
    lantern_game.hero.position = bush.center + Vec3::new(8.0, 1.0, 0.0);
    assert!(lantern_game.hero_hidden_in_bush(Team::Tide, &lantern_game.enemy));
    assert!(lantern_game.apply_command(MatchCommand::UseRelic));
    assert!(!lantern_game.hero_hidden_in_bush(Team::Tide, &lantern_game.enemy));
}

#[test]
fn base_recall_channels_completes_and_cancels_on_interrupts() {
    let channel = RecallChannel::new();
    assert_eq!(channel.kind(), ChannelKind::Recall);
    assert_eq!(channel.duration(), RECALL_DURATION_SECONDS);
    assert!(channel.should_interrupt(ChannelInterrupt::Moved));
    assert!(channel.should_interrupt(ChannelInterrupt::Damaged));
    assert!(channel.should_interrupt(ChannelInterrupt::AttackOrCast));
    assert!(channel.should_interrupt(ChannelInterrupt::HardCc(CcKind::Stun)));

    let mut game = MatchState::new_with_seed(HeroId::Ione, RandomSeed::from_u64(61));
    let away = Vec3::new(0.0, 1.0, 0.0);
    game.hero.position = away;

    // 1. Movement interrupts recall.
    assert!(game.apply_command(MatchCommand::Recall));
    assert!(game.hero.recall_progress().is_some());
    assert!(game.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    }));
    assert!(game.hero.recall_progress().is_none());

    // 2. Damage interrupts recall.
    assert!(game.apply_command(MatchCommand::Recall));
    game.hero.take_damage(10.0);
    assert!(game.hero.recall_progress().is_none());

    // 3. Hard CC interrupts recall.
    let enemy = game.enemy.combatant();
    assert!(game.apply_command(MatchCommand::Recall));
    game.apply_cc_to_hero(enemy, game.hero.instance, CcKind::Silence, 0.5);
    assert!(game.hero.recall_progress().is_none());
    for _ in 0..45 {
        game.step([]);
    }

    // 4. Uninterrupted 4s recall completes and teleports hero to healing_center.
    let expected_home = game.hero.healing_center(game.terrain());
    assert!(game.apply_command(MatchCommand::Recall));
    let mut completed = false;
    for _ in 0..((RECALL_DURATION_SECONDS * MATCH_TICK_HZ as f32) as usize + 5) {
        game.step([]);
        if game
            .events
            .iter()
            .any(|event| matches!(event, SimEvent::RecallCompleted { hero } if *hero == game.hero.instance))
        {
            completed = true;
            break;
        }
    }
    assert!(completed, "4s uninterrupted recall must complete");
    assert!((game.hero.position - expected_home).length() < 0.01);
    assert!(game.hero.can_access_shop(game.terrain()));
}
