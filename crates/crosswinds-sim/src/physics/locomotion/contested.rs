//! Collision-checked group movement when a delivery-zone push meets opposition.

use super::*;
use crate::{MovableInteraction, MovablePressure, contested_push_ratio};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContestedPushTransition {
    Started,
    Blocked,
    Resumed,
    Ended,
    Cancelled,
}

#[derive(Clone, Copy)]
struct PressingBody {
    target: PushTarget,
    footprint: CollisionFootprint,
    pressure: MovablePressure,
}

fn participant<T: MovableInteraction>(
    body: &T,
    target: PushTarget,
    wall: &PushableWall,
) -> Option<PressingBody> {
    let pressure = body.movable_pressure()?;
    if pressure.wall_id != wall.id() {
        return None;
    }
    let crate::PhysicalShape::Grounded(footprint) = body.physical_shape()? else {
        return None;
    };
    // A stale attempt from a body that has moved away must not contribute force.
    let heading = pressure.direction.with_y(0.0).try_normalize()?;
    footprint.sweep(heading * 0.12, wall.collision_footprint()?)?;
    Some(PressingBody {
        target,
        footprint,
        pressure,
    })
}

impl MatchState {
    fn record_contested_push(&mut self, index: usize, blocked: bool) {
        let wall = &mut self.pushable_walls[index];
        let transition = match wall.contest {
            None => Some(if blocked {
                ContestedPushTransition::Blocked
            } else {
                ContestedPushTransition::Started
            }),
            Some((_, was_blocked)) if was_blocked != blocked => Some(if blocked {
                ContestedPushTransition::Blocked
            } else {
                ContestedPushTransition::Resumed
            }),
            _ => None,
        };
        wall.contest = Some((self.time, blocked));
        if let Some(transition) = transition {
            self.events.push(crate::SimEvent::ContestedPush(transition));
        }
    }

    pub(crate) fn advance_contested_pushes(&mut self) {
        for wall in &mut self.pushable_walls {
            if let Some((last, blocked)) = wall.contest
                && self.time - last > crate::MATCH_TICK_SECONDS * 2.0
            {
                wall.contest = None;
                self.events.push(crate::SimEvent::ContestedPush(if blocked {
                    ContestedPushTransition::Cancelled
                } else {
                    ContestedPushTransition::Ended
                }));
            }
        }
    }

    /// Move the wall and its actively opposing bodies as one collision-checked group.
    /// The force calculation accepts pressure from any `MovableInteraction`; adding
    /// a new body only requires exposing its pressure and including it in the iterator.
    pub(super) fn resolve_contested_push(
        &mut self,
        initiator: PushTarget,
        index: usize,
        distance: f32,
    ) -> bool {
        if !distance.is_finite() || distance <= 0.0 {
            return false;
        }
        let Some(wall) = self.pushable_walls.get(index) else {
            return false;
        };
        if !wall.is_sliding() {
            return false;
        }
        let Some(wall_body) = wall.collision_footprint() else {
            return false;
        };
        let bodies: Vec<_> = self
            .heroes()
            .filter_map(|body| participant(body, PushTarget::Combatant(body.combatant()), wall))
            .chain(self.waves.units.iter().filter_map(|body| {
                participant(body, PushTarget::Combatant(body.combatant()), wall)
            }))
            .chain(
                self.pushable_walls
                    .iter()
                    .enumerate()
                    .filter_map(|(other, body)| {
                        (other != index)
                            .then(|| participant(body, PushTarget::Wall(other), wall))
                            .flatten()
                    }),
            )
            .collect();
        let Some(actor) = bodies.iter().find(|body| body.target == initiator) else {
            return false;
        };
        let own = actor.pressure;
        let Some(team) = own.team else { return false };
        let Some(contact) = actor.footprint.sweep(own.direction * 0.12, wall_body) else {
            return false;
        };
        let Some(mut direction) = (-contact.normal).with_y(0.0).try_normalize() else {
            return false;
        };
        if own.direction.dot(direction) <= 0.5
            || !crate::Movable::allows_push(wall, actor.footprint.position, direction)
        {
            return false;
        }
        let unit_move = crate::Movable::constrain_move(wall, direction);
        if let Some(constrained_dir) = unit_move.delta.with_y(0.0).try_normalize() {
            if direction.dot(constrained_dir) <= 0.5 {
                return false;
            }
            direction = constrained_dir;
        } else {
            return false;
        }
        let ratio = contested_push_ratio(
            bodies.iter().map(|body| body.pressure),
            wall.id(),
            team,
            direction,
            self.time,
        );
        let defenders: Vec<_> = bodies
            .iter()
            .copied()
            .filter(|body| {
                body.pressure.team == Some(team.opponent())
                    && body.pressure.direction.dot(direction) < -0.5
                    && (body.footprint.position - wall_body.position).dot(direction) > 0.0
                    && (0.0..=crate::MATCH_TICK_SECONDS * 2.0)
                        .contains(&(self.time - body.pressure.time))
            })
            .collect();
        if defenders.is_empty() {
            return false;
        }
        if ratio <= 0.0 {
            self.record_contested_push(index, true);
            return false;
        }
        macro_rules! blocked {
            () => {{
                self.record_contested_push(index, true);
                return false;
            }};
        }
        let raw = direction * (distance * wall.transfer * own.strength * ratio);
        let requested = crate::Movable::constrain_move(wall, raw).delta.length();
        if requested <= 0.00001 || !requested.is_finite() {
            blocked!();
        }
        let initiator_target = initiator;
        let blockers: Vec<_> = self
            .blockers()
            .filter_map(|(target, footprint)| {
                (target != PushTarget::Wall(index)
                    && target != initiator_target
                    && !defenders.iter().any(|body| body.target == target))
                .then_some(footprint)
            })
            .chain(self.map.core_blockers())
            .collect();
        let desired = direction * requested;
        let wall_end = self.map.move_with_bodies_and_bridges(
            wall_body,
            desired,
            false,
            self.shortcut_active(),
            self.secondary_shortcut_active(),
            GroundedBody::Wall,
            BodyInteraction::Block,
            blockers.iter().copied(),
        );
        let wall_distance = (wall_end - wall_body.position)
            .dot(direction)
            .clamp(0.0, requested);
        let mut allowed = wall_distance;
        let mut defender_ends = Vec::with_capacity(defenders.len());
        for defender in &defenders {
            let body_type = match defender.target {
                PushTarget::Combatant(Combatant::Hero { .. }) => GroundedBody::Hero,
                PushTarget::Combatant(Combatant::Minion { .. }) => GroundedBody::Minion,
                PushTarget::Wall(_) => GroundedBody::Wall,
                _ => return false,
            };
            let end = self.map.move_with_bodies_and_bridges(
                defender.footprint,
                desired,
                false,
                self.shortcut_active(),
                self.secondary_shortcut_active(),
                body_type,
                BodyInteraction::Block,
                blockers.iter().copied(),
            );
            let moved = (end - defender.footprint.position)
                .dot(direction)
                .clamp(0.0, requested);
            allowed = allowed.min(moved);
            defender_ends.push((end, moved));
        }
        if allowed <= 0.00001 {
            blocked!();
        }
        let wall_destination = wall_body.position.lerp(wall_end, allowed / wall_distance);
        let mut destinations = Vec::with_capacity(defenders.len());
        for (defender, (end, moved)) in defenders.iter().zip(defender_ends) {
            if moved <= 0.00001 {
                blocked!();
            }
            let position = defender.footprint.position.lerp(end, allowed / moved);
            let body = defender.footprint.at(position);
            if body.overlaps(wall_body.at(wall_destination))
                || blockers.iter().any(|&other| body.overlaps(other))
            {
                blocked!();
            }
            destinations.push((defender.target, position));
        }
        if blockers
            .iter()
            .any(|&other| wall_body.at(wall_destination).overlaps(other))
        {
            blocked!();
        }
        self.record_contested_push(index, false);
        self.set_pushed_position(PushTarget::Wall(index), wall_destination);
        for (target, position) in destinations {
            self.set_pushed_position(target, position);
        }
        true
    }
}
