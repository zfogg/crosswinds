mod common;

use crosswinds_sim::{AbilityId, HeroId, MatchCommand, MatchState, Player, SimEvent, StatusEffect};

fn rank(game: &MatchState, id: AbilityId) -> usize {
    game.hero
        .abilities()
        .find(|(ability, _)| ability.id == id)
        .unwrap()
        .1
        .rank
}

#[test]
fn upgrading_improves_shield_strength_and_cast_cooldown() {
    let shield = AbilityId::IoneShield;
    let mut baseline = MatchState::on_map(HeroId::Ione, common::arena());
    let mut ranked = MatchState::on_map(HeroId::Ione, common::arena());
    assert!(baseline.apply_command(MatchCommand::RankUp { ability: shield }));
    assert_eq!(baseline.hero.skill_points, 0);
    assert!(ranked.apply_command(MatchCommand::RankUp { ability: shield }));
    // Basic rank 2 unlocks at hero level 3 (LoL/Smite pacing).
    ranked.grant_xp(300.0);
    assert_eq!(ranked.hero.level, 3);
    assert!(ranked.apply_command(MatchCommand::RankUp { ability: shield }));
    assert_eq!(rank(&ranked, shield), 2);
    common::release(&mut baseline, shield);
    common::release(&mut ranked, shield);
    let strength = |game: &MatchState| match game.hero.statuses[0] {
        StatusEffect::Shield { amount, .. } => amount,
        _ => panic!("the ability should apply a shield"),
    };
    let cooldown = |game: &MatchState| {
        game.hero
            .abilities()
            .find(|(ability, _)| ability.id == shield)
            .unwrap()
            .1
            .cooldown
    };
    assert!(strength(&ranked) > strength(&baseline));
    assert!(cooldown(&ranked) < cooldown(&baseline));
}

#[test]
fn starting_skills_must_be_unlocked_one_by_one_and_rank_caps_hold_to_level_16() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let piercing = AbilityId::SablePiercingShot;
    let sidestep = AbilityId::SableSidestep;
    let snare = AbilityId::SableSnaringLine;
    let volley = AbilityId::SableVolley;
    let rank_piercing = MatchCommand::RankUp { ability: piercing };
    let rank_sidestep = MatchCommand::RankUp { ability: sidestep };
    let rank_snare = MatchCommand::RankUp { ability: snare };
    let rank_volley = MatchCommand::RankUp { ability: volley };

    // Level 1: all skills start at rank 0 with 1 skill point; casting fails until unlocked.
    let mana = game.hero.mana;
    assert_eq!(game.hero.skill_points, 1);
    assert!(!game.cast(piercing));
    assert!(!game.cast(volley));
    assert_eq!(game.hero.mana, mana);
    assert!(game.events.contains(&SimEvent::AbilityLocked(volley)));

    // Unlock 1st basic skill at level 1 -> 0 SP left.
    assert!(game.apply_command(rank_piercing));
    assert_eq!(rank(&game, piercing), 1);
    assert_eq!(game.hero.skill_points, 0);
    assert!(!game.apply_command(rank_sidestep));

    // Level 2: +1 SP -> rank 2 requires level 3, so must unlock a 2nd basic skill.
    game.grant_xp(100.0);
    assert_eq!(game.hero.level, 2);
    assert!(!game.apply_command(rank_piercing));
    assert!(!game.apply_command(rank_volley));
    assert_eq!(game.hero.skill_points, 1);
    assert!(game.apply_command(rank_sidestep));
    assert_eq!(rank(&game, sidestep), 1);

    // Level 3: +1 SP -> unlock 3rd basic skill.
    game.grant_xp(200.0);
    assert_eq!(game.hero.level, 3);
    assert!(game.apply_command(rank_snare));
    assert_eq!(rank(&game, snare), 1);

    // Level 6+: ultimate unlocks, and basic abilities cap at rank 4 without spending extra SP.
    game.grant_xp(300.0 + 400.0 + 500.0 + 600.0);
    assert_eq!(game.hero.level, 7);
    assert!(game.apply_command(rank_volley));
    assert_eq!(rank(&game, volley), 1);
    common::release(&mut game, volley);

    assert!(game.apply_command(rank_piercing));
    assert!(game.apply_command(rank_piercing));
    assert!(game.apply_command(rank_piercing));
    assert_eq!(rank(&game, piercing), 4);
    let points = game.hero.skill_points;
    assert!(!game.apply_command(rank_piercing));
    assert_eq!(game.hero.skill_points, points);
}

#[test]
fn cooldown_only_blocks_the_slot_that_was_cast() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    common::unlock(&mut game, AbilityId::IoneShield);
    common::unlock(&mut game, AbilityId::IoneArcingOrb);
    common::release(&mut game, AbilityId::IoneShield);
    let mana = game.hero.mana;
    assert!(!game.cast(AbilityId::IoneShield));
    assert_eq!(game.hero.mana, mana);
    game.tick(0.15);
    assert!(!game.cast(AbilityId::IoneShield));
    assert!(game.cast(AbilityId::IoneArcingOrb));
}

#[test]
fn ranking_charge_increases_travel_distance_on_open_ground() {
    let charge = AbilityId::BrannShoulderCharge;
    let mut baseline = MatchState::on_map(HeroId::Brann, common::arena());
    let mut ranked = MatchState::on_map(HeroId::Brann, common::arena());
    baseline.hero.position.z = 4.3;
    ranked.hero.position.z = 4.3;
    assert!(baseline.apply_command(MatchCommand::RankUp { ability: charge }));
    assert!(ranked.apply_command(MatchCommand::RankUp { ability: charge }));
    ranked.grant_xp(300.0);
    assert!(ranked.apply_command(MatchCommand::RankUp { ability: charge }));
    common::release(&mut baseline, charge);
    common::release(&mut ranked, charge);
    assert!(ranked.hero.position.x - baseline.hero.position.x > 0.7);
}
