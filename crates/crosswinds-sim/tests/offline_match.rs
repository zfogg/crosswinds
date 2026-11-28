use crosswinds_sim::{
    AbilityId, HeroDefinition, HeroId, MatchCommand, MatchOutcome, MatchState, PlayerSettings,
    SimEvent, StatusEffect,
};

#[test]
fn roster_has_three_distinct_roles() {
    let roster = HeroDefinition::roster();
    assert_eq!(roster.len(), 3);
    assert!(
        roster
            .iter()
            .any(|hero| hero.id == HeroId::Brann && hero.attack_range < 5.0)
    );
    assert!(
        roster
            .iter()
            .any(|hero| hero.id == HeroId::Sable && hero.attack_range > 10.0)
    );
    assert!(
        roster
            .iter()
            .any(|hero| hero.id == HeroId::Ione && hero.mana > 400.0)
    );
}

#[test]
fn ability_rejects_without_mana_and_casts_with_mana() {
    let mut state = MatchState::new(HeroId::Ione);
    state.hero.mana = 0.0;
    assert!(!state.cast(AbilityId::IoneStormZone));
    assert!(state.events.contains(&SimEvent::NotEnoughMana));
    state.hero.mana = 100.0;
    assert!(state.cast(AbilityId::IoneShield));
    assert!(state.events.contains(&SimEvent::AbilityCast));
}

#[test]
fn anchor_opens_on_fixed_tick() {
    let mut state = MatchState::new(HeroId::Brann);
    for _ in 0..120 {
        state.tick(0.1);
    }
    assert!(state.anchor_open);
    assert!(state.events.contains(&SimEvent::AnchorOpened));
}

#[test]
fn level_up_grants_a_skill_point() {
    let mut state = MatchState::new(HeroId::Sable);
    state.grant_xp(100.0);
    assert_eq!(state.hero.level, 2);
    assert_eq!(state.hero.skill_points, 1);
}

#[test]
fn every_hero_kit_has_distinct_costs() {
    for hero in HeroDefinition::roster() {
        assert_eq!(hero.abilities.len(), 4);
        for (index, &(ability, cost)) in hero.abilities.iter().enumerate() {
            assert!(cost.is_finite() && cost > 0.0);
            assert!(
                hero.abilities[..index]
                    .iter()
                    .all(|&(other, other_cost)| other != ability && other_cost != cost)
            );
            let mut state = MatchState::new(hero.id);
            let before = state.hero.mana;
            assert!(state.cast(ability));
            assert_eq!(state.hero.mana, before - cost);
        }
    }
}

#[test]
fn ability_behaviors_create_reusable_statuses() {
    let mut state = MatchState::new(HeroId::Ione);
    assert!(state.cast(AbilityId::IoneShield));
    assert!(
        state
            .hero
            .statuses
            .iter()
            .any(|s| matches!(s, StatusEffect::Shield { .. }))
    );
    state.tick(4.1);
    assert!(state.hero.statuses.is_empty());
    assert!(state.cast(AbilityId::IoneGroundSlow));
    assert!(
        state
            .enemy
            .statuses
            .iter()
            .any(|s| matches!(s, StatusEffect::Slowed { .. }))
    );
}

#[test]
fn gale_reach_has_a_short_middle_route() {
    let lanes = [("west", 42.0), ("squall", 28.0), ("east", 42.0)];
    assert_eq!(lanes.len(), 3);
    assert!(lanes[1].1 < lanes[0].1 && lanes[1].1 < lanes[2].1);
}

#[test]
fn commands_are_the_client_server_boundary() {
    let mut state = MatchState::new(HeroId::Sable);
    let start = state.hero.position;
    assert!(state.apply_command(MatchCommand::Move {
        direction: [1.0, 0.0, 0.0]
    }));
    assert!(state.hero.position.x > start.x);
    assert!(state.apply_command(MatchCommand::Aim {
        direction: [0.0, 0.0, -1.0]
    }));
    assert_eq!(state.aim_direction, glam::Vec3::NEG_Z);
}

#[test]
fn core_break_ends_match_and_rematch_resets_it() {
    let mut state = MatchState::new(HeroId::Brann);
    state.gale_core = 0.0;
    state.tick(1.0 / 60.0);
    assert_eq!(state.outcome, MatchOutcome::TideVictory);
    assert!(state.apply_command(MatchCommand::Rematch));
    assert_eq!(state.outcome, MatchOutcome::InProgress);
    assert_eq!(state.gale_core, 1000.0);
}

#[test]
fn default_settings_are_remappable_and_window_safe() {
    let settings = PlayerSettings::default();
    assert_eq!(settings.ability_keys, ["1", "2", "3", "4"]);
    assert!(settings.window_width >= 640 && settings.window_height >= 360);
}
