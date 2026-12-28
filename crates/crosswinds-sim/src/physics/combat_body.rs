use glam::Vec3;

use super::hit_geometry::{body_contact_details, body_contact_radius, visit_hit_shapes};

use crate::{
    AbilityId, Allegiance, CampId, Friend, HeroId, HeroInstanceId, HitShape, HorizontalCollider,
    NeutralKind, SimEvent, Team,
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
    Neutral {
        id: u32,
        camp: CampId,
        kind: NeutralKind,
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
    pub fn allegiance(self) -> Allegiance {
        match self {
            Self::Hero { team, .. }
            | Self::Minion { team, .. }
            | Self::Tower { team, .. }
            | Self::Barge { team, .. } => Allegiance::Team(team),
            Self::Neutral { .. } => Allegiance::Neutral,
        }
    }

    pub fn team_opt(self) -> Option<Team> {
        self.allegiance().team()
    }

    pub fn team(self) -> Team {
        self.team_opt().expect("neutral combatant has no team")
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
    pub allegiance: Allegiance,
}

impl Hurtbox {
    pub const fn from_team(position: Vec3, radius: f32, team: Team) -> Self {
        Self {
            position,
            radius,
            allegiance: Allegiance::Team(team),
        }
    }

    pub const fn neutral(position: Vec3, radius: f32) -> Self {
        Self {
            position,
            radius,
            allegiance: Allegiance::Neutral,
        }
    }
}

/// Shared contract for any actor, deployable, or destructible scenery that can take damage.
pub trait Damageable {
    fn can_be_damaged_by(&self, attacker: Team) -> bool;
    fn target_hurtbox(&self) -> Hurtbox;
    fn visit_target_shapes(&self, visit: &mut dyn FnMut(HitShape));
    /// Apply damage from `attacker` and return the actual amount dealt.
    fn apply_damage(&mut self, attacker: Team, amount: f32) -> f32;
}

impl<T: CombatBody> Damageable for T {
    fn can_be_damaged_by(&self, attacker: Team) -> bool {
        self.is_alive() && !self.hurtbox().is_friend_of(attacker)
    }

    fn target_hurtbox(&self) -> Hurtbox {
        self.hurtbox()
    }

    fn visit_target_shapes(&self, visit: &mut dyn FnMut(HitShape)) {
        self.visit_hit_shapes(visit);
    }

    fn apply_damage(&mut self, attacker: Team, amount: f32) -> f32 {
        if !self.can_be_damaged_by(attacker) {
            return 0.0;
        }
        self.take_damage(amount)
    }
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

    fn take_damage_with_events(&mut self, amount: f32, _events: &mut Vec<SimEvent>) -> f32 {
        self.take_damage(amount)
    }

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
            amount: self.take_damage_with_events(amount, events),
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

    #[test]
    fn damageable_unifies_actors_banners_and_screens_with_their_allegiance_rules() {
        let mut game = crate::MatchState::arena_practice_with_seed(HeroId::Pip, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        assert!(game.plant_delivery_zone(game.hero.instance, Vec3::new(0.0, 0.0, 4.0)));
        let screen_id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.advance_folding_screens(0.4);

        // Hero: enemy-only
        assert!(!Damageable::can_be_damaged_by(&game.hero, Team::Tide));
        assert!(Damageable::can_be_damaged_by(&game.hero, Team::Gale));

        // DeliveryZone banner: enemy-only
        let zone = &mut game.delivery_zones[0];
        assert!(!zone.can_be_damaged_by(Team::Tide));
        assert!(zone.can_be_damaged_by(Team::Gale));
        assert_eq!(zone.apply_damage(Team::Tide, 50.0), 0.0);
        assert!(zone.apply_damage(Team::Gale, 50.0) > 0.0);

        // FoldingScreen wall: either team per #28
        let wall = game
            .pushable_walls
            .iter_mut()
            .find(|wall| wall.id() == screen_id)
            .unwrap();
        assert!(wall.can_be_damaged_by(Team::Tide));
        assert!(wall.can_be_damaged_by(Team::Gale));
        assert!(wall.apply_damage(Team::Tide, 25.0) > 0.0);
    }
}
