use glam::Vec3;

use crate::{
    AnchorState, HeroState, Minion, Team, Terrain,
    navigation::Navigator,
    projectiles::{BASIC_BOLT_SPEED, BOLT_RADIUS},
};

const MAX_TRACKED_SPEED: f32 = 10.0;

#[derive(Default, Debug)]
pub(crate) struct Bot {
    retreating: bool,
    next_decision: f32,
    player_sample: Option<(f32, Vec3)>,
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

    pub(crate) fn decide(
        &mut self,
        time: f32,
        map: &Terrain,
        anchor: AnchorState,
        bot: &HeroState,
        player: &HeroState,
        minions: &[Minion],
    ) -> Order {
        let previous = self.player_sample.replace((time, player.position));
        let dt = previous.map_or(0.0, |(at, _)| time - at);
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

        let bridge =
            anchor.is_open() || map.on_bridge(bot.position) || map.on_bridge(player.position);
        let visible = |point: Vec3| {
            map.sphere_cast_in_match(
                bot.position.to_array(),
                point.to_array(),
                BOLT_RADIUS,
                bridge,
            )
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
            .then(|| {
                let delta = previous.map_or(Vec3::ZERO, |(_, last)| player.position - last);
                (player.position, tracked_velocity(delta, dt))
            })
            .or_else(|| {
                farm.filter(|unit| {
                    !matches!(anchor, AnchorState::Ready | AnchorState::Capturing { .. })
                        && bot.position.distance(unit.position) <= 13.0
                        && visible(unit.position)
                })
                .map(|unit| {
                    let delta = unit.position - unit.previous_position();
                    (unit.position, tracked_velocity(delta, dt))
                })
            });
        if let Some((point, velocity)) = target {
            if time >= self.next_decision && bot.attack_cooldown <= 0.0 {
                self.next_decision = time + 1.25;
                let lead = intercept(
                    bot.position,
                    point,
                    velocity,
                    (bot.definition.attack_windup - dt).max(0.0),
                );
                let aim = if lead.distance_squared(bot.position)
                    <= bot.definition.attack_range.powi(2)
                    && visible(lead)
                {
                    lead
                } else {
                    point
                };
                return Order::Shoot(aim - bot.position);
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

fn tracked_velocity(displacement: Vec3, dt: f32) -> Vec3 {
    if dt <= 0.0 || displacement.length_squared() > (MAX_TRACKED_SPEED * dt).powi(2) {
        // Dashes and respawns are discontinuities, not movement to extrapolate.
        Vec3::ZERO
    } else {
        displacement / dt
    }
}

fn intercept(origin: Vec3, target: Vec3, velocity: Vec3, windup: f32) -> Vec3 {
    let offset_at_release = target + velocity * windup - origin;
    // At interception the distance to the target equals bolt speed times flight time.
    let speed_difference = BASIC_BOLT_SPEED.powi(2) - velocity.length_squared();
    let motion = offset_at_release.dot(velocity);
    let flight = (motion
        + (motion.powi(2) + speed_difference * offset_at_release.length_squared()).sqrt())
        / speed_difference;
    target + velocity * (windup + flight)
}
