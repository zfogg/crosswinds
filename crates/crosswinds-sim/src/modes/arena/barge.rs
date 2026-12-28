use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{CollisionFootprint, CombatBody, Combatant, HorizontalCollider, Hurtbox, Player, Team};

use super::{ArenaScoreEvent, ArenaSite};

pub const BARGE_RADIUS: f32 = 1.0;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BargeRules {
    pub first_offer: f32,
    pub interval: f32,
    pub tow_seconds: f32,
    pub escort_radius: f32,
    pub speed: f32,
    pub health: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum BargeStatus {
    Waiting {
        remaining: f32,
    },
    Available {
        claiming: Option<Team>,
        progress: f32,
        contested: bool,
    },
    UnderTow {
        id: u32,
        team: Team,
        position: [f32; 3],
        facing: [f32; 3],
        health: f32,
        max_health: f32,
        escorted: bool,
        contested: bool,
    },
}

#[derive(Debug)]
pub struct Barge {
    pub(crate) id: u32,
    pub(crate) team: Team,
    pub position: Vec3,
    pub max_health: f32,
    facing: Vec3,
    health: f32,
}

impl Barge {
    pub(crate) fn new_campaign(
        id: u32,
        team: Team,
        position: Vec3,
        facing: Vec3,
        max_health: f32,
    ) -> Self {
        Self {
            id,
            team,
            position,
            max_health,
            facing: facing.with_y(0.0).try_normalize().unwrap_or(Vec3::NEG_Z),
            health: max_health,
        }
    }

    pub(crate) fn set_facing(&mut self, facing: Vec3) {
        if let Some(heading) = facing.with_y(0.0).try_normalize() {
            self.facing = heading;
        }
    }

    pub(crate) fn set_health(&mut self, health: f32) {
        self.health = health.clamp(0.0, self.max_health);
    }

    pub(crate) fn from_view(view: BargeStatus) -> Option<Self> {
        let BargeStatus::UnderTow {
            id,
            team,
            position,
            facing,
            health,
            max_health,
            ..
        } = view
        else {
            return None;
        };
        Some(Self {
            id,
            team,
            position: position.into(),
            facing: facing.into(),
            health,
            max_health,
        })
    }
}

impl crate::BodyUnpushable for Barge {}

impl HorizontalCollider for Barge {
    fn collision_footprint(&self) -> Option<CollisionFootprint> {
        // The barge follows its tow route and only participates in hit queries.
        None
    }
}

impl CombatBody for Barge {
    fn combatant(&self) -> Combatant {
        Combatant::Barge {
            id: self.id,
            team: self.team,
        }
    }

    fn facing(&self) -> Vec3 {
        self.facing
    }

    fn hurtbox(&self) -> Hurtbox {
        Hurtbox::from_team(self.position, BARGE_RADIUS, self.team)
    }

    fn health(&self) -> f32 {
        self.health
    }

    fn is_alive(&self) -> bool {
        self.health > 0.0
    }

    fn take_damage(&mut self, amount: f32) -> f32 {
        let dealt = self.health.min(amount);
        self.health -= dealt;
        dealt
    }
}

#[derive(Debug)]
pub(crate) struct BargeObjective {
    pub(crate) body: Option<Barge>,
    next_offer: f32,
    available_since: Option<f32>,
    underway_since: Option<f32>,
    claiming: Option<Team>,
    tow_progress: f32,
    contested: bool,
    escorted: bool,
    next_id: u32,
}

impl BargeObjective {
    pub(crate) fn new(rules: BargeRules) -> Self {
        Self {
            body: None,
            next_offer: rules.first_offer,
            available_since: None,
            underway_since: None,
            claiming: None,
            tow_progress: 0.0,
            contested: false,
            escorted: false,
            next_id: 0,
        }
    }

    pub(crate) fn view(&self, now: f32, rules: BargeRules) -> BargeStatus {
        if let Some(body) = &self.body {
            return BargeStatus::UnderTow {
                id: body.id,
                team: body.team,
                position: body.position.to_array(),
                facing: body.facing.to_array(),
                health: body.health,
                max_health: body.max_health,
                escorted: self.escorted,
                contested: self.contested,
            };
        }
        if self.available_since.is_some() {
            return BargeStatus::Available {
                claiming: self.claiming,
                progress: self.tow_progress / rules.tow_seconds,
                contested: self.contested,
            };
        }
        BargeStatus::Waiting {
            remaining: (self.next_offer - now).max(0.0),
        }
    }

    pub(crate) fn tick<'a, P: Player + 'a>(
        &mut self,
        now: f32,
        dt: f32,
        site: &ArenaSite,
        heroes: impl IntoIterator<Item = &'a P>,
    ) -> Option<ArenaScoreEvent> {
        let rules = site.barge?;
        let center = Vec3::from_array(site.tow_point) + Vec3::Y * BARGE_RADIUS;
        let position = self.body.as_ref().map_or(center, |body| body.position);
        let mut occupants = [false; 2];
        for hero in heroes.into_iter().filter(|hero| {
            hero.is_alive()
                && hero.position().distance_squared(position) <= rules.escort_radius.powi(2)
        }) {
            occupants[usize::from(hero.is_friend_of(Team::Gale))] = true;
        }
        self.contested = occupants == [true, true];
        if let Some(body) = &mut self.body {
            let expired = self
                .underway_since
                .is_some_and(|started| now - started >= rules.interval);
            if !body.is_alive() || expired {
                self.body = None;
                self.underway_since = None;
                return None;
            }
            self.escorted = occupants[usize::from(body.team == Team::Gale)];
            if self.escorted && !self.contested {
                let gate = site.gate(body.team.opponent()) + Vec3::Y * BARGE_RADIUS;
                body.position += (gate - body.position).clamp_length_max(rules.speed * dt);
                if site.at_gate(body.team.opponent(), body.position - Vec3::Y * BARGE_RADIUS) {
                    let event = ArenaScoreEvent::BargeAtGate {
                        id: body.id,
                        team: body.team,
                    };
                    self.body = None;
                    self.underway_since = None;
                    return Some(event);
                }
            }
            return None;
        }

        if self.available_since.is_none() && now >= self.next_offer {
            self.available_since = Some(now);
            self.next_offer += rules.interval;
        }
        let offered = self.available_since?;
        if now - offered >= rules.interval {
            self.available_since = None;
            self.claiming = None;
            self.tow_progress = 0.0;
            return None;
        }
        let team = match occupants {
            [true, false] => Some(Team::Tide),
            [false, true] => Some(Team::Gale),
            _ => None,
        };
        if team != self.claiming {
            self.claiming = team;
            self.tow_progress = 0.0;
        }
        let team = team?;
        self.tow_progress += dt.min((now - offered).max(0.0));
        if self.tow_progress >= rules.tow_seconds {
            self.body = Some(Barge {
                id: self.next_id,
                team,
                position: center,
                max_health: rules.health,
                facing: (site.gate(team.opponent()) - center)
                    .with_y(0.0)
                    .normalize(),
                health: rules.health,
            });
            self.escorted = true;
            self.next_id += 1;
            self.underway_since = Some(now);
            self.available_since = None;
            self.claiming = None;
            self.tow_progress = 0.0;
        }
        None
    }
}
