use glam::Vec3;

use crate::navigation::Navigator;
use crate::{AnchorState, HeroState, Minion, Team, Terrain};

#[derive(Default, Debug)]
pub(crate) struct Bot {
    retreating: bool,
    next_decision: f32,
    navigation: Navigator,
}

pub(crate) enum Order {
    Move(Vec3),
    Shoot(Vec3),
    Wait,
}

impl Bot {
    pub(crate) fn planned_points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.navigation.planned_points()
    }

    pub(crate) fn is_retreating(&self) -> bool {
        self.retreating
    }

    pub(crate) fn decide(
        &mut self,
        time: f32,
        map: &Terrain,
        anchor: AnchorState,
        bot: &HeroState,
        player: &HeroState,
        minions: &[Minion],
    ) -> Order {
        if bot.health <= 0.0 || time < 4.0 {
            return Order::Wait;
        }
        let health = bot.health / bot.definition.health;
        if health <= 0.3 {
            self.retreating = true;
        } else if health >= 0.7 {
            self.retreating = false;
        }
        let home = map.core_position(bot.team) + Vec3::Y;
        if self.retreating {
            return Order::Move(
                self.navigation
                    .heading(map, bot.position, home, anchor.is_open()),
            );
        }
        let shrine = Vec3::from_array(map.anchor().position) + Vec3::Y;
        let contest = matches!(
            anchor,
            AnchorState::Capturing {
                team: Team::Tide,
                ..
            }
        );
        let player_distance = bot.position.distance(player.position);
        if contest && bot.position.distance(shrine) > map.anchor().radius * 0.8 {
            return Order::Move(self.navigation.heading(
                map,
                bot.position,
                shrine,
                anchor.is_open(),
            ));
        }

        let visible = |point: Vec3| {
            map.sphere_cast(bot.position.to_array(), point.to_array(), 0.12)
                .is_none()
        };
        let farm = minions
            .iter()
            .filter(|unit| unit.team != bot.team && unit.health > 0.0)
            .min_by(|a, b| {
                bot.position
                    .distance_squared(a.position)
                    .total_cmp(&bot.position.distance_squared(b.position))
            });
        let target = (player.health > 0.0 && player_distance <= 9.0 && visible(player.position))
            .then_some(player.position)
            .or_else(|| {
                farm.filter(|unit| {
                    !matches!(anchor, AnchorState::Ready | AnchorState::Capturing { .. })
                        && bot.position.distance(unit.position) <= 13.0
                        && visible(unit.position)
                })
                .map(|unit| unit.position)
            });
        if let Some(point) = target {
            if time >= self.next_decision && bot.attack_cooldown <= 0.0 {
                self.next_decision = time + 1.25;
                return Order::Shoot(point - bot.position);
            }
            return Order::Wait;
        }
        let destination = if matches!(anchor, AnchorState::Ready | AnchorState::Capturing { .. }) {
            shrine
        } else {
            farm.map_or(shrine, |unit| {
                unit.position + Vec3::Y * (1.0 - crate::MINION_RADIUS)
            })
        };
        Order::Move(
            self.navigation
                .heading(map, bot.position, destination, anchor.is_open()),
        )
    }
}
