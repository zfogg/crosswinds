mod common;

use crosswinds_sim::{
    AbilityId, HeroId, KestralTransition, MatchCommand, MatchState, Player, PushableKind, SimEvent,
    Slowable, Terrain,
};
use glam::Vec3;

fn place_kestral_fight() -> MatchState {
    let mut game = MatchState::on_map(HeroId::Kestral, common::arena());
    game.grant_xp(1500.0);
    for ability in [
        AbilityId::KestralBelayLine,
        AbilityId::KestralCrossCut,
        AbilityId::KestralLeewardVault,
        AbilityId::KestralTempestMooring,
    ] {
        assert!(game.apply_command(MatchCommand::RankUp { ability }));
    }
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(2.2, 1.0, 0.0);
    game.tick(1.0 / 60.0);
    game
}

#[test]
fn melee_cadence_and_cross_cut_cooldown_refund() {
    let mut game = place_kestral_fight();
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::KestralCrossCut);
    for _ in 0..15 {
        game.tick(1.0 / 60.0);
    }
    let cd_before = game.hero.ability_states()[1].cooldown;
    assert!(cd_before > 1.0);

    let hp_before = game.enemy.health;
    for _ in 0..3 {
        game.hero.attack_cooldown = 0.0;
        assert!(game.apply_command(MatchCommand::BasicAttack {}));
        for _ in 0..36 {
            game.tick(1.0 / 60.0);
        }
    }
    // 50 + 50 + (50 + 15) = 165 damage across 3 beats.
    assert!(game.enemy.health <= hp_before - 165.0 + 0.01);
    assert!(game.hero.ability_states()[1].cooldown <= cd_before - 1.4);
}

#[test]
fn ambush_lash_primes_on_elevation_drop_and_slows_target() {
    let mut game = place_kestral_fight();
    game.hero.position = Vec3::new(0.0, 3.0, 0.0);
    game.tick(1.0 / 60.0);
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.tick(1.0 / 60.0);
    assert!(
        game.events
            .iter()
            .any(|e| matches!(e, SimEvent::Kestral(KestralTransition::AmbushPrimed)))
    );

    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    assert!(game.apply_command(MatchCommand::BasicAttack {}));
    for _ in 0..15 {
        game.tick(1.0 / 60.0);
    }
    assert!(game.enemy.is_slowed());
}

#[test]
fn belay_line_yanks_movable_scenery_and_clashes_with_heroes() {
    let mut game = MatchState::on_map(HeroId::Kestral, Terrain::the_bellring());
    game.grant_xp(1500.0);
    assert!(game.apply_command(MatchCommand::RankUp {
        ability: AbilityId::KestralBelayLine,
    }));
    let wall = game
        .pushable_walls()
        .iter()
        .find(|w| w.kind() == PushableKind::CourierCart)
        .expect("Bellring courier cart")
        .clone();
    let wall_id = wall.id();
    let start_pos = Vec3::from_array(wall.bounds().center);
    game.hero.position = Vec3::new(start_pos.x - 5.0, 1.0, start_pos.z);
    game.enemy.position = Vec3::new(start_pos.x + 20.0, 1.0, start_pos.z);
    game.tick(1.0 / 60.0);

    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::KestralBelayLine);
    for _ in 0..25 {
        game.tick(1.0 / 60.0);
    }
    let end_x = game
        .pushable_walls()
        .iter()
        .find(|w| w.id() == wall_id)
        .unwrap()
        .bounds()
        .center[0];
    assert!(
        end_x < start_pos.x - 0.5,
        "movable cover should be yanked toward Kestral"
    );

    // Clash against an enemy hero in clear space.
    let mut clash = place_kestral_fight();
    clash.hero.position = Vec3::new(-4.0, 1.0, 0.0);
    clash.enemy.position = Vec3::new(4.0, 1.0, 0.0);
    clash.tick(1.0 / 60.0);
    assert!(clash.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut clash, AbilityId::KestralBelayLine);
    assert!(clash.enemy.position.x < 3.5);
    assert!(clash.hero.position.x > -3.5);
}

#[test]
fn cross_cut_triggers_wall_spark_off_cover() {
    let mut game = MatchState::on_map(HeroId::Kestral, Terrain::the_bellring());
    game.grant_xp(1500.0);
    assert!(game.apply_command(MatchCommand::RankUp {
        ability: AbilityId::KestralCrossCut,
    }));
    let wall = game
        .pushable_walls()
        .iter()
        .find(|w| w.kind() == PushableKind::Planter)
        .expect("Bellring planter");
    let wall_pos = Vec3::from_array(wall.bounds().center);
    game.hero.position = Vec3::new(wall_pos.x - 2.4, 1.0, wall_pos.z);
    game.enemy.position = Vec3::new(wall_pos.x - 5.0, 1.0, wall_pos.z);
    game.tick(1.0 / 60.0);

    let hp_before = game.enemy.health;
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::KestralCrossCut);
    assert!(
        game.events
            .iter()
            .any(|e| matches!(e, SimEvent::Kestral(KestralTransition::CrossCutWallSpark)))
    );
    for _ in 0..30 {
        game.tick(1.0 / 60.0);
    }
    assert!(
        game.enemy.health < hp_before,
        "Wall-Spark rebound should hit the enemy behind Kestral"
    );
}

#[test]
fn leeward_vault_crosses_low_cover() {
    let mut game = MatchState::on_map(HeroId::Kestral, Terrain::the_bellring());
    game.grant_xp(1500.0);
    assert!(game.apply_command(MatchCommand::RankUp {
        ability: AbilityId::KestralLeewardVault,
    }));
    let wall = game
        .pushable_walls()
        .iter()
        .find(|w| w.kind() == PushableKind::HollowLog)
        .expect("Bellring hollow log");
    let wall_pos = Vec3::from_array(wall.bounds().center);
    game.hero.position = Vec3::new(wall_pos.x - 2.2, 1.0, wall_pos.z);
    game.tick(1.0 / 60.0);

    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::KestralLeewardVault);
    assert!(
        game.hero.position.x > wall_pos.x + 1.0,
        "Leeward Vault should cleanly vault over waist-high movable cover"
    );
    assert!(
        game.events
            .iter()
            .any(|e| matches!(e, SimEvent::Kestral(KestralTransition::LeewardCoverVault)))
    );
}

#[test]
fn tempest_mooring_snaps_perimeter_and_tethers_on_third_hit() {
    let mut game = place_kestral_fight();
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::KestralTempestMooring);
    for _ in 0..18 {
        game.tick(1.0 / 60.0);
    }
    assert_eq!(game.tempest_moorings().len(), 1);
    let center = game.tempest_moorings()[0].center;

    // Enemy crossing the 6.5m perimeter snaps a line and gets slowed.
    game.enemy.position = center + Vec3::X * 5.5;
    game.tick(1.0 / 60.0);
    game.enemy.position = center + Vec3::X * 6.3;
    game.tick(1.0 / 60.0);
    assert!(game.enemy.is_slowed());
    assert!(
        game.events
            .iter()
            .any(|e| matches!(e, SimEvent::Kestral(KestralTransition::MooringLineSnapped)))
    );

    // 3rd melee hit inside the ring tethers the enemy back toward center.
    let mut tethered = false;
    for _ in 0..3 {
        game.hero.position = Vec3::new(center.x - 0.5, 1.0, center.z);
        game.enemy.position = Vec3::new(center.x + 1.5, 1.0, center.z);
        game.hero.attack_cooldown = 0.0;
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::X.to_array(),
        }));
        assert!(game.apply_command(MatchCommand::BasicAttack {}));
        for _ in 0..36 {
            game.tick(1.0 / 60.0);
            tethered |= game
                .events
                .iter()
                .any(|e| matches!(e, SimEvent::Kestral(KestralTransition::MooringTethered)));
        }
    }
    assert!(
        tethered,
        "Riptide Finisher inside Tempest Mooring should tether the target"
    );
}
