use glam::Vec3;

use super::hit_geometry::{body_contact_details, body_contact_radius, visit_hit_shapes};

use crate::{
    AbilityId, Friend, HeroId, HeroInstanceId, HitShape, HorizontalCollider, SimEvent, Team,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combatant {
    Hero {
        id: HeroInstanceId,
        team: Team,
        hero: HeroId,
    },
    Minion {
        team: Team,
        id: u32,
    },
    Tower {
        team: Team,
        id: u32,
    },
    Barge {
        team: Team,
        id: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttackOutcome {
    Hit,
    Blocked,
    Missed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackResolution {
    pub source: Combatant,
    pub outcome: AttackOutcome,
    pub position: Vec3,
}

impl AttackResolution {
    pub(crate) fn event(source: Combatant, outcome: AttackOutcome, position: Vec3) -> SimEvent {
        SimEvent::AttackResolved(Self {
            source,
            outcome,
            position,
        })
    }
}

impl Combatant {
    pub fn team(self) -> Team {
        match self {
            Self::Hero { team, .. }
            | Self::Minion { team, .. }
            | Self::Tower { team, .. }
            | Self::Barge { team, .. } => team,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Death {
    pub killer: Combatant,
    pub victim: Combatant,
    pub position: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Damage {
    pub source: Combatant,
    pub target: Combatant,
    pub position: Vec3,
    pub amount: f32,
    pub ability: Option<AbilityId>,
    /// Fraction of the fixed step when the hit made contact.
    pub tick_fraction: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Hurtbox {
    pub position: Vec3,
    pub radius: f32,
    pub team: Team,
}

pub trait CombatBody: HorizontalCollider {
    fn combatant(&self) -> Combatant;
    fn hurtbox(&self) -> Hurtbox;
    fn is_alive(&self) -> bool;
    fn health(&self) -> f32;

    fn mana(&self) -> Option<f32> {
        None
    }
    fn take_damage(&mut self, amount: f32) -> f32;

    fn facing(&self) -> Vec3 {
        Vec3::NEG_Z
    }

    fn visit_hit_shapes(&self, visit: &mut dyn FnMut(HitShape)) {
        visit_hit_shapes(self.combatant(), visit);
    }

    fn receive_hit(&mut self, killer: Combatant, amount: f32, events: &mut Vec<SimEvent>) {
        self.receive_hit_at(killer, amount, 1.0, events);
    }

    fn receive_hit_at(
        &mut self,
        killer: Combatant,
        amount: f32,
        tick_fraction: f32,
        events: &mut Vec<SimEvent>,
    ) {
        self.receive_hit_with_ability_at(killer, amount, None, tick_fraction, events);
    }

    fn receive_ability_hit(
        &mut self,
        killer: Combatant,
        amount: f32,
        ability: AbilityId,
        events: &mut Vec<SimEvent>,
    ) {
        self.receive_hit_with_ability_at(killer, amount, Some(ability), 1.0, events);
    }

    fn receive_hit_with_ability_at(
        &mut self,
        killer: Combatant,
        amount: f32,
        ability: Option<AbilityId>,
        tick_fraction: f32,
        events: &mut Vec<SimEvent>,
    ) {
        if !self.is_alive() {
            return;
        }
        let damage = Damage {
            source: killer,
            target: self.combatant(),
            position: self.hurtbox().position,
            amount: self.take_damage(amount),
            ability,
            tick_fraction,
        };
        events.push(SimEvent::Damage(damage));
        if !self.is_alive() {
            events.push(SimEvent::Death(Death {
                killer,
                victim: damage.target,
                position: damage.position,
            }));
        }
    }

    fn swept_hit(
        &self,
        attacker: Team,
        from: Vec3,
        to: Vec3,
        previous: Vec3,
        fraction: f32,
    ) -> Option<f32> {
        self.swept_hit_radius(
            attacker,
            from,
            to,
            previous,
            fraction,
            crate::PROJECTILE_RADIUS,
        )
    }

    fn swept_hit_radius(
        &self,
        attacker: Team,
        from: Vec3,
        to: Vec3,
        previous: Vec3,
        fraction: f32,
        radius: f32,
    ) -> Option<f32> {
        if self.hurtbox().is_friend_of(attacker) {
            return None;
        }
        self.swept_contact_radius(from, to, previous, fraction, radius)
    }

    /// Contact independent of allegiance, for abilities that can aid allies or hit enemies.
    fn swept_contact(&self, from: Vec3, to: Vec3, previous: Vec3, fraction: f32) -> Option<f32> {
        self.swept_contact_radius(from, to, previous, fraction, crate::PROJECTILE_RADIUS)
    }

    fn swept_contact_radius(
        &self,
        from: Vec3,
        to: Vec3,
        previous: Vec3,
        fraction: f32,
        radius: f32,
    ) -> Option<f32> {
        if !self.is_alive() {
            return None;
        }
        let body = self.hurtbox();
        body_contact_radius(
            self.facing(),
            from - previous,
            (to - from) - (body.position - previous) * fraction,
            radius,
            |visit| self.visit_hit_shapes(visit),
        )
    }

    /// The same swept collision, with the target's outward normal for effects
    /// that need to be placed on the actual surface.
    fn swept_contact_details(
        &self,
        from: Vec3,
        to: Vec3,
        previous: Vec3,
        fraction: f32,
        radius: f32,
    ) -> Option<(f32, Vec3)> {
        if !self.is_alive() {
            return None;
        }
        let body = self.hurtbox();
        body_contact_details(
            self.facing(),
            from - previous,
            (to - from) - (body.position - previous) * fraction,
            radius,
            |visit| self.visit_hit_shapes(visit),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroState, test_arena};

    #[test]
    fn shared_contact_can_find_an_ally_without_making_friendly_fire_valid() {
        let mut hero =
            HeroState::at_spawn(HeroInstanceId(0), HeroId::Sable, Team::Tide, test_arena());
        hero.position = Vec3::new(0.0, 1.0, 5.0);
        let from = Vec3::new(0.0, 1.0, 0.0);
        let to = Vec3::new(0.0, 1.0, 10.0);
        assert!(hero.swept_contact(from, to, hero.position, 1.0).is_some());
        assert!(
            hero.swept_hit(Team::Tide, from, to, hero.position, 1.0)
                .is_none()
        );
        assert!(
            hero.swept_hit(Team::Gale, from, to, hero.position, 1.0)
                .is_some()
        );
        hero.health = 0.0;
        assert!(hero.swept_contact(from, to, hero.position, 1.0).is_none());
    }
}
