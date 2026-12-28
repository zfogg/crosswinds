//! Unified tick-driven dash state for bodies (heroes today, non-heroes later).

use super::*;
use crate::heroes::kestral::BelayZip;
use express_dash::ExpressDash;
use wind_lift::WindLiftFlight;

#[derive(Debug)]
pub(crate) enum BodyDashKind {
    ExpressRoute(ExpressDash),
    BelayZip(BelayZip),
    WindLift(WindLiftFlight),
}

#[derive(Debug)]
pub(crate) struct BodyDash {
    pub(crate) owner: HeroInstanceId,
    pub(crate) kind: BodyDashKind,
}

impl MatchState {
    pub fn is_body_dashing(&self, owner: HeroInstanceId) -> bool {
        self.body_dashes.iter().any(|dash| dash.owner == owner)
            || self
                .hero_instance(owner)
                .is_some_and(|hero| hero.replica_express_dashing())
    }

    pub(crate) fn advance_body_dashes(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for dash in std::mem::take(&mut self.body_dashes) {
            match dash.kind {
                BodyDashKind::ExpressRoute(express) => {
                    if let Some(next) = self.step_express_dash(express, dt) {
                        self.body_dashes.push(BodyDash {
                            owner: dash.owner,
                            kind: BodyDashKind::ExpressRoute(next),
                        });
                    }
                }
                BodyDashKind::BelayZip(zip) => {
                    if let Some(next) = self.step_belay_zip(zip, dt) {
                        self.body_dashes.push(BodyDash {
                            owner: dash.owner,
                            kind: BodyDashKind::BelayZip(next),
                        });
                    }
                }
                BodyDashKind::WindLift(flight) => {
                    if let Some(next) = self.step_wind_lift(flight, dt) {
                        self.body_dashes.push(BodyDash {
                            owner: dash.owner,
                            kind: BodyDashKind::WindLift(next),
                        });
                    }
                }
            }
        }
    }
}
