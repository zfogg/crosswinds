//! Tick-driven Express Route dash that phases through Pip's own folding screen.

use super::*;

pub(crate) const EXPRESS_DASH_DISTANCE: f32 = 13.5;

#[derive(Debug)]
pub(crate) struct ExpressDash {
    pub(crate) owner: HeroInstanceId,
    pub(super) start: Vec3,
    origin: Vec3,
    pub(super) target: Vec3,
    last_safe: Vec3,
    elapsed: f32,
    duration: f32,
    retreating: bool,
    forward: Vec3,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpressDashTransition {
    Started,
    Completed,
    Blocked,
    Cancelled,
}

impl MatchState {
    pub fn is_express_dashing(&self, owner: HeroInstanceId) -> bool {
        self.express_dashes.iter().any(|dash| dash.owner == owner)
            || self
                .hero_instance(owner)
                .is_some_and(|hero| hero.replica_express_dashing())
    }

    fn express_dash_plan(
        &self,
        owner: HeroInstanceId,
        direction: Vec3,
    ) -> Option<(Vec3, Vec3, Vec3)> {
        let direction = direction.with_y(0.0).try_normalize()?;
        if self.is_express_dashing(owner) {
            return None;
        }
        let hero = self.hero_instance(owner)?;
        let start = hero.position;
        let planned =
            self.plan_dash_through_owned_screen(owner, direction * EXPRESS_DASH_DISTANCE)?;
        let desired = start + direction * EXPRESS_DASH_DISTANCE;
        let target = if self.inside_owned_screen(owner, desired) {
            planned
        } else {
            desired
        };
        (start.distance_squared(target) >= 0.0001).then_some((start, target, direction))
    }

    pub fn can_start_express_dash(&self, owner: HeroInstanceId, direction: Vec3) -> bool {
        self.express_dash_plan(owner, direction).is_some()
    }

    /// Begin a tick-driven dash. Each step checks current blockers, and a
    /// blocked dash never ends inside a screen.
    pub fn start_express_dash(&mut self, owner: HeroInstanceId, direction: Vec3) -> bool {
        let Some((start, target, direction)) = self.express_dash_plan(owner, direction) else {
            return false;
        };
        self.express_dashes.push(ExpressDash {
            owner,
            start,
            origin: start,
            target,
            last_safe: start,
            elapsed: 0.0,
            duration: 0.65,
            retreating: false,
            forward: direction,
        });
        self.events
            .push(crate::SimEvent::ExpressDash(ExpressDashTransition::Started));
        true
    }

    fn express_dash_step(&self, owner: HeroInstanceId, step: Vec3) -> Option<Vec3> {
        let hero = self.hero_instance(owner)?;
        let mover = CollisionFootprint::hero(hero.definition.id, hero.position, hero.facing);
        let blockers = self
            .blockers()
            .filter_map(|(target, footprint)| match target {
                PushTarget::Combatant(actor) if actor == hero.combatant() => None,
                PushTarget::Wall(index)
                    if self.pushable_walls[index]
                        .folding_screen()
                        .is_some_and(|screen| screen.owner == owner.0) =>
                {
                    None
                }
                _ => Some(footprint),
            });
        Some(self.map.move_with_bodies(
            mover,
            step,
            false,
            self.anchor.is_open(),
            GroundedBody::Hero,
            BodyInteraction::Block,
            blockers,
        ))
    }

    pub(super) fn inside_owned_screen(&self, owner: HeroInstanceId, position: Vec3) -> bool {
        let Some(hero) = self.hero_instance(owner) else {
            return false;
        };
        let mover = CollisionFootprint::hero(hero.definition.id, position, hero.facing);
        self.pushable_walls.iter().any(|wall| {
            wall.folding_screen()
                .is_some_and(|screen| screen.owner == owner.0)
                && wall
                    .collision_footprint()
                    .is_some_and(|screen| mover.overlaps(screen))
        })
    }

    pub(crate) fn advance_express_dashes(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for mut dash in std::mem::take(&mut self.express_dashes) {
            let Some(hero) = self
                .hero_instance(dash.owner)
                .filter(|hero| hero.is_alive())
            else {
                self.events.push(crate::SimEvent::ExpressDash(
                    ExpressDashTransition::Cancelled,
                ));
                continue;
            };
            let before = hero.position;
            dash.elapsed = (dash.elapsed + dt).min(dash.duration);
            let t = dash.elapsed / dash.duration;
            let eased = t * t * (3.0 - 2.0 * t);
            let desired = dash.origin.lerp(dash.target, eased);
            let Some(end) = self.express_dash_step(dash.owner, desired - before) else {
                continue;
            };
            self.hero_instance_mut(dash.owner)
                .expect("active dasher")
                .position = end;
            let inside = self.inside_owned_screen(dash.owner, end);
            if !inside {
                dash.last_safe = end;
            }
            let blocked = end.xz().distance_squared(desired.xz()) > 0.0004;
            if inside && (blocked || dash.elapsed >= dash.duration) && !dash.retreating {
                dash.origin = end;
                dash.target = dash.last_safe;
                dash.elapsed = 0.0;
                dash.duration = 0.15;
                dash.retreating = true;
                self.express_dashes.push(dash);
            } else if dash.retreating && inside {
                // Keep trying to leave if another body temporarily blocks the exit.
                self.express_dashes.push(dash);
            } else if blocked || dash.elapsed >= dash.duration {
                if !dash.retreating {
                    self.queue_dash_shove(dash.owner, dash.forward);
                }
                self.leave_wind_ribbon(dash.owner, dash.start, end);
                self.events.push(crate::SimEvent::AbilityDash {
                    ability: crate::AbilityId::PipExpressRoute,
                    distance: dash.start.distance(end),
                });
                self.events.push(crate::SimEvent::ExpressDash(
                    if blocked || dash.retreating {
                        ExpressDashTransition::Blocked
                    } else {
                        ExpressDashTransition::Completed
                    },
                ));
            } else {
                self.express_dashes.push(dash);
            }
        }
    }
}
