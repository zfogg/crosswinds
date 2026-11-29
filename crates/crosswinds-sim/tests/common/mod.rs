use std::sync::LazyLock;

use crosswinds_sim::{AttackOutcome, CombatBody, MatchState, SimEvent, Terrain};

#[allow(dead_code)]
pub fn resolved(game: &MatchState, outcome: AttackOutcome) -> bool {
    game.events.iter().any(|event| {
        matches!(event, SimEvent::AttackResolved(result)
            if result.source == game.hero.combatant() && result.outcome == outcome)
    })
}

#[allow(dead_code)]
pub fn release(game: &mut crosswinds_sim::MatchState, ability: crosswinds_sim::AbilityId) {
    assert!(game.cast(ability));
    wait_for_release(game, ability);
}

#[allow(dead_code)]
pub fn wait_for_release(game: &mut crosswinds_sim::MatchState, ability: crosswinds_sim::AbilityId) {
    for _ in 0..60 {
        game.tick(1.0 / 60.0);
        if game
            .events
            .contains(&crosswinds_sim::SimEvent::AbilityReleased(ability))
        {
            return;
        }
    }
    panic!("{ability:?} did not release");
}

pub fn arena() -> &'static Terrain {
    static MAP: LazyLock<Terrain> = LazyLock::new(|| {
        Terrain::from_ron(include_str!("../../testdata/combat_arena.ron"))
            .expect("combat arena fixture must load")
    });
    &MAP
}
