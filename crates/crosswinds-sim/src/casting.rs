use glam::Vec3;

use crate::{
    AbilityId, AbilityRank, Bolt, BoltEffect, CombatBody, MatchOutcome, MatchState, PlacedZone,
    PlacementPreview, Shockwave, SimEvent, StatusEffect, ZoneKind, brann, projectiles::OrbArc,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct QueuedCast {
    pub index: usize,
    pub rank: AbilityRank,
}

#[derive(Clone, Debug)]
pub(crate) struct AbilityAction {
    pub id: AbilityId,
    pub direction: Vec3,
    pub ground: Option<PlacementPreview>,
    pub release_at: f32,
    pub ready_at: f32,
    pub queued: Option<QueuedCast>,
}

#[derive(Clone, Copy, Debug)]
pub struct CastView {
    pub ability: AbilityId,
    pub direction: Vec3,
    pub windup: bool,
    pub pose: f32,
    pub ground: Option<PlacementPreview>,
}

impl MatchState {
    pub fn orb_preview_path(&self, ground: Vec3) -> impl Iterator<Item = Vec3> + use<> {
        OrbArc::new(self.hero.position, ground).markers()
    }

    pub fn preview_placement(&self, ability: AbilityId, aim: Vec3) -> Option<PlacementPreview> {
        if !ability.uses_ground_target() {
            return None;
        }
        let (definition, state) = self
            .hero
            .abilities()
            .find(|(definition, _)| definition.id == ability)?;
        let rank = state
            .rank
            .checked_sub(1)
            .and_then(|index| definition.ranks.get(index));
        let (center, reachable) = self.placement_contact(ability, aim)?;
        let power = rank.map_or(1.0, |rank| rank.power);
        let radius = Self::placement_radius(ability, power);
        Some(PlacementPreview {
            center,
            radius,
            ready: reachable
                && rank.is_some()
                && self.hero.is_alive()
                && self.hero.ability_action.is_none()
                && self.hero.pending_attack.is_none()
                && self.hero.mana >= definition.mana
                && state.cooldown <= 0.0,
        })
    }

    fn placement_radius(ability: AbilityId, power: f32) -> f32 {
        match ability {
            AbilityId::IoneGroundSlow => ZoneKind::GroundSlow.radius(power),
            AbilityId::IoneStormZone => ZoneKind::Storm.radius(power),
            _ => 0.42,
        }
    }

    pub fn cast_view(&self, seconds_before_tick: f32) -> Option<CastView> {
        let action = self.hero.ability_action.as_ref()?;
        let index = self.hero.ability_index(action.id)?;
        let definition = &self.hero.definition.abilities[index];
        let now = self.time - seconds_before_tick.max(0.0);
        let windup = now < action.release_at;
        let pose = if windup {
            1.0 - (action.release_at - now) / definition.windup
        } else {
            (action.ready_at - now) / definition.recovery
        };
        Some(CastView {
            ability: action.id,
            direction: action.direction,
            windup,
            pose: pose.clamp(0.0, 1.0),
            ground: action.ground,
        })
    }

    fn placement_contact(&self, ability: AbilityId, aim: Vec3) -> Option<(Vec3, bool)> {
        let bridge = self.shortcut_active();
        let center = self.map.ground_point(aim, bridge)?;
        let in_range = center.distance_squared(self.hero.position) <= 16.5 * 16.5;
        let clear = in_range
            && if ability == AbilityId::IoneArcingOrb {
                OrbArc::new(self.hero.position, center).terrain_clear(self.map, bridge)
            } else {
                self.map
                    .sphere_cast_in_match(
                        self.hero.position.to_array(),
                        (center + Vec3::Y * 0.2).to_array(),
                        0.05,
                        bridge,
                    )
                    .is_none()
            };
        Some((center, clear))
    }

    fn locked_placement_clear(&self, ability: AbilityId, placement: PlacementPreview) -> bool {
        self.placement_contact(ability, placement.center)
            .is_some_and(|(ground, clear)| {
                clear && ground.distance_squared(placement.center) < 0.01
            })
    }

    pub fn cast(&mut self, ability: AbilityId) -> bool {
        if self.outcome != MatchOutcome::InProgress
            || !self.hero.is_alive()
            || self.hero.ability_action.is_some()
            || self.hero.pending_attack.is_some()
        {
            return false;
        }
        let Some(index) = self.hero.ability_index(ability) else {
            return false;
        };
        let definition = &self.hero.definition.abilities[index];
        let state = &self.hero.ability_states[index];
        let Some(&rank) = state
            .rank
            .checked_sub(1)
            .and_then(|rank| definition.ranks.get(rank))
        else {
            self.events.push(SimEvent::AbilityLocked(ability));
            return false;
        };
        if state.cooldown > 0.0 {
            return false;
        }
        if self.hero.mana < definition.mana {
            self.events.push(SimEvent::NotEnoughMana);
            return false;
        }
        let ground = if ability.uses_ground_target() {
            let aim = self
                .hero
                .aim_position
                .unwrap_or(self.hero.position + self.hero.aim_direction * 12.0);
            let Some((point, true)) = self.placement_contact(ability, aim) else {
                self.events.push(SimEvent::InvalidPlacement(ability));
                return false;
            };
            Some(PlacementPreview {
                center: point,
                radius: Self::placement_radius(ability, rank.power),
                ready: true,
            })
        } else {
            None
        };
        let direction = self.hero.aim_direction;
        let release_at = self.time + definition.windup;
        self.hero.ability_action = Some(AbilityAction {
            id: ability,
            direction,
            ground,
            release_at,
            ready_at: release_at + definition.recovery,
            queued: Some(QueuedCast { index, rank }),
        });
        self.events.push(SimEvent::AbilityStarted(ability));
        true
    }

    pub(crate) fn advance_cast(&mut self) {
        let Some(mut action) = self.hero.ability_action.take() else {
            return;
        };
        let ability = action.id;
        if !self.hero.is_alive() {
            if action.queued.is_some() {
                self.events.push(SimEvent::AbilityCanceled(ability));
            }
            return;
        }
        if action.queued.is_some()
            && let Some(placement) = &mut action.ground
        {
            placement.ready = self.locked_placement_clear(ability, *placement);
        }
        if self.time < action.release_at {
            self.hero.ability_action = Some(action);
            return;
        }
        if let Some(cast) = action.queued.take() {
            let definition = &self.hero.definition.abilities[cast.index];
            if self.hero.mana < definition.mana {
                self.events.push(SimEvent::NotEnoughMana);
                self.events.push(SimEvent::AbilityCanceled(ability));
                return;
            }
            if action.ground.is_some_and(|placement| !placement.ready) {
                self.events.push(SimEvent::InvalidPlacement(ability));
                self.events.push(SimEvent::AbilityCanceled(ability));
                return;
            }
            action.release_at = self.time;
            action.ready_at = self.time + definition.recovery;
            self.release_cast(&action, cast);
        }
        if self.time < action.ready_at {
            self.hero.ability_action = Some(action);
        }
    }

    fn release_cast(&mut self, action: &AbilityAction, cast: QueuedCast) {
        self.hero.mana -= self.hero.definition.abilities[cast.index].mana;
        self.hero.ability_states[cast.index].cooldown = cast.rank.cooldown;
        let power = cast.rank.power;
        let ability = action.id;
        let direction = action.direction;
        let planar = || {
            direction
                .with_y(0.0)
                .try_normalize()
                .unwrap_or(self.hero.facing)
        };
        self.events.push(SimEvent::AbilityReleased(ability));
        match ability {
            AbilityId::BrannShoulderCharge | AbilityId::SableSidestep => {
                let forward = planar();
                let direction = if ability == AbilityId::SableSidestep {
                    forward.cross(Vec3::Y)
                } else {
                    forward
                };
                let map = self.map;
                let start = self.hero.position;
                let end =
                    map.move_capsule(start, direction * 3.0 * power, false, self.anchor.is_open());
                self.hero.position = end;
                if ability == AbilityId::BrannShoulderCharge {
                    self.strike_hostile_units(45.0 * power, |target| {
                        brann::charge_hits(map, start, end, target)
                    });
                }
                self.events.push(SimEvent::Dash);
            }
            AbilityId::BrannAnchorSweep => {
                let map = self.map;
                let origin = self.hero.position;
                let aim = planar();
                self.strike_hostile_units(76.0 * power, |target| {
                    brann::sweep_hits(map, origin, aim, target)
                });
            }
            AbilityId::BrannShockwave => {
                self.shockwaves.push(Shockwave::new(
                    self.hero.position,
                    power,
                    self.hero.combatant(),
                ));
                self.events.push(SimEvent::ShockwaveReleased);
            }
            AbilityId::BrannGuardStance | AbilityId::IoneShield => {
                self.hero.statuses.push(StatusEffect::Shield {
                    amount: self.hero.definition.health * 0.18 * power,
                    remaining: 2.5,
                });
                self.events.push(SimEvent::ShieldApplied);
            }
            AbilityId::SablePiercingShot => {
                let mut bolt = Bolt::basic(&self.hero, direction);
                bolt.damage *= 1.65 * power;
                bolt.speed = 38.0;
                bolt.effect = BoltEffect::Pierce {
                    hit_heroes: Vec::new(),
                    hit_minions: Vec::new(),
                };
                self.bolts.push(bolt);
            }
            AbilityId::SableSnaringLine => {
                let mut bolt = Bolt::basic(&self.hero, direction);
                bolt.damage *= 0.7 * power;
                bolt.effect = BoltEffect::Snare(2.0 * power);
                self.bolts.push(bolt);
            }
            AbilityId::SableVolley => {
                for angle in [-0.24_f32, -0.12, 0.0, 0.12, 0.24] {
                    let direction = glam::Quat::from_rotation_y(angle) * direction;
                    let mut bolt = Bolt::basic(&self.hero, direction);
                    bolt.damage *= 0.85 * power;
                    self.bolts.push(bolt);
                }
            }
            AbilityId::IoneArcingOrb => {
                let center = action.ground.expect("the orb has a ground target").center;
                let arc = OrbArc::new(self.hero.position, center);
                self.bolts.push(Bolt::arcing_orb(&self.hero, arc, power));
            }
            AbilityId::IoneGroundSlow | AbilityId::IoneStormZone => {
                let center = action.ground.expect("the zone has a ground target").center;
                let kind = if ability == AbilityId::IoneStormZone {
                    ZoneKind::Storm
                } else {
                    ZoneKind::GroundSlow
                };
                self.zones
                    .push(PlacedZone::new(kind, center, power, self.hero.combatant()));
                self.events.push(SimEvent::ZoneCreated);
            }
        }
    }
}
