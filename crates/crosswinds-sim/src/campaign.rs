#[cfg(test)]
mod tests {
    use crate::{
        AbilityId, CombatBody, Combatant, HeroId, HeroInstanceId, MatchCommand, MatchState,
        SimEvent, Team, TeamRole,
    };
    use glam::Vec3;

    #[test]
    fn aim_contact_identifies_the_enemy_hit_instead_of_the_first_opponent() {
        let mut game = MatchState::campaign(
            [HeroId::Sable; 5],
            [
                HeroId::Sable,
                HeroId::Ione,
                HeroId::Sable,
                HeroId::Sable,
                HeroId::Sable,
            ],
        );
        game.map = crate::match_state::MatchTerrain::Static(crate::test_arena());
        let target = TeamRole::Jungler.hero(Team::Gale);
        let hero = game.hero_instance_mut(target).unwrap();
        hero.position = Vec3::new(-6.0, 1.0, -2.6);
        hero.health = 185.0;
        let contact = game
            .aim_contact([-8.0, 1.0, -2.6], [1.0, 1.0, -2.6])
            .target
            .unwrap();
        assert!(matches!(contact.kind, crate::TargetKind::Hero(id) if id == target));
        assert_eq!(contact.health, 185.0);
        assert_eq!(
            game.hero_instance(target).unwrap().definition.id,
            HeroId::Ione
        );
    }

    #[test]
    fn assists_credit_recent_teammates_once_per_defeat() {
        let mut state = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let killer = TeamRole::Top.hero(Team::Tide);
        let fresh = TeamRole::Mid.hero(Team::Tide);
        let expired = TeamRole::Jungler.hero(Team::Tide);
        let hit = |state: &mut MatchState, id, amount| {
            let source = state.hero_instance(id).unwrap().combatant();
            state.events.clear();
            state.enemy.receive_hit(source, amount, &mut state.events);
            state.record_hero_stats();
        };
        hit(&mut state, expired, 1.0);
        state.time = 11.0;
        hit(&mut state, fresh, 1.0);
        hit(&mut state, fresh, 1.0);
        hit(&mut state, killer, 5000.0);
        assert_eq!(state.hero.stats.kills, 1);
        assert_eq!(state.hero.stats.assists, 0);
        assert_eq!(state.enemy.stats.deaths, 1);
        assert_eq!(state.hero_instance(fresh).unwrap().stats.assists, 1);
        assert_eq!(state.hero_instance(expired).unwrap().stats.assists, 0);

        state.enemy.health = state.enemy.definition.health;
        hit(&mut state, killer, 5000.0);
        assert_eq!(state.hero.stats.kills, 2);
        assert_eq!(state.enemy.stats.deaths, 2);
        assert_eq!(state.hero_instance(fresh).unwrap().stats.assists, 1);
    }

    #[test]
    fn each_seat_can_move_and_cast_its_own_kit() {
        let mut state = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let spawns: Vec<_> = state
            .heroes()
            .map(|hero| (hero.instance, hero.position, hero.facing))
            .collect();
        assert_eq!(spawns.len(), 10);
        assert_eq!(
            state
                .heroes()
                .filter(|hero| hero.team == Team::Gale)
                .count(),
            5
        );
        for (id, position, _) in &spawns {
            assert!(spawns.iter().all(|(other, other_position, _)| id == other
                || position.distance(*other_position) > 1.0));
        }
        let commands = spawns.iter().flat_map(|&(id, _, facing)| {
            [
                (
                    id,
                    MatchCommand::RankUp {
                        ability: AbilityId::SablePiercingShot,
                    },
                ),
                (
                    id,
                    MatchCommand::Move {
                        direction: facing.to_array(),
                    },
                ),
                (
                    id,
                    MatchCommand::Move {
                        direction: facing.to_array(),
                    },
                ),
                (
                    id,
                    MatchCommand::Cast {
                        ability: AbilityId::SablePiercingShot,
                    },
                ),
            ]
        });
        let cast_results = state.step_campaign(commands);
        assert_eq!(cast_results.len(), 20);
        assert!(cast_results.iter().all(|&(_, _, accepted)| accepted));
        for &(id, spawn, _) in &spawns {
            let hero = state.hero_instance(id).unwrap();
            assert!(hero.position.distance(spawn) > 0.0 && hero.position.distance(spawn) < 0.14);
            assert!(state.cast_view_for(id, 0.0).unwrap().windup);
        }
        for _ in 0..60 {
            state.step_campaign([]);
        }
        assert!(state.heroes().all(|hero| hero.mana < hero.definition.mana));
    }

    #[test]
    fn ranged_damage_identifies_the_exact_victim_among_duplicate_picks() {
        let mut state = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        state.map = crate::match_state::MatchTerrain::Static(crate::test_arena());
        let attacker = HeroInstanceId(2);
        let first = HeroInstanceId(7);
        let second = HeroInstanceId(8);
        state.hero_instance_mut(attacker).unwrap().position = Vec3::new(-2.0, 1.0, 0.0);
        state.hero_instance_mut(first).unwrap().position = Vec3::new(0.0, 1.0, 0.0);
        state.hero_instance_mut(second).unwrap().position = Vec3::new(2.0, 1.0, 0.0);
        state.step_campaign([
            (
                attacker,
                MatchCommand::RankUp {
                    ability: AbilityId::SablePiercingShot,
                },
            ),
            (
                attacker,
                MatchCommand::Aim {
                    direction: Vec3::X.to_array(),
                },
            ),
            (
                attacker,
                MatchCommand::Cast {
                    ability: AbilityId::SablePiercingShot,
                },
            ),
        ]);
        let mut victims = Vec::new();
        for _ in 0..80 {
            state.step_campaign([]);
            victims.extend(state.events.iter().filter_map(|event| match event {
                SimEvent::Damage(damage)
                    if damage.source == state.hero_instance(attacker).unwrap().combatant() =>
                {
                    assert_eq!(damage.ability(), Some(AbilityId::SablePiercingShot));
                    assert!(damage.amount > 0.0);
                    match damage.target {
                        Combatant::Hero { id, .. } => Some(id),
                        _ => None,
                    }
                }
                _ => None,
            }));
        }
        assert_eq!(victims, [first, second]);
    }
}
