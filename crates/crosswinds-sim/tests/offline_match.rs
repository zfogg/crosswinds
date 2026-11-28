use crosswinds_sim::{HeroDefinition, HeroId, MatchState, SimEvent};

#[test]
fn roster_has_three_distinct_roles() {
    let roster = HeroDefinition::roster();
    assert_eq!(roster.len(), 3);
    assert!(roster.iter().any(|hero| hero.id == HeroId::Brann && hero.attack_range < 5.0));
    assert!(roster.iter().any(|hero| hero.id == HeroId::Sable && hero.attack_range > 10.0));
    assert!(roster.iter().any(|hero| hero.id == HeroId::Ione && hero.mana > 400.0));
}

#[test]
fn ability_rejects_without_mana_and_casts_with_mana() {
    let mut state = MatchState::new(HeroId::Ione);
    state.hero.mana = 0.0;
    assert!(!state.cast());
    assert!(state.events.contains(&SimEvent::NotEnoughMana));
    state.hero.mana = 100.0;
    assert!(state.cast());
    assert!(state.events.contains(&SimEvent::AbilityCast));
}

#[test]
fn anchor_opens_on_fixed_tick() {
    let mut state = MatchState::new(HeroId::Brann);
    for _ in 0..120 { state.tick(0.1); }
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

