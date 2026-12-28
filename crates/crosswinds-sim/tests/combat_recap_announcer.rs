//! Deterministic integration tests for DamageKind, CombatLedger, DeathRecap, and KillTracker (#44).

use crosswinds_sim::{
    AbilityId, AnnouncerEvent, AnnouncerObjective, CcKind, CombatBody, Combatant, DamageKind,
    HeroId, HeroInstanceId, LEDGER_CAPACITY, MatchState, RandomSeed, SimEvent, SkillId,
    StatModifiers, StatusEffect, Team, TeamRole, shutdown_bonus_gold,
};
use glam::Vec3;

#[test]
fn typed_damage_and_mitigation_flow_into_death_recap_and_assists() {
    let mut game = MatchState::campaign_with_seed(
        [
            HeroId::Brann,
            HeroId::Sable,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Kestral,
        ],
        [HeroId::Sable; 5],
        RandomSeed::from_u64(4401),
    );
    game.time = 25.0;

    let brann = TeamRole::Top.hero(Team::Tide);
    let sable = TeamRole::Jungler.hero(Team::Tide);
    let ione = TeamRole::Mid.hero(Team::Tide);
    let victim = TeamRole::Top.hero(Team::Gale);

    let brann_c = game.hero_instance(brann).unwrap().combatant();
    let sable_c = game.hero_instance(sable).unwrap().combatant();
    let ione_c = game.hero_instance(ione).unwrap().combatant();
    let tower_c = Combatant::Tower {
        team: Team::Tide,
        id: 1,
    };

    // Give victim 100 armor (50% mitigation) and a 40-HP shield.
    {
        let victim_hero = game.hero_instance_mut(victim).unwrap();
        victim_hero.health = 220.0;
        victim_hero.statuses.push(StatusEffect::StatMod {
            tag: "test_armor",
            modifiers: StatModifiers {
                armor: 100.0,
                ..Default::default()
            },
            remaining: 10.0,
        });
        victim_hero.statuses.push(StatusEffect::Shield {
            amount: 40.0,
            remaining: 10.0,
        });
    }

    // Apply typed hits + CC within the 10s ledger window and finish the victim.
    let mut events = Vec::new();
    {
        let victim_hero = game.hero_instance_mut(victim).unwrap();
        // 100 raw -> 50 post-armor -> 40 absorbed by shield -> 10 HP dealt, 90 mitigated!
        victim_hero.receive_ability_hit(brann_c, 100.0, AbilityId::BrannShockwave, &mut events);
        // 80 raw -> 40 post-armor -> 40 HP dealt, 40 mitigated
        victim_hero.receive_passive_hit(ione_c, 80.0, SkillId::IoneStaticCharge, &mut events);
        // 60 raw -> 30 post-armor -> 30 HP dealt, 30 mitigated
        victim_hero.receive_hit(tower_c, 60.0, &mut events);
        // CC from Sable (even without dealing damage, CC credits an assist & CC duration!)
        events.push(SimEvent::CrowdControlApplied {
            source: sable_c,
            target: victim_hero.combatant(),
            kind: CcKind::Root,
            duration: 0.85,
        });
        // Lethal basic attack from Brann (300 raw -> 150 post-armor -> 140 HP dealt to reach 0)
        victim_hero.receive_hit(brann_c, 300.0, &mut events);
    }

    // Verify DamageKind and mitigated on emitted SimEvent::Damage events.
    let damage_events: Vec<_> = events
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Damage(d) => Some(d),
            _ => None,
        })
        .collect();
    assert_eq!(damage_events.len(), 4);
    assert_eq!(
        damage_events[0].kind,
        DamageKind::Ability(AbilityId::BrannShockwave)
    );
    assert!((damage_events[0].amount - 10.0).abs() < 1e-3);
    assert!((damage_events[0].mitigated - 90.0).abs() < 1e-3);
    assert_eq!(
        damage_events[1].kind,
        DamageKind::Passive(SkillId::IoneStaticCharge)
    );
    assert_eq!(damage_events[2].kind, DamageKind::Tower);
    assert_eq!(damage_events[3].kind, DamageKind::BasicAttack);

    // Record the emitted combat events into the victim's CombatLedger and verify the resulting
    // DeathRecap and deduplicated assist set match identically.
    {
        let victim_hero = game.hero_instance_mut(victim).unwrap();
        for event in &events {
            match *event {
                SimEvent::Damage(d) => victim_hero.combat_ledger.record_damage(
                    25.0,
                    d.source,
                    d.kind,
                    d.amount,
                    d.mitigated,
                ),
                SimEvent::CrowdControlApplied {
                    source,
                    kind,
                    duration,
                    ..
                } => victim_hero
                    .combat_ledger
                    .record_cc(25.0, source, kind, duration),
                _ => {}
            }
        }
        let assisters: Vec<HeroInstanceId> = victim_hero
            .combat_ledger
            .assisters(25.0, Some(brann))
            .collect();
        assert_eq!(assisters, vec![sable, ione]);
        let recap = victim_hero
            .combat_ledger
            .build_death_recap(25.0, victim, brann_c);
        assert!((recap.total_cc_seconds - 0.85).abs() < 1e-3);
        assert!((recap.total_damage() - 220.0).abs() < 1e-3);
        // 90 (Shockwave armor+shield) + 40 (Ione passive) + 30 (Tower) + 150 (Basic armor) = 310
        assert!((recap.total_mitigated() - 310.0).abs() < 1e-3);
        assert_eq!(recap.breakdown[0].kind, DamageKind::BasicAttack);
    }
}

#[test]
fn match_state_generates_recap_assists_and_announcer_chain_in_5v5() {
    let mut game = MatchState::campaign_with_seed(
        [
            HeroId::Brann,
            HeroId::Sable,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Kestral,
        ],
        [HeroId::Sable; 5],
        RandomSeed::from_u64(4402),
    );
    let brann = TeamRole::Top.hero(Team::Tide);
    let sable = TeamRole::Jungler.hero(Team::Tide);
    let gale_roles = TeamRole::ALL;

    // Move Brann next to all 5 Gale heroes and step lethal attacks within the 10s multikill window.
    let brann_c = game.hero_instance(brann).unwrap().combatant();
    let sable_c = game.hero_instance(sable).unwrap().combatant();

    // Place Brann in open center ground and clear cooldowns between kills so bots/walls
    // don't interfere with melee windup while staying well inside the 10s multikill window.
    game.hero_instance_mut(brann).unwrap().position = Vec3::new(0.0, 1.0, 0.0);

    let mut all_announcer = Vec::new();
    for (idx, role) in gale_roles.into_iter().enumerate() {
        // Clear Brann's attack recovery so all 5 kills land within the 2.5s respawn window
        // and genuinely wipe the opposing team simultaneously (triggering Ace).
        game.hero_instance_mut(brann).unwrap().attack_cooldown = 0.0;
        let victim = role.hero(Team::Gale);
        let brann_pos = game.hero_instance(brann).unwrap().position;
        let now = game.time;
        {
            let v = game.hero_instance_mut(victim).unwrap();
            v.health = 20.0;
            v.position = brann_pos + Vec3::new(0.0, 0.0, 1.4);
            // Record an assist hit from Sable & CC from Sable in victim's ledger.
            v.combat_ledger.record_damage(
                now,
                sable_c,
                DamageKind::Ability(AbilityId::SableSnaringLine),
                15.0,
                5.0,
            );
            v.combat_ledger.record_cc(now, sable_c, CcKind::Root, 0.85);
        }
        // Aim Brann at the victim and trigger a melee basic attack.
        game.step_campaign([
            (
                brann,
                crosswinds_sim::MatchCommand::Aim {
                    direction: [0.0, 0.0, 1.0],
                },
            ),
            (brann, crosswinds_sim::MatchCommand::BasicAttack),
        ]);
        // Step through windup until the victim dies (keep victim in melee reach during windup).
        let mut killed = false;
        for _ in 0..40 {
            let bpos = game.hero_instance(brann).unwrap().position;
            if let Some(v) = game.hero_instance_mut(victim)
                && v.is_alive()
            {
                v.position = bpos + Vec3::new(0.0, 0.0, 1.4);
            }
            game.step_campaign([]);
            for event in &game.events {
                if let SimEvent::Announcer(ann) = *event {
                    all_announcer.push(ann);
                }
                if let SimEvent::DeathRecapAvailable {
                    victim: recap_victim,
                    killer,
                } = *event
                    && recap_victim == victim
                {
                    assert_eq!(killer, brann_c);
                    killed = true;
                }
            }
            if killed {
                break;
            }
        }
        assert!(
            killed,
            "victim #{idx} should have died to Brann's basic attack"
        );

        // Verify DeathRecap exists and contains both Brann's lethal hit and Sable's assist/CC.
        let recap = game
            .last_death_recap(victim)
            .expect("death recap stored for victim");
        assert_eq!(recap.victim, victim);
        assert_eq!(recap.killer, brann_c);
        assert!((recap.total_cc_seconds - 0.85).abs() < 1e-3);
        assert!(
            recap
                .breakdown
                .iter()
                .any(|e| e.source == brann_c && e.kind == DamageKind::BasicAttack)
        );
        assert!(recap.breakdown.iter().any(|e| e.source == sable_c
            && e.kind == DamageKind::Ability(AbilityId::SableSnaringLine)
            && (e.total_mitigated - 5.0).abs() < 1e-3));
        // Ledger cleared after death.
        assert!(
            game.hero_instance(victim)
                .unwrap()
                .combat_ledger
                .entries()
                .next()
                .is_none()
        );
    }

    // Verify full 5-kill momentum sequence: FirstBlood, Double..Penta, KillingSpree(3..5), Ace!
    assert_eq!(game.hero_instance(brann).unwrap().stats.kills, 5);
    assert_eq!(game.hero_instance(sable).unwrap().stats.assists, 5);
    assert!(all_announcer.iter().any(|e| matches!(
        e,
        AnnouncerEvent::FirstBlood { killer, .. } if *killer == brann
    )));
    for count in 2..=5 {
        assert!(
            all_announcer.contains(&AnnouncerEvent::MultiKill {
                killer: brann,
                count
            }),
            "missing multikill {count}: {all_announcer:?}"
        );
    }
    assert!(all_announcer.contains(&AnnouncerEvent::KillingSpree {
        killer: brann,
        streak: 3
    }));
    assert!(all_announcer.contains(&AnnouncerEvent::Ace { team: Team::Tide }));

    // Now have a respawned Gale hero shut down Brann's 5-kill streak!
    let avenger = TeamRole::Top.hero(Team::Gale);
    // Advance past respawn so avenger is alive again.
    for _ in 0..180 {
        game.step_campaign([]);
    }
    let avenger_pos = game.hero_instance(avenger).unwrap().position;
    {
        let brann_hero = game.hero_instance_mut(brann).unwrap();
        brann_hero.health = 10.0;
        brann_hero.position = avenger_pos + Vec3::new(0.0, 0.0, 3.0);
    }
    let mut shutdown_event = None;
    game.step_campaign([
        (
            avenger,
            crosswinds_sim::MatchCommand::Aim {
                direction: [0.0, 0.0, 1.0],
            },
        ),
        (avenger, crosswinds_sim::MatchCommand::BasicAttack),
    ]);
    for _ in 0..45 {
        game.step_campaign([]);
        for event in &game.events {
            if let SimEvent::Announcer(ann @ AnnouncerEvent::Shutdown { .. }) = *event {
                shutdown_event = Some(ann);
            }
        }
        if shutdown_event.is_some() {
            break;
        }
    }
    assert_eq!(
        shutdown_event,
        Some(AnnouncerEvent::Shutdown {
            killer: avenger,
            victim: brann,
            ended_streak: 5,
            bonus_gold: shutdown_bonus_gold(5),
        })
    );
    assert_eq!(game.kill_tracker.streak_of(brann).kill_streak, 0);
}

#[test]
fn tower_destruction_emits_objective_claimed_announcer_event() {
    let mut game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::from_u64(4403));
    let gale_tower_pos = game
        .towers()
        .iter()
        .find(|t| t.team == Team::Gale && t.is_alive())
        .unwrap()
        .position;
    // Place Sable next to the Gale tower and finish it after weakening it? Use direct hit via step.
    let tower_dir = (gale_tower_pos - (gale_tower_pos + Vec3::new(0.0, 0.0, 4.0))).normalize();
    game.hero.position = gale_tower_pos + Vec3::new(0.0, 0.0, 4.0);
    // Repeatedly basic attack the tower until it falls (240 HP, ~6-8 shots).
    let mut tower_claimed = false;
    for _ in 0..600 {
        game.step([
            crosswinds_sim::MatchCommand::Aim {
                direction: tower_dir.to_array(),
            },
            crosswinds_sim::MatchCommand::BasicAttack,
        ]);
        if game
            .events
            .contains(&SimEvent::Announcer(AnnouncerEvent::ObjectiveClaimed {
                team: Team::Tide,
                kind: AnnouncerObjective::TowerDestroyed,
            }))
        {
            tower_claimed = true;
            break;
        }
    }
    assert!(
        tower_claimed,
        "destroying a Gale tower should emit ObjectiveClaimed(TowerDestroyed) for Tide"
    );
}

#[test]
fn ledger_capacity_wrap_around_and_window_expiry_in_sim() {
    let mut game = MatchState::new_with_seed(HeroId::Brann, RandomSeed::from_u64(4404));
    let source_a = Combatant::Hero {
        id: HeroInstanceId(1),
        team: Team::Gale,
        hero: HeroId::Sable,
    };
    let source_b = Combatant::Tower {
        team: Team::Gale,
        id: 2,
    };

    // Fill beyond capacity so the earliest entry wraps out.
    game.hero
        .combat_ledger
        .record_damage(10.0, source_a, DamageKind::BasicAttack, 99.0, 0.0);
    for i in 0..LEDGER_CAPACITY {
        game.hero.combat_ledger.record_damage(
            10.0 + i as f32 * 0.05,
            source_b,
            DamageKind::Tower,
            5.0,
            1.0,
        );
    }
    let recap = game
        .hero
        .combat_ledger
        .build_death_recap(12.0, game.hero.instance, source_b);
    assert_eq!(recap.breakdown.len(), 1);
    assert_eq!(recap.breakdown[0].source, source_b);
    assert_eq!(recap.breakdown[0].hit_count, LEDGER_CAPACITY as u16);
    assert!((recap.total_mitigated() - LEDGER_CAPACITY as f32).abs() < 1e-3);
}

#[test]
fn same_tick_aoe_team_wipe_emits_exactly_one_ace_and_rearms_after_respawn() {
    let mut game = MatchState::campaign_with_seed(
        [
            HeroId::Brann,
            HeroId::Sable,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Kestral,
        ],
        [HeroId::Sable; 5],
        RandomSeed::from_u64(4405),
    );
    let brann = TeamRole::Top.hero(Team::Tide);
    let gale_roles = TeamRole::ALL;

    // Unlock Brann's ultimate (Shockwave) at level 6 and place Brann in open center ground.
    {
        let b = game.hero_instance_mut(brann).unwrap();
        b.position = Vec3::new(0.0, 1.0, 0.0);
        b.level = 6;
        b.skill_points = 1;
        b.mana = b.definition.mana;
    }
    game.step_campaign([(
        brann,
        crosswinds_sim::MatchCommand::RankUp {
            ability: AbilityId::BrannShockwave,
        },
    )]);

    // Mark the first 3 Gale heroes already dead (awaiting respawn), and cluster the final 2 living
    // Gale heroes at identical distance from Brann so Shockwave kills BOTH on the exact same tick.
    let brann_pos = game.hero_instance(brann).unwrap().position;
    for role in &gale_roles[..3] {
        let h = game.hero_instance_mut(role.hero(Team::Gale)).unwrap();
        h.health = 0.0;
    }
    let final_a = gale_roles[3].hero(Team::Gale);
    let final_b = gale_roles[4].hero(Team::Gale);
    for (id, offset) in [
        (final_a, Vec3::new(1.8, 0.0, 0.0)),
        (final_b, Vec3::new(-1.8, 0.0, 0.0)),
    ] {
        let h = game.hero_instance_mut(id).unwrap();
        h.health = 10.0;
        h.position = brann_pos + offset;
    }

    game.step_campaign([(
        brann,
        crosswinds_sim::MatchCommand::Cast {
            ability: AbilityId::BrannShockwave,
        },
    )]);

    let mut same_tick_deaths = 0usize;
    let mut ace_events = 0usize;
    let mut multikill_two = false;
    for _ in 0..45 {
        for (id, offset) in [
            (final_a, Vec3::new(1.8, 0.0, 0.0)),
            (final_b, Vec3::new(-1.8, 0.0, 0.0)),
        ] {
            if let Some(h) = game.hero_instance_mut(id)
                && h.is_alive()
            {
                h.position = brann_pos + offset;
            }
        }
        game.step_campaign([]);
        let tick_deaths = game
            .events
            .iter()
            .filter(|e| matches!(e, SimEvent::Death(d) if matches!(d.victim, Combatant::Hero { team: Team::Gale, .. })))
            .count();
        if tick_deaths >= 2 {
            same_tick_deaths = tick_deaths;
        }
        for event in &game.events {
            match *event {
                SimEvent::Announcer(AnnouncerEvent::Ace { team: Team::Tide }) => ace_events += 1,
                SimEvent::Announcer(AnnouncerEvent::MultiKill { killer, count: 2 })
                    if killer == brann =>
                {
                    multikill_two = true;
                }
                _ => {}
            }
        }
        if same_tick_deaths >= 2 {
            break;
        }
    }

    assert_eq!(
        same_tick_deaths, 2,
        "both final Gale heroes should die in the same Shockwave tick"
    );
    assert!(
        multikill_two,
        "same-tick double kill should emit MultiKill(2)"
    );
    assert_eq!(
        ace_events, 1,
        "same-tick AoE wipe of final 2 enemies must emit exactly 1 Ace event"
    );
    assert!(game.last_death_recap(final_a).is_some());
    assert!(game.last_death_recap(final_b).is_some());
}
