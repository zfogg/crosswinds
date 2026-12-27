mod common;

use crosswinds_sim::{AbilityId, HeroId, MatchCommand, MatchState, Player, SimEvent, StatusEffect};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

fn cooldown(game: &MatchState, id: AbilityId) -> f32 {
    game.hero
        .abilities()
        .find(|(definition, _)| definition.id == id)
        .unwrap()
        .1
        .cooldown
}

#[test]
fn cast_tracks_updated_aim_and_releases_from_the_current_origin() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let ability = AbilityId::SablePiercingShot;
    common::unlock(&mut game, ability);
    common::unlock(&mut game, AbilityId::SableSidestep);
    let mana = game.hero.mana;
    assert!(game.apply_command(MatchCommand::Cast { ability }));
    assert!(game.events.contains(&SimEvent::AbilityStarted(ability)));
    assert_eq!(game.hero.mana, mana);
    assert_eq!(cooldown(&game, ability), 0.0);
    assert!(game.cast_view(0.0).unwrap().windup);
    assert!(!game.apply_command(MatchCommand::BasicAttack));
    assert!(!game.cast(AbilityId::SableSidestep));

    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::Z.to_array(),
    }));
    assert!(game.apply_command(MatchCommand::Move {
        direction: Vec3::Z.to_array(),
    }));
    let origin = game.hero.position;
    for _ in 0..9 {
        game.tick(DT);
        assert!(game.projectile_frames().next().is_none());
    }
    for _ in 0..3 {
        game.tick(DT);
        if game.events.contains(&SimEvent::AbilityReleased(ability)) {
            break;
        }
    }
    assert!(game.events.contains(&SimEvent::AbilityReleased(ability)));
    let shot = game.projectile_frames().next().unwrap();
    assert_eq!(shot.direction, Vec3::Z.to_array());
    assert!(shot.position[2] >= origin.z);
    assert_eq!(game.hero.mana, mana - 40.0);
    assert_eq!(cooldown(&game, ability), 5.0);
    assert!(!game.cast_view(0.0).unwrap().windup);
    assert!(!game.apply_command(MatchCommand::BasicAttack));
    assert!(!game.cast(AbilityId::SableSidestep));

    for _ in 0..12 {
        game.tick(DT);
    }
    assert!(game.cast_view(0.0).is_none());
    assert!(!game.cast(ability));
    assert!(game.cast(AbilityId::SableSidestep));
}

#[test]
fn every_hero_ability_releases_only_after_its_windup() {
    for hero in [HeroId::Brann, HeroId::Sable, HeroId::Ione] {
        let abilities: Vec<_> = MatchState::on_map(hero, common::arena())
            .hero
            .definition
            .abilities
            .iter()
            .map(|ability| ability.id)
            .collect();
        for ability in abilities {
            let mut game = MatchState::on_map(hero, common::arena());
            game.hero.level = 6;
            game.hero.skill_points = 1;
            if game
                .hero
                .abilities()
                .find(|(definition, _)| definition.id == ability)
                .unwrap()
                .1
                .rank
                == 0
            {
                assert!(game.apply_command(MatchCommand::RankUp { ability }));
            }
            let point = game.hero.position + game.hero.facing * 5.0 - Vec3::Y;
            assert!(game.apply_command(MatchCommand::AimAt {
                point: point.to_array()
            }));
            assert!(game.cast(ability), "could not start {ability:?}");
            assert!(!game.events.contains(&SimEvent::AbilityReleased(ability)));
            for _ in 0..60 {
                game.tick(DT);
                if game.events.contains(&SimEvent::AbilityReleased(ability)) {
                    break;
                }
            }
            assert!(
                game.events.contains(&SimEvent::AbilityReleased(ability)),
                "{ability:?} never released"
            );
        }
    }
}

#[test]
fn attack_and_ability_with_the_same_windup_release_on_the_same_tick() {
    let mut attack = MatchState::on_map(HeroId::Sable, common::arena());
    let mut cast = MatchState::on_map(HeroId::Sable, common::arena());
    let ability = AbilityId::SablePiercingShot;
    common::unlock(&mut cast, ability);
    attack.hero.definition.attack_windup = 0.2;
    cast.hero
        .definition
        .abilities
        .iter_mut()
        .find(|item| item.id == ability)
        .unwrap()
        .windup = 0.2;
    let attacker = attack.hero.instance;
    let caster = cast.hero.instance;
    attack.step_campaign([(attacker, MatchCommand::BasicAttack)]);
    cast.step_campaign([(caster, MatchCommand::Cast { ability })]);
    for tick in 1..=30 {
        attack.step_campaign([]);
        cast.step_campaign([]);
        let attack_released = attack
            .events
            .iter()
            .any(|event| matches!(event, SimEvent::AttackReleased { .. }));
        let cast_released = cast.events.contains(&SimEvent::AbilityReleased(ability));
        assert_eq!(
            attack_released, cast_released,
            "release mismatch at tick {tick}"
        );
        if attack_released {
            return;
        }
    }
    panic!("neither action released");
}

#[test]
fn final_tick_aim_controls_the_authoritative_basic_attack() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let player = game.hero.instance;
    game.step_campaign([(player, MatchCommand::BasicAttack)]);
    let windup = game.hero.definition.attack_windup;
    while game.basic_windup(game.hero.team, 0.0).unwrap().progress < 0.85 {
        game.step_campaign([]);
    }
    let outcomes = game.step_campaign([(
        player,
        MatchCommand::Aim {
            direction: Vec3::Z.to_array(),
        },
    )]);
    assert!(outcomes[0].2);
    for _ in 0..((windup / DT).ceil() as usize + 2) {
        if game.projectile_frames().next().is_some() {
            break;
        }
        game.step_campaign([]);
    }
    assert_eq!(
        game.projectile_frames().next().unwrap().direction,
        Vec3::Z.to_array()
    );
}

#[test]
fn final_tick_aim_controls_the_authoritative_ability_release() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let player = game.hero.instance;
    let ability = AbilityId::SablePiercingShot;
    common::unlock(&mut game, ability);
    let windup = game
        .hero
        .definition
        .abilities
        .iter()
        .find(|item| item.id == ability)
        .unwrap()
        .windup;
    game.step_campaign([(player, MatchCommand::Cast { ability })]);
    while (1.0 - game.cast_view(0.0).unwrap().pose) * windup > DT - 0.000001 {
        game.step_campaign([]);
        assert!(game.cast_view(0.0).unwrap().windup);
    }
    let results = game.step_campaign([(
        player,
        MatchCommand::Aim {
            direction: Vec3::Z.to_array(),
        },
    )]);
    assert!(results[0].2);
    assert!(game.events.contains(&SimEvent::AbilityReleased(ability)));
    assert_eq!(
        game.projectile_frames().next().unwrap().direction,
        Vec3::Z.to_array()
    );
}

#[test]
fn final_tick_ground_target_controls_the_authoritative_zone() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    let player = game.hero.instance;
    let ability = AbilityId::IoneGroundSlow;
    common::unlock(&mut game, ability);
    let windup = game
        .hero
        .definition
        .abilities
        .iter()
        .find(|item| item.id == ability)
        .unwrap()
        .windup;
    let initial = game.hero.position + Vec3::new(0.0, -1.0, -1.0);
    let target = game.hero.position + Vec3::new(0.0, -1.0, 3.0);
    game.step_campaign([
        (
            player,
            MatchCommand::AimAt {
                point: initial.to_array(),
            },
        ),
        (player, MatchCommand::Cast { ability }),
    ]);
    while (1.0 - game.cast_view(0.0).unwrap().pose) * windup > DT - 0.000001 {
        game.step_campaign([]);
        assert!(game.cast_view(0.0).unwrap().windup);
    }
    let results = game.step_campaign([(
        player,
        MatchCommand::AimAt {
            point: target.to_array(),
        },
    )]);
    assert!(results[0].2);
    assert!(game.events.contains(&SimEvent::AbilityReleased(ability)));
    let zone = game.zones().first().unwrap();
    assert!((zone.center.x - target.x).abs() < 0.01);
    assert!((zone.center.z - target.z).abs() < 0.01);
}

#[test]
fn death_during_windup_cancels_without_cost_or_cooldown() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    let ability = AbilityId::BrannGuardStance;
    common::unlock(&mut game, ability);
    let mana = game.hero.mana;
    assert!(game.cast(ability));
    game.hero.health = 0.0;
    game.tick(DT);
    assert!(game.events.contains(&SimEvent::AbilityCanceled(ability)));
    assert!(game.cast_view(0.0).is_none());
    assert_eq!(game.hero.mana, mana);
    assert_eq!(cooldown(&game, ability), 0.0);
    assert!(game.hero.statuses.is_empty());
}

#[test]
fn a_locked_placement_that_goes_behind_cover_cancels_for_free() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    let ability = AbilityId::IoneGroundSlow;
    common::unlock(&mut game, ability);
    game.hero.position = Vec3::new(-8.0, 1.0, -0.5);
    let aim = Vec3::new(0.0, 0.0, -0.5);
    assert!(game.apply_command(MatchCommand::AimAt {
        point: aim.to_array()
    }));
    assert!(game.cast(ability));
    game.hero.position.z = -4.4;
    let mana = game.hero.mana;
    for _ in 0..20 {
        game.tick(DT);
        if game.events.contains(&SimEvent::AbilityCanceled(ability)) {
            break;
        }
    }
    assert!(game.events.contains(&SimEvent::InvalidPlacement(ability)));
    assert!(game.events.contains(&SimEvent::AbilityCanceled(ability)));
    assert_eq!(game.hero.mana, mana);
    assert_eq!(cooldown(&game, ability), 0.0);
    assert!(game.zones().is_empty());
}

#[test]
fn movement_commands_respect_slow_without_canceling_a_cast() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    let ability = AbilityId::IoneShield;
    common::unlock(&mut game, ability);
    game.hero.statuses.push(StatusEffect::Slowed {
        multiplier: 0.5,
        remaining: 1.0,
    });
    let start = game.hero.position;
    assert!(game.cast(ability));
    assert!(game.apply_command(MatchCommand::Move {
        direction: Vec3::X.to_array()
    }));
    assert!((game.hero.position.x - start.x - 0.06).abs() < 1e-4);
    assert!(game.cast_view(0.0).unwrap().windup);
}
