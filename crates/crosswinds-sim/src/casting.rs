use glam::Vec3;

use crate::commands::ActionWindup;

use crate::{
    AbilityId, AbilityRank, AbilityRejection, ChannelInterrupt, CombatBody, CrowdControllable,
    HeroInstanceId, MatchOutcome, MatchState, PlacedZone, PlacementPreview, Player, Shockwave,
    SimEvent, StatusEffect, ZoneKind,
    heroes::brann,
    physics::projectiles::{Bolt, BoltEffect, OrbArc},
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct QueuedCast {
    pub index: usize,
    pub rank: AbilityRank,
    recall_screen: Option<u32>,
    delivery_gust: bool,
}

#[cfg(test)]
mod folding_screen_tests {
    use super::*;
    use crate::{HeroId, MatchCommand, ScreenPhase};

    fn game() -> MatchState {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let ability = &mut game.hero.definition.abilities[0];
        ability.id = AbilityId::PipFoldaway;
        ability.mana = 40.0;
        ability.windup = 0.5;
        ability.recovery = 0.2;
        ability.ranks[0].cooldown = 8.0;
        game.hero.ability_states[0].rank = 1;
        game
    }

    fn aim(game: &mut MatchState, point: [f32; 3]) {
        assert!(game.apply_command(MatchCommand::AimAt { point }));
    }

    #[test]
    fn foldaway_tracks_aim_then_recalls_after_a_separate_windup() {
        let mut game = game();
        let hero = game.hero.instance;
        let mana = game.hero.mana;
        aim(&mut game, [0.0, 0.0, 6.0]);
        assert!(game.cast(AbilityId::PipFoldaway));
        game.advance_cast_for(hero, 0.49);
        assert!(game.dynamic_pushables().all(|wall| wall.screen.is_none()));
        aim(&mut game, [3.0, 0.0, 6.0]);
        game.time = 0.51;
        game.advance_cast_for(hero, 0.02);
        assert_eq!(game.hero.mana, mana - 40.0);
        let screen = game
            .dynamic_pushables()
            .find(|wall| wall.screen.is_some())
            .unwrap();
        assert!((screen.bounds.center[0] - 3.0).abs() < 0.01);
        game.advance_folding_screens(0.4);
        game.time = 1.0;
        game.advance_cast_for(hero, 0.0);
        aim(&mut game, [3.0, 1.0, 6.0]);
        game.hero.mana = 0.0;
        assert!(
            game.preview_placement(AbilityId::PipFoldaway, Vec3::new(3.0, 1.0, 6.0))
                .unwrap()
                .ready
        );
        assert!(game.cast(AbilityId::PipFoldaway));
        game.advance_cast_for(hero, 0.19);
        assert_eq!(
            game.dynamic_pushables()
                .find_map(|wall| wall.screen)
                .unwrap()
                .phase,
            ScreenPhase::Open
        );
        game.time = 1.21;
        game.advance_cast_for(hero, 0.02);
        assert_eq!(
            game.dynamic_pushables()
                .find_map(|wall| wall.screen)
                .unwrap()
                .phase,
            ScreenPhase::Folding
        );
        assert_eq!(game.hero.mana, 0.0);
        assert!((game.hero.ability_states[0].cooldown - 5.6).abs() < 0.001);
    }

    #[test]
    fn invalid_release_does_not_spend_mana_or_start_cooldown() {
        let mut game = game();
        let hero = game.hero.instance;
        let mana = game.hero.mana;
        aim(&mut game, [0.0, 0.0, 6.0]);
        assert!(game.cast(AbilityId::PipFoldaway));
        game.enemy.position = Vec3::new(0.0, 1.0, 6.0);
        game.time = 0.5;
        game.advance_cast_for(hero, 0.5);
        assert_eq!(game.hero.mana, mana);
        assert_eq!(game.hero.ability_states[0].cooldown, 0.0);
        assert!(game.dynamic_pushables().all(|wall| wall.screen.is_none()));
    }

    #[test]
    fn recall_fails_if_the_aim_moves_away_during_the_windup() {
        let mut game = game();
        let hero = game.hero.instance;
        aim(&mut game, [0.0, 0.0, 6.0]);
        assert!(game.cast(AbilityId::PipFoldaway));
        game.time = 0.5;
        game.advance_cast_for(hero, 0.5);
        game.advance_folding_screens(0.4);
        game.time = 1.0;
        game.advance_cast_for(hero, 0.0);
        aim(&mut game, [0.0, 1.0, 6.0]);
        assert!(game.cast(AbilityId::PipFoldaway));
        aim(&mut game, [8.0, 1.0, 6.0]);
        game.time = 1.21;
        game.advance_cast_for(hero, 0.21);
        assert_eq!(
            game.dynamic_pushables()
                .find_map(|wall| wall.screen)
                .unwrap()
                .phase,
            ScreenPhase::Open
        );
        assert_eq!(game.hero.ability_states[0].cooldown, 8.0);
        assert!(game.events.iter().any(|event| matches!(
            event,
            SimEvent::CastEnded {
                ability: AbilityId::PipFoldaway,
                released: false,
                ..
            }
        )));
    }

    #[test]
    fn recall_is_cancelled_when_an_enemy_pushes_during_the_windup() {
        let mut game = game();
        let hero = game.hero.instance;
        aim(&mut game, [0.0, 0.0, 6.0]);
        assert!(game.cast(AbilityId::PipFoldaway));
        game.time = 0.5;
        game.advance_cast_for(hero, 0.5);
        game.advance_folding_screens(0.4);
        game.time = 1.0;
        game.advance_cast_for(hero, 0.0);
        aim(&mut game, [0.0, 1.0, 6.0]);
        assert!(game.cast(AbilityId::PipFoldaway));
        game.enemy.position = Vec3::new(0.0, 1.0, 7.0);
        assert!(game.apply_hero_command(
            game.enemy.instance,
            MatchCommand::Move {
                direction: [0.0, 0.0, -1.0]
            },
            0.5,
            false
        ));
        game.time = 1.21;
        game.advance_cast_for(hero, 0.21);
        assert_eq!(
            game.dynamic_pushables()
                .find_map(|wall| wall.screen)
                .unwrap()
                .phase,
            ScreenPhase::Open
        );
        assert_eq!(game.hero.ability_states[0].cooldown, 8.0);
        assert!(game.events.iter().any(|event| matches!(
            event,
            SimEvent::FoldingScreen(crate::ScreenTransition::RecallContested)
        )));
    }

    #[test]
    fn server_tick_path_releases_foldaway_at_the_latest_aim() {
        let mut game = game();
        game.bots.clear();
        let hero = game.hero.instance;
        let commands = [
            (
                hero,
                MatchCommand::AimAt {
                    point: [0.0, 0.0, 6.0],
                },
            ),
            (
                hero,
                MatchCommand::Cast {
                    ability: AbilityId::PipFoldaway,
                },
            ),
        ];
        assert!(
            game.step_campaign(commands)
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        for tick in 0..29 {
            if tick == 10 {
                game.step_campaign([(
                    hero,
                    MatchCommand::AimAt {
                        point: [3.0, 0.0, 6.0],
                    },
                )]);
            } else {
                game.step_campaign([]);
            }
        }
        assert!(game.dynamic_pushables().all(|wall| wall.screen.is_none()));
        for _ in 0..3 {
            game.step_campaign([]);
        }
        let screen = game
            .dynamic_pushables()
            .find(|wall| wall.screen.is_some())
            .unwrap();
        assert!((screen.bounds.center[0] - 3.0).abs() < 0.01);
    }

    #[test]
    fn express_route_uses_held_movement_direction_at_cast_time() {
        for (direction, server_tick) in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
            .into_iter()
            .flat_map(|direction| [(direction, false), (direction, true)])
        {
            let mut game = MatchState::arena_practice_with_seed(HeroId::Pip, 0);
            game.hero.position = Vec3::new(0.0, 1.0, 0.0);
            game.hero.ability_states[1].rank = 1;
            let owner = game.hero.instance;
            let commands = [
                MatchCommand::Move {
                    direction: direction.to_array(),
                },
                MatchCommand::Aim {
                    direction: Vec3::Y.to_array(),
                },
                MatchCommand::Cast {
                    ability: AbilityId::PipExpressRoute,
                },
            ];
            if server_tick {
                assert!(
                    game.step_campaign(commands.into_iter().map(|command| (owner, command)))
                        .iter()
                        .all(|(_, _, accepted)| *accepted)
                );
            } else {
                game.step(commands);
            }
            if server_tick {
                for _ in 0..20 {
                    game.step_campaign([]);
                    if game.is_express_dashing(owner) {
                        break;
                    }
                }
                assert!(game.is_express_dashing(owner));
            } else {
                game.advance_cast_for(owner, 0.2);
            }
            let before = game.hero.position;
            if server_tick {
                game.step_campaign([]);
            } else {
                game.advance_body_dashes(0.05);
            }
            let moved = (game.hero.position - before)
                .with_y(0.0)
                .normalize_or_zero();
            assert!(
                moved.dot(direction) > 0.999,
                "dash should follow held movement: {direction:?}, server tick: {server_tick}"
            );
        }
    }

    #[test]
    fn express_route_tracks_aim_then_moves_over_ticks_and_leaves_a_ribbon() {
        let mut game = game();
        game.bots.clear();
        let definition = &mut game.hero.definition.abilities[1];
        definition.id = AbilityId::PipExpressRoute;
        definition.mana = 45.0;
        definition.windup = 0.15;
        definition.recovery = 0.2;
        definition.ranks[0].cooldown = 7.0;
        game.hero.ability_states[1].rank = 1;
        let hero = game.hero.instance;
        let mana = game.hero.mana;
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::Z.to_array()
        }));
        assert!(game.cast(AbilityId::PipExpressRoute));
        game.advance_cast_for(hero, 0.1);
        assert!(!game.is_express_dashing(hero));
        assert!(game.apply_command(MatchCommand::Aim {
            direction: Vec3::X.to_array()
        }));
        game.time = 0.16;
        game.advance_cast_for(hero, 0.06);
        assert!(game.is_express_dashing(hero));
        assert_eq!(game.hero.position, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(game.hero.mana, mana - 45.0);
        for _ in 0..20 {
            game.advance_body_dashes(0.05);
            if !game.is_express_dashing(hero) {
                break;
            }
        }
        assert!(game.hero.position.x > 4.0);
        assert_eq!(game.wind_ribbons().len(), 1);
        assert!(game.events.iter().any(|event| matches!(event, SimEvent::AbilityDash { ability: AbilityId::PipExpressRoute, distance } if *distance > 4.0)));
    }
}

#[cfg(test)]
mod parcel_post_tests {
    use super::*;
    use crate::{
        HeroId, MatchCommand, Slowable, Team, TeamRole, TerrainBox, TerrainImpulseSource,
        TerrainImpulseTransition,
    };

    fn game() -> MatchState {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.hero.previous_position = game.hero.position;
        let definition = &mut game.hero.definition.abilities[2];
        definition.id = AbilityId::PipParcelPost;
        definition.mana = 55.0;
        definition.windup = 0.25;
        definition.recovery = 0.2;
        game.hero.ability_states[2].rank = 1;
        game.bots.clear();
        game
    }

    fn position(game: &mut MatchState, id: HeroInstanceId, point: Vec3) {
        let hero = game.hero_instance_mut(id).unwrap();
        hero.position = point;
        hero.previous_position = point;
    }

    fn shoot(game: &mut MatchState, aim: Vec3) {
        assert!(game.apply_command(MatchCommand::AimAt {
            point: aim.to_array()
        }));
        assert!(game.cast(AbilityId::PipParcelPost));
        game.time = 0.26;
        game.advance_cast_for(game.hero.instance, 0.26);
        assert_eq!(
            game.projectile_frames().next().unwrap().kind,
            crate::ProjectileKind::ParcelPost
        );
        game.advance_bolts(0.5);
        assert!(game.events.iter().any(|event| matches!(event, SimEvent::ProjectileImpact(impact) if impact.kind == crate::ProjectileKind::ParcelPost)));
    }

    #[test]
    fn parcel_shields_and_hastens_only_the_first_allied_hero() {
        let mut game = game();
        let ally = TeamRole::Jungler.hero(Team::Tide);
        position(&mut game, ally, Vec3::new(0.0, 1.0, 5.0));
        let enemy = game.enemy.instance;
        position(&mut game, enemy, Vec3::new(0.0, 1.0, 8.0));
        let ally_health = game.hero_instance(ally).unwrap().health;
        let enemy_health = game.enemy.health;
        shoot(&mut game, Vec3::new(0.0, 1.0, 10.0));
        let ally = game.hero_instance(ally).unwrap();
        assert_eq!(ally.health, ally_health);
        assert!((ally.shield_amount() - 65.0).abs() < 0.001);
        assert!((ally.speed_multiplier() - 1.25).abs() < 0.001);
        assert!(game.events.iter().any(|event| matches!(event,
            SimEvent::ImpactFeedback { target: crate::ImpactFeedbackTarget::Body(crate::Combatant::Hero { id, .. }), friendly: true, .. } if *id == ally.instance)));
        assert_eq!(game.enemy.health, enemy_health);
    }

    #[test]
    fn parcel_damages_and_slows_an_enemy() {
        let mut game = game();
        let enemy = game.enemy.instance;
        position(&mut game, enemy, Vec3::new(0.0, 1.0, 5.0));
        let before = game.enemy.health;
        shoot(&mut game, Vec3::new(0.0, 1.0, 10.0));
        assert!((game.enemy.health - (before - 65.0)).abs() < 0.001);
        assert!(game.enemy.is_slowed());
        assert!(game.events.iter().any(|event| matches!(event,
            SimEvent::ImpactFeedback { target: crate::ImpactFeedbackTarget::Body(crate::Combatant::Hero { id, .. }), friendly: false, .. } if *id == enemy)));
        assert!((game.enemy.speed_multiplier() - 0.7).abs() < 0.001);
    }

    #[test]
    fn parcel_is_intercepted_by_scenery_and_shoves_it_gradually() {
        let mut game = game();
        let enemy = game.enemy.instance;
        position(&mut game, enemy, Vec3::new(0.0, 1.0, 8.0));
        let before = game.enemy.health;
        let wall = game
            .add_pushable_wall(
                TerrainBox {
                    center: [0.0, 1.0, 5.0],
                    size: [2.0, 2.0, 0.5],
                },
                0.2,
            )
            .unwrap();
        shoot(&mut game, Vec3::new(0.0, 1.0, 10.0));
        assert_eq!(game.enemy.health, before);
        assert_eq!(game.pushable_walls()[wall].bounds().center[2], 5.0);
        assert!(game.events.iter().any(|event| matches!(event,
            SimEvent::ImpactFeedback { target: crate::ImpactFeedbackTarget::Movable(id), friendly: false, .. } if *id == game.pushable_walls()[wall].id())));
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        let z = game.pushable_walls()[wall].bounds().center[2];
        assert!(z > 5.0 && z <= 5.91, "parcel shove: {z}");
        assert!(game.events.iter().any(|event| matches!(
            event,
            SimEvent::TerrainImpulse(
                TerrainImpulseTransition::Completed,
                TerrainImpulseSource::Ability(AbilityId::PipParcelPost)
            )
        )));
    }

    #[test]
    fn parcel_shoves_its_owners_screen_further_without_damaging_it() {
        let mut game = game();
        let id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 5.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        shoot(&mut game, Vec3::new(0.0, 1.0, 10.0));
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert!(wall.bounds().center[2] > 6.2);
        assert_eq!(wall.folding_screen().unwrap().health, 200.0);
    }

    #[test]
    fn parcel_uses_current_aim_and_can_intercept_a_moving_ally() {
        let mut game = game();
        let ally_id = TeamRole::Jungler.hero(Team::Tide);
        let ally = game.hero_instance_mut(ally_id).unwrap();
        ally.previous_position = Vec3::new(1.0, 1.0, 5.0);
        ally.position = Vec3::new(-1.0, 1.0, 5.0);
        assert!(game.apply_command(MatchCommand::AimAt {
            point: [8.0, 1.0, 0.0]
        }));
        assert!(game.cast(AbilityId::PipParcelPost));
        game.advance_cast_for(game.hero.instance, 0.20);
        assert!(game.apply_command(MatchCommand::AimAt {
            point: [0.0, 1.0, 10.0]
        }));
        game.time = 0.26;
        game.advance_cast_for(game.hero.instance, 0.06);
        game.advance_bolts(0.5);
        assert!(game.hero_instance(ally_id).unwrap().shield_amount() > 0.0);
    }

    #[test]
    fn parcel_bursts_when_it_reaches_the_ground() {
        let mut game = game();
        shoot(&mut game, Vec3::new(0.0, -1.0, 6.0));
        assert!(game.projectile_frames().next().is_none());
        assert!(game.events.iter().any(|event| matches!(event, SimEvent::ProjectileImpact(hit) if hit.kind == crate::ProjectileKind::ParcelPost && hit.stopped && hit.outcome == crate::AttackOutcome::Blocked)));
    }

    #[test]
    fn failed_deployment_at_release_preserves_mana_and_cooldown() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Pip, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        assert!(game.apply_command(MatchCommand::RankUp {
            ability: AbilityId::PipFoldaway
        }));
        let mana_before = game.hero.mana;
        let aim = Vec3::new(0.0, 0.0, 6.0);
        assert!(game.apply_command(MatchCommand::AimAt {
            point: aim.to_array()
        }));
        assert!(game.apply_command(MatchCommand::Cast {
            ability: AbilityId::PipFoldaway
        }));
        // Invalidate the ground target mid-windup so release_cast cannot deploy.
        game.hero.ability_action.as_mut().unwrap().ground = None;
        game.time = 0.6;
        game.advance_cast_for(game.hero.instance, 0.6);
        assert_eq!(game.hero.mana, mana_before);
        let slot = game.hero.ability_index(AbilityId::PipFoldaway).unwrap();
        assert_eq!(game.hero.ability_states[slot].cooldown, 0.0);
        assert!(game.hero.ability_action.is_none());
        assert!(
            game.events
                .iter()
                .any(|event| matches!(event, SimEvent::InvalidPlacement(AbilityId::PipFoldaway)))
        );
        assert!(
            !game
                .events
                .iter()
                .any(|event| matches!(event, SimEvent::AbilityReleased(AbilityId::PipFoldaway)))
        );
    }
}

#[derive(Clone, Debug)]
pub(crate) struct AbilityAction {
    pub id: AbilityId,
    pub direction: Vec3,
    dash_direction: Option<Vec3>,
    point: Option<Vec3>,
    pub ground: Option<PlacementPreview>,
    pub clock: crate::commands::WindupClock,
    started_at: f32,
    pub ready_at: f32,
    pub queued: Option<QueuedCast>,
}

impl crate::commands::ActionWindup for AbilityAction {
    fn update_aim(&mut self, direction: Vec3, point: Option<Vec3>) {
        if self.queued.is_some() {
            self.direction = direction;
            self.point = point;
        }
    }

    fn clock(&self) -> &crate::commands::WindupClock {
        &self.clock
    }
    fn clock_mut(&mut self) -> &mut crate::commands::WindupClock {
        &mut self.clock
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CastView {
    pub ability: AbilityId,
    pub direction: Vec3,
    pub windup: bool,
    pub pose: f32,
    pub ground: Option<PlacementPreview>,
}

impl MatchState {
    pub fn orb_preview_path(&self, ground: Vec3) -> impl Iterator<Item = Vec3> + use<> {
        Self::orb_preview_path_from(self.hero.position, ground)
    }

    pub fn orb_preview_path_from(origin: Vec3, ground: Vec3) -> impl Iterator<Item = Vec3> {
        OrbArc::new(origin, ground).markers()
    }

    pub fn preview_placement(&self, ability: AbilityId, aim: Vec3) -> Option<PlacementPreview> {
        self.preview_placement_for(self.hero.instance, ability, aim)
    }

    pub fn preview_placement_for(
        &self,
        id: HeroInstanceId,
        ability: AbilityId,
        aim: Vec3,
    ) -> Option<PlacementPreview> {
        if !ability.uses_ground_target() {
            return None;
        }
        if ability == AbilityId::PipGrandOpening
            && self
                .delivery_zones()
                .iter()
                .any(|zone| zone.owner == id && zone.gust_available())
        {
            // The recast is directional; do not draw a misleading placement marker.
            return None;
        }
        let hero = self.hero_instance(id)?;
        let (definition, state) = hero
            .abilities()
            .find(|(definition, _)| definition.id == ability)?;
        let rank = state
            .rank
            .checked_sub(1)
            .and_then(|index| definition.ranks.get(index));
        let recall =
            ability == AbilityId::PipFoldaway && self.aimed_folding_screen(id, aim).is_some();
        let (center, reachable) = self.placement_contact(hero.position, ability, aim)?;
        let power = rank.map_or(1.0, |rank| rank.power);
        let radius = Self::placement_radius(ability, power);
        Some(PlacementPreview {
            center,
            radius,
            ready: (recall
                || reachable
                    && (ability != AbilityId::PipFoldaway
                        || self.can_deploy_folding_screen(id, center)))
                && rank.is_some()
                && hero.is_alive()
                && !hero.cc_mask().blocks_casts()
                && hero.ability_action.is_none()
                && hero.pending_attack.is_none()
                && (recall || (hero.mana >= definition.mana && state.cooldown <= 0.0)),
        })
    }

    fn placement_radius(ability: AbilityId, power: f32) -> f32 {
        match ability {
            AbilityId::IoneGroundSlow => ZoneKind::GroundSlow.radius(power),
            AbilityId::IoneStormZone => ZoneKind::Storm.radius(power),
            AbilityId::VesperDampeningSquall => ZoneKind::DampeningSquall.radius(power),
            AbilityId::VesperEyeOfTheBell => crate::SANCTUARY_RADIUS,
            _ => 0.42,
        }
    }

    pub fn cast_view(&self, seconds_before_tick: f32) -> Option<CastView> {
        self.cast_view_for(self.hero.instance, seconds_before_tick)
    }

    pub fn cast_view_for(&self, id: HeroInstanceId, seconds_before_tick: f32) -> Option<CastView> {
        let hero = self.hero_instance(id)?;
        if let Some(cast) = hero.replica_cast {
            return Some(cast);
        }
        let action = hero.ability_action.as_ref()?;
        let index = hero.ability_index(action.id)?;
        let definition = &hero.definition.abilities[index];
        let now = self.time - seconds_before_tick.max(0.0);
        let windup = !action.released(-seconds_before_tick.max(0.0));
        let pose = if windup {
            action.progress(-seconds_before_tick.max(0.0))
        } else {
            (action.ready_at - now) / definition.recovery
        };
        Some(CastView {
            ability: action.id,
            direction: action.direction,
            windup,
            pose: pose.clamp(0.0, 1.0),
            ground: action.ground,
        })
    }

    fn placement_contact(
        &self,
        origin: Vec3,
        ability: AbilityId,
        aim: Vec3,
    ) -> Option<(Vec3, bool)> {
        let bridge = self.shortcut_active();
        let center = self.map.ground_point(aim, bridge)?;
        let in_range = center.distance_squared(origin) <= 16.5 * 16.5;
        let clear = in_range
            && if ability == AbilityId::IoneArcingOrb {
                OrbArc::new(origin, center).terrain_clear(&self.map, bridge)
            } else {
                self.map
                    .sphere_cast_in_match(
                        origin.to_array(),
                        (center + Vec3::Y * 0.2).to_array(),
                        0.05,
                        bridge,
                    )
                    .is_none()
            };
        Some((center, clear))
    }

    pub fn cast(&mut self, ability: AbilityId) -> bool {
        self.cast_for(self.hero.instance, ability)
    }

    pub(crate) fn cast_for(&mut self, id: HeroInstanceId, ability: AbilityId) -> bool {
        let Some(hero) = self.hero_instance(id) else {
            return false;
        };
        let Some(index) = hero.ability_index(ability) else {
            return false;
        };
        let cast_blocked = hero.cc_mask().blocks_casts();
        let busy = self.outcome != MatchOutcome::InProgress
            || !hero.is_alive()
            || hero.ability_action.is_some()
            || hero.pending_attack.is_some()
            || (ability == AbilityId::PipExpressRoute && self.is_express_dashing(id));
        self.events.push(SimEvent::AbilityAttempt(ability));
        if busy {
            return false;
        }
        if cast_blocked {
            self.events.push(SimEvent::AbilityRejected {
                ability,
                reason: AbilityRejection::CrowdControlled,
            });
            return false;
        }
        let hero = self.hero_instance(id).expect("active caster");
        let definition = &hero.definition.abilities[index];
        let state = &hero.ability_states[index];
        let aim = hero
            .aim_position
            .unwrap_or(hero.position + hero.aim_direction * 12.0);
        let recall_screen = (ability == AbilityId::PipFoldaway)
            .then(|| self.aimed_folding_screen(id, aim))
            .flatten();
        let delivery_gust = ability == AbilityId::PipGrandOpening
            && self
                .delivery_zones()
                .iter()
                .any(|zone| zone.owner == id && zone.gust_available());
        let Some(&rank) = state
            .rank
            .checked_sub(1)
            .and_then(|rank| definition.ranks.get(rank))
        else {
            self.events.push(SimEvent::AbilityLocked(ability));
            return false;
        };
        if state.cooldown > 0.0 && recall_screen.is_none() && !delivery_gust {
            self.events.push(SimEvent::AbilityRejected {
                ability,
                reason: AbilityRejection::Cooldown,
            });
            return false;
        }
        if hero.mana < definition.mana && recall_screen.is_none() && !delivery_gust {
            self.events.push(SimEvent::NotEnoughMana);
            self.events.push(SimEvent::AbilityRejected {
                ability,
                reason: AbilityRejection::Mana,
            });
            return false;
        }
        let ground = if ability.uses_ground_target() && recall_screen.is_none() && !delivery_gust {
            let Some((point, true)) = self.placement_contact(hero.position, ability, aim) else {
                self.events.push(SimEvent::InvalidPlacement(ability));
                return false;
            };
            Some(PlacementPreview {
                center: point,
                radius: Self::placement_radius(ability, rank.power),
                ready: ability != AbilityId::PipFoldaway
                    || self.can_deploy_folding_screen(id, point),
            })
        } else {
            None
        };
        let direction = hero.aim_direction;
        let windup = if recall_screen.is_some() || delivery_gust {
            0.2
        } else {
            definition.windup
        };
        let release_at = self.time + windup;
        let action = AbilityAction {
            id: ability,
            direction,
            dash_direction: (ability == AbilityId::PipExpressRoute)
                .then(|| hero.movement_intent.try_normalize())
                .flatten(),
            point: hero.aim_position,
            ground,
            clock: crate::commands::WindupClock::new(windup),
            started_at: self.time,
            ready_at: release_at + definition.recovery,
            queued: Some(QueuedCast {
                index,
                rank,
                recall_screen,
                delivery_gust,
            }),
        };
        let caster = self.hero_instance_mut(id).expect("active caster");
        if let Some(kind) = caster.interrupt_channel(ChannelInterrupt::AttackOrCast) {
            self.events.push(SimEvent::ChannelInterrupted {
                hero: id,
                kind,
                reason: ChannelInterrupt::AttackOrCast,
            });
        }
        self.hero_instance_mut(id)
            .expect("active caster")
            .ability_action = Some(action);
        self.events.push(SimEvent::AbilityStarted(ability));
        self.events.push(SimEvent::CastStarted {
            caster: id,
            ability,
        });
        true
    }

    pub(crate) fn advance_cast_for(&mut self, id: HeroInstanceId, dt: f32) {
        let hero = self.hero_instance_mut(id).expect("active caster");
        let Some(mut action) = hero.ability_action.take() else {
            return;
        };
        let ability = action.id;
        if !hero.is_alive() || (action.queued.is_some() && hero.cc_mask().blocks_casts()) {
            if action.queued.is_some() {
                self.events.push(SimEvent::AbilityCanceled(ability));
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: false,
                });
            }
            return;
        }
        let position = hero.position;
        if action.queued.is_some()
            && let Some(placement) = &mut action.ground
        {
            let target = action.point.unwrap_or(position + action.direction * 12.0);
            if let Some((center, clear)) = self.placement_contact(position, ability, target) {
                placement.center = center;
                placement.ready = clear
                    && (ability != AbilityId::PipFoldaway
                        || self.can_deploy_folding_screen(id, center));
            } else {
                placement.ready = false;
            }
        }
        if !action.advance(dt) {
            self.hero_instance_mut(id)
                .expect("active caster")
                .ability_action = Some(action);
            return;
        }
        if let Some(cast) = action.queued.take() {
            if cast.delivery_gust {
                let success = self.release_delivery_gust(id, action.direction);
                if success {
                    let now = self.time;
                    let recovery = self
                        .hero_instance(id)
                        .expect("active caster")
                        .definition
                        .abilities[cast.index]
                        .recovery;
                    action.ready_at = now + recovery;
                    self.events.push(SimEvent::AbilityReleased(ability));
                    self.events.push(SimEvent::AbilityCost {
                        ability,
                        mana: 0.0,
                        windup_s: self.time - action.started_at,
                    });
                } else {
                    self.events.push(SimEvent::AbilityCanceled(ability));
                }
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: success,
                });
                if success && self.time < action.ready_at {
                    self.hero_instance_mut(id)
                        .expect("active caster")
                        .ability_action = Some(action);
                }
                return;
            }
            if let Some(screen) = cast.recall_screen {
                let aim = action.point.unwrap_or(position + action.direction * 12.0);
                let success = self.aimed_folding_screen(id, aim) == Some(screen)
                    && self.recall_folding_screen(id) == crate::ScreenRecall::Folded;
                if success {
                    let now = self.time;
                    let hero = self.hero_instance_mut(id).expect("active caster");
                    hero.ability_states[cast.index].cooldown *= 0.7;
                    action.ready_at = now + hero.definition.abilities[cast.index].recovery;
                    self.events.push(SimEvent::AbilityReleased(ability));
                    self.events.push(SimEvent::AbilityCost {
                        ability,
                        mana: 0.0,
                        windup_s: self.time - action.started_at,
                    });
                } else {
                    self.events.push(SimEvent::AbilityCanceled(ability));
                }
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: success,
                });
                if success && self.time < action.ready_at {
                    self.hero_instance_mut(id)
                        .expect("active caster")
                        .ability_action = Some(action);
                }
                return;
            }
            let hero = self.hero_instance(id).expect("active caster");
            let definition = &hero.definition.abilities[cast.index];
            if hero.mana < definition.mana {
                self.events.push(SimEvent::NotEnoughMana);
                self.events.push(SimEvent::AbilityRejected {
                    ability,
                    reason: AbilityRejection::Mana,
                });
                self.events.push(SimEvent::AbilityCanceled(ability));
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: false,
                });
                return;
            }
            if action.ground.is_some_and(|placement| !placement.ready) {
                self.events.push(SimEvent::InvalidPlacement(ability));
                self.events.push(SimEvent::AbilityCanceled(ability));
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: false,
                });
                return;
            }
            let forward = action
                .dash_direction
                .unwrap_or(action.direction)
                .with_y(0.0)
                .try_normalize()
                .unwrap_or(hero.facing);
            if ability == AbilityId::PipExpressRoute && !self.can_start_express_dash(id, forward) {
                self.events.push(SimEvent::AbilityCanceled(ability));
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: false,
                });
                return;
            }
            action.ready_at = self.time + definition.recovery;
            if !self.release_cast(id, &action, cast) {
                return;
            }
        }
        if self.time < action.ready_at {
            self.hero_instance_mut(id)
                .expect("active caster")
                .ability_action = Some(action);
        }
    }

    fn cancel_release(&mut self, id: HeroInstanceId, ability: AbilityId, invalid_placement: bool) {
        if invalid_placement {
            self.events.push(SimEvent::InvalidPlacement(ability));
        }
        self.events.push(SimEvent::AbilityCanceled(ability));
        self.events.push(SimEvent::CastEnded {
            caster: id,
            ability,
            released: false,
        });
    }

    /// Two-phase ability release: validate and commit fallible placement/dash
    /// effects before spending mana, starting cooldown, or emitting release events.
    fn release_cast(
        &mut self,
        id: HeroInstanceId,
        action: &AbilityAction,
        cast: QueuedCast,
    ) -> bool {
        let ability = action.id;
        let (origin, facing, killer) = {
            let hero = self.hero_instance(id).expect("active caster");
            (hero.position, hero.facing, hero.combatant())
        };
        let direction = action.direction;
        let planar = || direction.with_y(0.0).try_normalize().unwrap_or(facing);

        // Phase 1: pre-commit checks and fallible world effects.
        let ground_center = match ability {
            AbilityId::PipFoldaway => {
                let Some(placement) = action.ground else {
                    self.cancel_release(id, ability, true);
                    return false;
                };
                if self.deploy_folding_screen(id, placement.center).is_none() {
                    self.cancel_release(id, ability, true);
                    return false;
                }
                Some(placement.center)
            }
            AbilityId::PipGrandOpening => {
                let Some(placement) = action.ground else {
                    self.cancel_release(id, ability, true);
                    return false;
                };
                if !self.plant_delivery_zone(id, placement.center) {
                    self.cancel_release(id, ability, true);
                    return false;
                }
                Some(placement.center)
            }
            AbilityId::KestralTempestMooring => {
                let Some(placement) = action.ground else {
                    self.cancel_release(id, ability, true);
                    return false;
                };
                if !self.plant_tempest_mooring(id, placement.center, cast.rank.power) {
                    self.cancel_release(id, ability, true);
                    return false;
                }
                Some(placement.center)
            }
            AbilityId::VesperEyeOfTheBell => {
                let Some(placement) = action.ground else {
                    self.cancel_release(id, ability, true);
                    return false;
                };
                if !self.plant_sanctuary_zone(id, placement.center, cast.rank.power) {
                    self.cancel_release(id, ability, true);
                    return false;
                }
                Some(placement.center)
            }
            AbilityId::PipExpressRoute => {
                if !self.start_express_dash(id, action.dash_direction.unwrap_or_else(planar)) {
                    self.cancel_release(id, ability, false);
                    return false;
                }
                None
            }
            AbilityId::IoneArcingOrb
            | AbilityId::IoneGroundSlow
            | AbilityId::IoneStormZone
            | AbilityId::VesperDampeningSquall => {
                let Some(placement) = action.ground else {
                    self.cancel_release(id, ability, true);
                    return false;
                };
                Some(placement.center)
            }
            _ => None,
        };

        // Phase 2: commit resource cost, cooldown, and release events.
        let hero = self.hero_instance_mut(id).expect("active caster");
        let stats = hero.effective_stats();
        let mana = hero.definition.abilities[cast.index].mana;
        hero.mana -= mana;
        hero.ability_states[cast.index].cooldown = stats.scaled_cooldown(cast.rank.cooldown);
        let power = cast.rank.power;
        let ap_scale = stats.ability_power_scale;
        self.events.push(SimEvent::AbilityReleased(ability));
        self.events.push(SimEvent::AbilityCost {
            ability,
            mana,
            windup_s: self.time - action.started_at,
        });
        self.events.push(SimEvent::CastEnded {
            caster: id,
            ability,
            released: true,
        });
        match ability {
            AbilityId::PipFoldaway => {}
            AbilityId::PipExpressRoute => {
                self.events.push(SimEvent::Dash);
            }
            AbilityId::PipParcelPost => {
                let direction = Bolt::direction_to(origin, action.point, direction);
                let mut bolt =
                    Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
                bolt.damage = 65.0 * power * ap_scale;
                bolt.ability = Some(ability);
                bolt.speed = 26.0;
                bolt.effect = BoltEffect::Parcel(power * ap_scale);
                self.bolts.push(bolt);
            }
            AbilityId::PipGrandOpening => {
                let hero = self.hero_instance_mut(id).expect("active caster");
                if let Some(index) = hero.ability_index(AbilityId::PipFoldaway) {
                    hero.ability_states[index].cooldown = 0.0;
                }
            }
            AbilityId::KestralBelayLine => {
                self.cast_belay_line(id, planar(), power);
            }
            AbilityId::KestralCrossCut => {
                self.cast_cross_cut(id, planar(), power);
            }
            AbilityId::KestralLeewardVault => {
                self.cast_leeward_vault(id, planar());
                self.events.push(SimEvent::Dash);
            }
            AbilityId::KestralTempestMooring => {}
            AbilityId::BrannShoulderCharge | AbilityId::SableSidestep => {
                let forward = planar();
                let direction = if ability == AbilityId::SableSidestep {
                    forward.cross(Vec3::Y)
                } else {
                    forward
                };
                let terrain = self.map.clone();
                let map = &*terrain;
                let start = origin;
                let interaction = if ability == AbilityId::SableSidestep {
                    crate::physics::locomotion::BodyInteraction::PassThrough
                } else {
                    crate::physics::locomotion::BodyInteraction::Block
                };
                let end = self.hero_motion(
                    self.hero_instance(id).expect("active caster"),
                    direction * 3.0 * power,
                    false,
                    interaction,
                );
                self.hero_instance_mut(id).expect("active caster").position = end;
                if ability == AbilityId::BrannShoulderCharge {
                    self.strike_hostile_units(killer, ability, 45.0 * power * ap_scale, |target| {
                        brann::charge_hits(map, start, end + direction * 0.02, target)
                    });
                }
                self.events.push(SimEvent::Dash);
                self.events.push(SimEvent::AbilityDash {
                    ability,
                    distance: start.distance(end),
                });
            }
            AbilityId::BrannAnchorSweep => {
                let terrain = self.map.clone();
                let map = &*terrain;
                let aim = planar();
                self.strike_hostile_units(killer, ability, 76.0 * power * ap_scale, |target| {
                    brann::sweep_hits(map, origin, aim, target)
                });
            }
            AbilityId::BrannShockwave => {
                let mut wave = Shockwave::new(origin, power, killer);
                wave.set_damage_scale(ap_scale);
                self.shockwaves.push(wave);
                self.events.push(SimEvent::ShockwaveReleased);
            }
            AbilityId::BrannGuardStance | AbilityId::IoneShield => {
                let hero = self.hero_instance_mut(id).expect("active caster");
                let amount = stats.max_health * 0.18 * power * ap_scale;
                hero.statuses.push(StatusEffect::Shield {
                    amount,
                    remaining: 2.5,
                });
                self.events.push(SimEvent::ShieldApplied);
                self.events
                    .push(SimEvent::AbilityShield { ability, amount });
            }
            AbilityId::SablePiercingShot => {
                let direction = Bolt::direction_to(origin, action.point, direction);
                let mut bolt =
                    Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
                bolt.damage *= 1.65 * power * ap_scale;
                bolt.ability = Some(ability);
                bolt.speed = 38.0;
                bolt.effect = BoltEffect::Pierce {
                    hit_heroes: Vec::new(),
                    hit_minions: Vec::new(),
                };
                self.bolts.push(bolt);
            }
            AbilityId::SableSnaringLine => {
                let direction = Bolt::direction_to(origin, action.point, direction);
                let mut bolt =
                    Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
                bolt.damage *= 0.7 * power * ap_scale;
                bolt.ability = Some(ability);
                bolt.effect = BoltEffect::Snare {
                    slow_duration: 2.0 * power,
                    root_duration: (power >= 1.5).then_some(0.85),
                };
                self.bolts.push(bolt);
            }
            AbilityId::SableVolley => {
                let direction = Bolt::direction_to(origin, action.point, direction);
                for angle in [-0.24_f32, -0.12, 0.0, 0.12, 0.24] {
                    let direction = glam::Quat::from_rotation_y(angle) * direction;
                    let mut bolt =
                        Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
                    bolt.damage *= 0.85 * power * ap_scale;
                    bolt.ability = Some(ability);
                    self.bolts.push(bolt);
                }
            }
            AbilityId::IoneArcingOrb => {
                let center = ground_center.expect("validated ground target");
                let arc = OrbArc::new(origin, center);
                let mut bolt =
                    Bolt::arcing_orb(self.hero_instance(id).expect("active caster"), arc, power);
                bolt.damage *= ap_scale;
                bolt.ability = Some(ability);
                self.bolts.push(bolt);
            }
            AbilityId::IoneGroundSlow | AbilityId::IoneStormZone => {
                let center = ground_center.expect("validated ground target");
                let kind = if ability == AbilityId::IoneStormZone {
                    ZoneKind::Storm
                } else {
                    ZoneKind::GroundSlow
                };
                let mut zone = PlacedZone::new(kind, center, power, killer);
                zone.damage *= ap_scale;
                self.zones.push(zone);
                self.events.push(SimEvent::ZoneCreated);
            }
            AbilityId::VesperTollingBolt => {
                self.cast_tolling_bolt(id, origin, action.point, direction, power, ap_scale);
            }
            AbilityId::VesperDampeningSquall => {
                let center = ground_center.expect("validated ground target");
                let zone = PlacedZone::new(ZoneKind::DampeningSquall, center, power, killer);
                self.zones.push(zone);
                self.events.push(SimEvent::ZoneCreated);
            }
            AbilityId::VesperGaleRepulse => {
                self.cast_gale_repulse(id, power, ap_scale);
            }
            AbilityId::VesperEyeOfTheBell => {}
        }
        if matches!(
            ability,
            AbilityId::SablePiercingShot
                | AbilityId::SableSidestep
                | AbilityId::SableSnaringLine
                | AbilityId::SableVolley
        ) {
            self.arm_sable_twin_shot(id);
        }
        if matches!(
            ability,
            AbilityId::VesperTollingBolt
                | AbilityId::VesperDampeningSquall
                | AbilityId::VesperGaleRepulse
                | AbilityId::VesperEyeOfTheBell
        ) {
            self.on_vesper_ability_cast(id);
        }
        true
    }
}
