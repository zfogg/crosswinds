//! One-way gate lifecycle: spring return, full-open latching, rapid close, and cooldown.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum GatePhase {
    Sliding,
    Latched { remaining: f32 },
    Closing,
    Cooldown { remaining: f64 },
}

pub(super) const GATE_LATCH_SECONDS: f32 = 90.0;
pub(super) const GATE_COOLDOWN_SECONDS: f64 = 180.0;
const GATE_SPRING_SPEED: f32 = 0.25;
const GATE_RETURN_SPEED: f32 = 3.0;
const GATE_PUSH_GRACE: f32 = 0.25;

impl MatchState {
    /// Installs a wall that can only be pushed from behind along a finite rail.
    pub fn add_one_way_wall(
        &mut self,
        bounds: TerrainBox,
        transfer: f32,
        direction: Vec3,
        distance: f32,
    ) -> Option<usize> {
        let direction = direction.with_y(0.0).try_normalize()?;
        if !distance.is_finite() || distance <= 0.0 {
            return None;
        }
        let index = self.add_pushable_wall(bounds, transfer)?;
        let wall = &mut self.pushable_walls[index];
        wall.piece = MovablePiece::Gate {
            rail: crate::OneWayRail {
                origin: wall.bounds.center.into(),
                direction,
                distance,
            },
            phase: GatePhase::Sliding,
        };
        Some(index)
    }

    /// Apply authoritative latch and cooldown states from the same snapshot as positions.
    pub fn set_replica_gate_states(&mut self, latches: &[bool], cooldowns: &[bool]) -> bool {
        if latches.len() != self.pushable_walls.len()
            || cooldowns.len() != latches.len()
            || latches
                .iter()
                .zip(cooldowns)
                .any(|(&latched, &cooldown)| latched && cooldown)
        {
            return false;
        }
        for ((wall, &latched), &cooldown) in
            self.pushable_walls.iter_mut().zip(latches).zip(cooldowns)
        {
            if let MovablePiece::Gate { phase, .. } = &mut wall.piece {
                *phase = if latched {
                    GatePhase::Latched {
                        remaining: GATE_LATCH_SECONDS,
                    }
                } else if cooldown {
                    GatePhase::Cooldown {
                        remaining: GATE_COOLDOWN_SECONDS,
                    }
                } else {
                    GatePhase::Sliding
                };
            }
        }
        true
    }

    /// Advance gate springs once per authoritative simulation tick. A closing gate
    /// pushes bodies where possible and stops when a body cannot move safely.
    pub(crate) fn advance_gates(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for index in 0..self.pushable_walls.len() {
            let wall = &self.pushable_walls[index];
            let MovablePiece::Gate {
                rail,
                phase: current_phase,
            } = wall.piece
            else {
                continue;
            };
            let position = Vec3::from_array(wall.bounds.center);
            let travelled = (position - rail.origin)
                .dot(rail.direction)
                .clamp(0.0, rail.distance);
            let mut motion_dt = dt;
            let phase = match current_phase {
                GatePhase::Cooldown { remaining } if remaining > f64::from(dt) => {
                    self.pushable_walls[index].set_gate_phase(GatePhase::Cooldown {
                        remaining: remaining - f64::from(dt),
                    });
                    continue;
                }
                GatePhase::Cooldown { .. } => {
                    self.pushable_walls[index].set_gate_phase(GatePhase::Sliding);
                    continue;
                }
                GatePhase::Latched { remaining } if remaining > dt => {
                    self.pushable_walls[index].set_gate_phase(GatePhase::Latched {
                        remaining: remaining - dt,
                    });
                    continue;
                }
                GatePhase::Latched { remaining } => {
                    motion_dt = (dt - remaining).max(0.0);
                    GatePhase::Closing
                }
                phase => phase,
            };
            self.pushable_walls[index].set_gate_phase(phase);
            let wall = &self.pushable_walls[index];
            let recently_pushed = wall
                .last_push
                .is_some_and(|last| self.time - last <= GATE_PUSH_GRACE);
            let speed = match phase {
                GatePhase::Closing => GATE_RETURN_SPEED,
                GatePhase::Sliding if !recently_pushed => GATE_SPRING_SPEED,
                _ => continue,
            };
            if travelled <= 0.0001 {
                self.pushable_walls[index].set_gate_phase(if phase == GatePhase::Closing {
                    GatePhase::Cooldown {
                        remaining: GATE_COOLDOWN_SECONDS,
                    }
                } else {
                    GatePhase::Sliding
                });
                continue;
            }
            let footprint = self.pushable_walls[index]
                .collision_footprint()
                .expect("wall footprint");
            let colliders = self
                .heroes()
                .filter_map(|hero| {
                    WalkCollider::pushable(
                        PushTarget::Combatant(hero.combatant()),
                        GroundedBody::Hero,
                        hero,
                    )
                })
                .chain(self.waves.units.iter().filter_map(|unit| {
                    WalkCollider::pushable(
                        PushTarget::Combatant(unit.combatant()),
                        GroundedBody::Minion,
                        unit,
                    )
                }))
                .chain(
                    self.towers
                        .iter()
                        .filter_map(fixed_footprint)
                        .map(WalkCollider::fixed),
                )
                .chain(
                    self.pushable_walls
                        .iter()
                        .enumerate()
                        .filter_map(|(other, wall)| {
                            (other != index)
                                .then(|| WalkCollider::wall(PushTarget::Wall(other), wall))
                                .flatten()
                        }),
                );
            // When the final step reaches rail.origin, snap directly if the closed
            // pose is overlap-free so we never probe past rail.origin and shove
            // flush bodies standing on the closed side.
            if travelled < 0.02
                && travelled <= speed * motion_dt
                && !colliders
                    .clone()
                    .map(|other| other.footprint)
                    .chain(self.map.core_blockers())
                    .any(|other| footprint.at(rail.origin).overlaps(other))
            {
                drop(colliders);
                self.pushable_walls[index].bounds.center = rail.origin.to_array();
                self.pushable_walls[index].set_gate_phase(if phase == GatePhase::Closing {
                    GatePhase::Cooldown {
                        remaining: GATE_COOLDOWN_SECONDS,
                    }
                } else {
                    GatePhase::Sliding
                });
                continue;
            }
            // If a collider overlaps the closed pose on the final sub-centimeter
            // approach, keep enough probe distance for walk_with_push_slide to
            // clear the body contact skin margin (0.0005m); final position is
            // still clamped strictly to rail.origin below.
            let probe_distance = (speed * motion_dt).min(travelled.max(0.01));
            let step = -rail.direction * probe_distance;
            let motion = self.map.walk_with_push_slide_bridges(
                footprint,
                step,
                GroundedBody::Wall,
                self.shortcut_active(),
                self.secondary_shortcut_active(),
                false,
                colliders,
            );
            if let Some((target, position)) = motion.displaced {
                self.set_pushed_position(target, position);
            }
            let travelled = (motion.position - rail.origin)
                .dot(rail.direction)
                .clamp(0.0, rail.distance);
            let end = rail.origin + rail.direction * travelled;
            self.pushable_walls[index].bounds.center = end.to_array();
            if travelled <= 0.0001 {
                self.pushable_walls[index].bounds.center = rail.origin.to_array();
                self.pushable_walls[index].set_gate_phase(if phase == GatePhase::Closing {
                    GatePhase::Cooldown {
                        remaining: GATE_COOLDOWN_SECONDS,
                    }
                } else {
                    GatePhase::Sliding
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, test_arena};

    #[test]
    fn closing_gate_completes_final_sub_centimeter_push_into_cooldown() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        game.hero.position = Vec3::new(5.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(-10.0, 1.0, 0.0);
        let bounds = TerrainBox {
            center: [0.0, 1.0, 0.0],
            size: [1.0, 2.0, 4.0],
        };
        let gate = game
            .add_one_way_wall(bounds, 0.5, Vec3::NEG_X, 4.0)
            .expect("one-way gate");
        // Place gate 1.2mm shy of rail.origin in Closing phase with Sable overlapping
        // the closed pose by a few millimeters on the closed (+X) side.
        game.pushable_walls[gate].bounds.center = [-0.00122, 1.0, 0.0];
        game.pushable_walls[gate].set_gate_phase(GatePhase::Closing);
        game.hero.position = Vec3::new(0.985, 1.0, 0.0);

        for _ in 0..10 {
            game.advance_gates(1.0 / 60.0);
        }

        assert_eq!(game.pushable_walls[gate].bounds.center[0], 0.0);
        assert!(
            game.pushable_walls[gate].is_cooling_down(),
            "closing gate must enter cooldown rather than stalling shy of rail.origin"
        );
    }
}
