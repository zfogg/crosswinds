//! Pip's server-authoritative basic-attack charge.

#[derive(Clone, Debug, Default)]
pub(crate) struct DeliveryStreak {
    confirmed_hits: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryTransition {
    Ready,
    Fired,
    Hit,
    Ricochet,
    Reset,
}

impl DeliveryStreak {
    pub fn ready(&self) -> bool {
        self.confirmed_hits >= 2
    }

    /// The charge is held across idle ticks and consumed when the next shot fires.
    pub fn take_priority(&mut self) -> bool {
        if !self.ready() {
            return false;
        }
        self.confirmed_hits = 0;
        true
    }

    /// Return true only on the transition to a newly ready priority shot.
    pub fn hit_enemy_hero(&mut self) -> bool {
        let was_ready = self.ready();
        self.confirmed_hits = self.confirmed_hits.saturating_add(1).min(2);
        !was_ready && self.ready()
    }

    pub fn reset(&mut self) -> bool {
        let had_progress = self.confirmed_hits != 0;
        self.confirmed_hits = 0;
        had_progress
    }

    pub fn set_replica_ready(&mut self, ready: bool) {
        self.confirmed_hits = if ready { 2 } else { 0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CombatBody, DeliveryTransition, HeroId, MatchState, SimEvent, SkillId, SkillType,
        StatusEffect, Team, test_arena,
    };
    use glam::Vec3;

    fn match_with_pip() -> MatchState {
        let mut game = MatchState::on_map(HeroId::Pip, test_arena());
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 8.0);
        game.enemy.previous_position = game.enemy.position;
        game
    }

    fn shoot(game: &mut MatchState, direction: Vec3) {
        game.release_attack(game.hero.instance, direction);
        game.advance_bolts(0.6);
    }

    #[test]
    fn two_hits_charge_one_shot_and_idle_does_not_consume_it() {
        let mut streak = DeliveryStreak::default();
        assert!(!streak.hit_enemy_hero());
        assert!(!streak.ready());
        assert!(streak.hit_enemy_hero());
        assert!(streak.ready());
        assert!(!streak.hit_enemy_hero());
        assert!(streak.take_priority());
        assert!(!streak.take_priority());
        assert!(!streak.ready());
    }

    #[test]
    fn interrupted_streak_does_not_charge() {
        let mut streak = DeliveryStreak::default();
        streak.hit_enemy_hero();
        streak.reset();
        assert!(!streak.hit_enemy_hero());
        assert!(!streak.take_priority());
    }

    #[test]
    fn pip_charges_on_two_hero_hits_and_priority_hit_reveals() {
        let mut game = match_with_pip();
        shoot(&mut game, Vec3::Z);
        assert!(
            !game
                .hero
                .skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive)
        );
        shoot(&mut game, Vec3::Z);
        assert!(
            game.hero
                .skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive)
        );
        assert!(game.events.iter().any(|event| matches!(
            event,
            SimEvent::PriorityParcel {
                transition: DeliveryTransition::Ready,
                ..
            }
        )));
        game.time += 10.0;
        assert!(
            game.hero
                .skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive)
        );
        let health = game.enemy.health;
        shoot(&mut game, Vec3::Z);
        assert!(
            !game
                .hero
                .skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive)
        );
        assert!(
            (health - game.enemy.health - game.hero.definition.attack_damage * 1.5).abs() < 0.01
        );
        assert!(game.enemy.statuses.iter().any(|status| matches!(status, StatusEffect::Revealed { to: Team::Tide, remaining } if *remaining > 0.0)));
        game.hero.position = Vec3::new(-20.0, 1.0, -9.0);
        assert!(game.can_scout_hero(Team::Tide, &game.enemy));
        game.enemy.tick_vitals(2.1, Vec3::splat(1000.0));
        assert!(!game.can_scout_hero(Team::Tide, &game.enemy));
    }

    #[test]
    fn hitting_something_other_than_a_hero_breaks_the_streak() {
        let mut game = match_with_pip();
        shoot(&mut game, Vec3::Z);
        shoot(&mut game, Vec3::X);
        assert!(game.events.iter().any(|event| matches!(
            event,
            SimEvent::PriorityParcel {
                transition: DeliveryTransition::Reset,
                ..
            }
        )));
        shoot(&mut game, Vec3::Z);
        assert!(
            !game
                .hero
                .skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive)
        );
    }

    #[test]
    fn priority_parcel_ricochets_off_own_screen_and_reveals_on_hit() {
        let mut game = match_with_pip();
        let owner = game.hero.instance;
        game.hero.pip_streak_mut().unwrap().hit_enemy_hero();
        game.hero.pip_streak_mut().unwrap().hit_enemy_hero();
        let screen = game
            .deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 4.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        let before = game.enemy.health;
        game.release_attack(owner, Vec3::Z);
        game.advance_bolts(0.2);
        assert_eq!(game.bolts.len(), 1);
        assert!(game.bolts[0].position.z > 4.0);
        assert!(game.events.iter().any(|event| matches!(
            event,
            SimEvent::PriorityParcel {
                transition: DeliveryTransition::Ricochet,
                ..
            }
        )));
        game.advance_bolts(0.2);
        assert!(game.enemy.health < before);
        assert!(
            game.enemy
                .statuses
                .iter()
                .any(|status| matches!(status, StatusEffect::Revealed { to: Team::Tide, .. }))
        );
        assert!(
            game.pushable_walls()
                .iter()
                .any(|wall| wall.id() == screen && wall.folding_screen().unwrap().health > 0.0)
        );
    }

    #[test]
    fn priority_parcel_does_not_ricochet_through_other_cover() {
        let mut game = match_with_pip();
        let owner = game.hero.instance;
        game.hero.pip_streak_mut().unwrap().hit_enemy_hero();
        game.hero.pip_streak_mut().unwrap().hit_enemy_hero();
        game.deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 4.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        game.add_pushable_wall(
            crate::TerrainBox {
                center: [0.0, 1.0, 6.0],
                size: [2.0, 2.0, 0.4],
            },
            0.3,
        )
        .unwrap();
        let before = game.enemy.health;
        game.release_attack(owner, Vec3::Z);
        game.advance_bolts(0.2);
        assert!(game.bolts.is_empty());
        assert_eq!(game.enemy.health, before);
        assert!(!game.events.iter().any(|event| matches!(
            event,
            SimEvent::PriorityParcel {
                transition: DeliveryTransition::Ricochet,
                ..
            }
        )));
        assert!(game.enemy.is_alive());
    }
}
