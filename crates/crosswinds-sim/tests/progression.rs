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
    ranked.grant_xp(100.0);
    assert!(ranked.apply_command(MatchCommand::RankUp { ability: shield }));
    assert_eq!(ranked.hero.skill_points, 0);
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
fn rank_cap_and_level_gate_do_not_consume_points() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let volley = AbilityId::SableVolley;
    let rank_volley = MatchCommand::RankUp { ability: volley };
    let mana = game.hero.mana;
    assert!(!game.cast(volley));
    assert_eq!(game.hero.mana, mana);
    assert!(game.events.contains(&SimEvent::AbilityLocked(volley)));

    game.grant_xp(100.0);
    assert!(!game.apply_command(rank_volley));
    assert_eq!(game.hero.skill_points, 1);
    game.grant_xp(1400.0);
    assert!(game.apply_command(rank_volley));
    assert_eq!(rank(&game, volley), 1);
    common::release(&mut game, volley);

    let piercing = AbilityId::SablePiercingShot;
    let rank_piercing = MatchCommand::RankUp { ability: piercing };
    assert!(game.apply_command(rank_piercing));
    assert!(game.apply_command(rank_piercing));
    assert_eq!(rank(&game, piercing), 3);
    let points = game.hero.skill_points;
    assert!(!game.apply_command(rank_piercing));
    assert_eq!(game.hero.skill_points, points);
}

#[test]
fn cooldown_only_blocks_the_slot_that_was_cast() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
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
    ranked.grant_xp(100.0);
    assert!(ranked.apply_command(MatchCommand::RankUp { ability: charge }));
    common::release(&mut baseline, charge);
    common::release(&mut ranked, charge);
    assert!(ranked.hero.position.x - baseline.hero.position.x > 0.7);
}
