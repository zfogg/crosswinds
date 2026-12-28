//! Storm-fed vertical WindLift updraft vents: deterministic parabolic launch,
//! landing snap, per-vent cooldown, and replica sync.

use super::*;

#[derive(Debug)]
pub(crate) struct WindLiftFlight {
    pub(crate) owner: HeroInstanceId,
    pub(crate) origin: Vec3,
    pub(crate) landing: Vec3,
    pub(crate) apex_boost: f32,
    pub(crate) elapsed: f32,
    pub(crate) duration: f32,
}

impl MatchState {
    pub fn wind_lift_cooldowns(&self) -> &[f32] {
        &self.wind_lift_cooldowns
    }

    pub fn wind_lift_ready(&self, id: u8) -> bool {
        self.map
            .wind_lifts
            .iter()
            .position(|site| site.id == id)
            .and_then(|index| self.wind_lift_cooldowns.get(index))
            .is_some_and(|&remaining| remaining <= 0.0)
    }

    pub fn is_wind_lifting(&self, owner: HeroInstanceId) -> bool {
        self.body_dashes
            .iter()
            .any(|dash| dash.owner == owner && matches!(dash.kind, BodyDashKind::WindLift(_)))
    }

    pub fn set_replica_wind_lift_cooldowns(&mut self, cooldowns: &[f32]) -> bool {
        if cooldowns.len() != self.wind_lift_cooldowns.len()
            || cooldowns
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
        {
            return false;
        }
        self.wind_lift_cooldowns.copy_from_slice(cooldowns);
        true
    }

    pub(crate) fn advance_wind_lifts(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for cooldown in &mut self.wind_lift_cooldowns {
            *cooldown = (*cooldown - dt).max(0.0);
        }
        let vent_count = self.map.wind_lifts.len();
        for index in 0..vent_count {
            if self.wind_lift_cooldowns.get(index).copied().unwrap_or(1.0) > 0.0 {
                continue;
            }
            let site = self.map.wind_lifts[index].clone();
            let origin = Vec3::from_array(site.origin);
            let radius_sq = site.radius * site.radius;
            let rider = self
                .heroes()
                .filter(|hero| hero.is_alive() && !self.is_body_dashing(hero.instance))
                .find(|hero| {
                    let delta = hero.position - (origin + Vec3::Y);
                    delta.y.abs() <= 1.5 && delta.xz().length_squared() <= radius_sq
                })
                .map(|hero| (hero.instance, hero.position));
            let Some((owner, start)) = rider else {
                continue;
            };
            let landing = Vec3::from_array(site.landing) + Vec3::Y;
            let elev_delta = (landing.y - start.y).max(0.0);
            let apex_boost = if elev_delta >= site.launch_height {
                (site.launch_height * 0.4).max(1.0)
            } else {
                (site.launch_height - elev_delta * 0.5).max(1.0)
            };
            self.wind_lift_cooldowns[index] = site.cooldown_seconds.max(0.0);
            self.body_dashes.push(BodyDash {
                owner,
                kind: BodyDashKind::WindLift(WindLiftFlight {
                    owner,
                    origin: start,
                    landing,
                    apex_boost,
                    elapsed: 0.0,
                    duration: site.travel_seconds.max(0.05),
                }),
            });
            self.events.push(crate::SimEvent::WindLiftUsed {
                vent_id: site.id,
                rider: Some(owner),
                origin,
                elevation_delta: site.landing[1] - site.origin[1],
            });
        }
    }

    pub(crate) fn step_wind_lift(
        &mut self,
        mut flight: WindLiftFlight,
        dt: f32,
    ) -> Option<WindLiftFlight> {
        let (kit, facing, combatant) = self
            .hero_instance(flight.owner)
            .filter(|hero| hero.is_alive())
            .map(|hero| (hero.definition.id, hero.facing, hero.combatant()))?;
        flight.elapsed = (flight.elapsed + dt).min(flight.duration);
        let t = (flight.elapsed / flight.duration.max(f32::EPSILON)).clamp(0.0, 1.0);
        let xz = flight.origin.xz().lerp(flight.landing.xz(), t);
        let linear_y = flight.origin.y + (flight.landing.y - flight.origin.y) * t;
        let arc_y = 4.0 * t * (1.0 - t) * flight.apex_boost;
        let heading = (flight.landing - flight.origin).with_y(0.0).try_normalize();
        let next_pos = if flight.elapsed >= flight.duration {
            let footprint =
                CollisionFootprint::hero(kit, flight.landing, heading.unwrap_or(facing));
            self.map
                .clear_spawn(
                    footprint,
                    GroundedBody::Hero,
                    self.blockers_except(combatant),
                )
                .unwrap_or(flight.landing)
        } else {
            Vec3::new(xz.x, linear_y + arc_y, xz.y)
        };
        if let Some(hero_mut) = self.hero_instance_mut(flight.owner) {
            hero_mut.position = next_pos;
            if let Some(dir) = heading {
                hero_mut.face(dir);
            }
        }
        if flight.elapsed >= flight.duration {
            None
        } else {
            Some(flight)
        }
    }
}
