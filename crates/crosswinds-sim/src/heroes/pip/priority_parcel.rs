//! Pip's passive: Priority Parcel (basic-attack streak and screen-ricochet targeting).

use glam::Vec3;

use crate::{PROJECTILE_RADIUS, PassiveMeta, TerrainBox};

const SEARCH_RADIUS: f32 = 8.0;

pub const PASSIVE: PassiveMeta = PassiveMeta {
    name: "Priority Parcel",
    description: "Every route leaves a stamp: after 2 hero hits, your next shot ricochets off your screen and briefly reveals the target.",
    icon_slug: "pip-passive",
};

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

/// Start just beyond the contacted face, keeping the impact's lateral position.
pub(crate) fn screen_exit(hit: Vec3, normal: Vec3, bounds: &TerrainBox) -> Option<(Vec3, Vec3)> {
    if !hit.is_finite() || !normal.is_finite() {
        return None;
    }
    let normal = normal.with_y(0.0).try_normalize()?;
    let (through, thickness) = if normal.x.abs() > normal.z.abs() {
        (Vec3::new(-normal.x.signum(), 0.0, 0.0), bounds.size[0])
    } else {
        (Vec3::new(0.0, 0.0, -normal.z.signum()), bounds.size[2])
    };
    if !thickness.is_finite() || thickness <= 0.0 {
        return None;
    }
    Some((
        hit + through * (thickness + PROJECTILE_RADIUS * 2.0 + 0.02),
        through,
    ))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Candidate {
    pub key: u32,
    pub hero: bool,
    pub position: Vec3,
}

/// Select a visible target on the far side without bypassing intervening cover.
/// Heroes are preferred, then aim alignment, distance, and stable ID break ties.
pub(crate) fn target(
    exit: Vec3,
    screen_center: Vec3,
    through_screen: Vec3,
    aim: Vec3,
    candidates: impl IntoIterator<Item = Candidate>,
    mut visible: impl FnMut(&Candidate) -> bool,
    mut clear: impl FnMut(Vec3, Vec3) -> bool,
) -> Option<Candidate> {
    let through = through_screen.with_y(0.0).try_normalize()?;
    let aim = aim.with_y(0.0).try_normalize()?;
    if !exit.is_finite() || !screen_center.is_finite() {
        return None;
    }
    candidates
        .into_iter()
        .filter_map(|candidate| {
            if !candidate.position.is_finite()
                || (candidate.position.y - exit.y).abs() > 2.5
                || (candidate.position - screen_center).dot(through) <= 0.1
            {
                return None;
            }
            let offset = (candidate.position - exit).with_y(0.0);
            let distance = offset.length();
            if !(0.05..=SEARCH_RADIUS).contains(&distance)
                || !visible(&candidate)
                || !clear(exit, candidate.position)
            {
                return None;
            }
            Some((candidate, aim.dot(offset / distance), distance))
        })
        .min_by(|(a, a_aim, a_distance), (b, b_aim, b_distance)| {
            b.hero
                .cmp(&a.hero)
                .then_with(|| b_aim.total_cmp(a_aim))
                .then_with(|| a_distance.total_cmp(b_distance))
                .then_with(|| a.key.cmp(&b.key))
        })
        .map(|(candidate, _, _)| candidate)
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
    fn picks_a_visible_hero_on_the_far_side_aligned_with_aim() {
        let candidates = [
            Candidate {
                key: 1,
                hero: false,
                position: Vec3::new(0.0, 1.0, 3.0),
            },
            Candidate {
                key: 2,
                hero: true,
                position: Vec3::new(2.0, 1.0, 4.0),
            },
            Candidate {
                key: 3,
                hero: true,
                position: Vec3::new(0.0, 1.0, 5.0),
            },
            Candidate {
                key: 4,
                hero: true,
                position: Vec3::new(0.0, 1.0, -2.0),
            },
        ];
        let chosen = target(
            Vec3::new(0.0, 1.0, 1.0),
            Vec3::ZERO,
            Vec3::Z,
            Vec3::Z,
            candidates,
            |_| true,
            |_, _| true,
        )
        .unwrap();
        assert_eq!(chosen.key, 3);
    }

    #[test]
    fn does_not_target_hidden_occluded_or_distant_bodies() {
        let candidates = [
            Candidate {
                key: 1,
                hero: true,
                position: Vec3::new(0.0, 1.0, 3.0),
            },
            Candidate {
                key: 2,
                hero: true,
                position: Vec3::new(1.0, 1.0, 4.0),
            },
            Candidate {
                key: 3,
                hero: true,
                position: Vec3::new(0.0, 1.0, 20.0),
            },
        ];
        assert!(
            target(
                Vec3::new(0.0, 1.0, 1.0),
                Vec3::ZERO,
                Vec3::Z,
                Vec3::Z,
                candidates,
                |c| c.key != 1,
                |_, to| to.x == 0.0
            )
            .is_none()
        );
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
