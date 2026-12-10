use glam::Vec3;

use crate::commands::ActionWindup;

use crate::{
    AbilityId, AbilityRank, AbilityRejection, Bolt, BoltEffect, CombatBody, HeroInstanceId,
    MatchOutcome, MatchState, PlacedZone, PlacementPreview, Player, Shockwave, SimEvent,
    StatusEffect, ZoneKind, brann, physics::projectiles::OrbArc,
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
    point: Option<Vec3>,
    pub ground: Option<PlacementPreview>,
    pub clock: crate::commands::WindupClock,
    started_at: f32,
    pub ready_at: f32,
    pub queued: Option<QueuedCast>,
}

impl crate::commands::ActionWindup for AbilityAction {
    fn update_aim(&mut self, direction: Vec3, point: Option<Vec3>) {
        if self.queued.is_some() {
            self.direction = direction;
            self.point = point;
        }
    }

    fn clock(&self) -> &crate::commands::WindupClock {
        &self.clock
    }
    fn clock_mut(&mut self) -> &mut crate::commands::WindupClock {
        &mut self.clock
    }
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
        Self::orb_preview_path_from(self.hero.position, ground)
    }

    pub fn orb_preview_path_from(origin: Vec3, ground: Vec3) -> impl Iterator<Item = Vec3> {
        OrbArc::new(origin, ground).markers()
    }

    pub fn preview_placement(&self, ability: AbilityId, aim: Vec3) -> Option<PlacementPreview> {
        self.preview_placement_for(self.hero.instance, ability, aim)
    }

    pub fn preview_placement_for(
        &self,
        id: HeroInstanceId,
        ability: AbilityId,
        aim: Vec3,
    ) -> Option<PlacementPreview> {
        if !ability.uses_ground_target() {
            return None;
        }
        let hero = self.hero_instance(id)?;
        let (definition, state) = hero
            .abilities()
            .find(|(definition, _)| definition.id == ability)?;
        let rank = state
            .rank
            .checked_sub(1)
            .and_then(|index| definition.ranks.get(index));
        let (center, reachable) = self.placement_contact(hero.position, ability, aim)?;
        let power = rank.map_or(1.0, |rank| rank.power);
        let radius = Self::placement_radius(ability, power);
        Some(PlacementPreview {
            center,
            radius,
            ready: reachable
                && rank.is_some()
                && hero.is_alive()
                && hero.ability_action.is_none()
                && hero.pending_attack.is_none()
                && hero.mana >= definition.mana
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
        self.cast_view_for(self.hero.instance, seconds_before_tick)
    }

    pub fn cast_view_for(&self, id: HeroInstanceId, seconds_before_tick: f32) -> Option<CastView> {
        let hero = self.hero_instance(id)?;
        if let Some(cast) = hero.replica_cast {
            return Some(cast);
        }
        let action = hero.ability_action.as_ref()?;
        let index = hero.ability_index(action.id)?;
        let definition = &hero.definition.abilities[index];
        let now = self.time - seconds_before_tick.max(0.0);
        let windup = !action.released(-seconds_before_tick.max(0.0));
        let pose = if windup {
            action.progress(-seconds_before_tick.max(0.0))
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

    fn placement_contact(
        &self,
        origin: Vec3,
        ability: AbilityId,
        aim: Vec3,
    ) -> Option<(Vec3, bool)> {
        let bridge = self.shortcut_active();
        let center = self.map.ground_point(aim, bridge)?;
        let in_range = center.distance_squared(origin) <= 16.5 * 16.5;
        let clear = in_range
            && if ability == AbilityId::IoneArcingOrb {
                OrbArc::new(origin, center).terrain_clear(&self.map, bridge)
            } else {
                self.map
                    .sphere_cast_in_match(
                        origin.to_array(),
                        (center + Vec3::Y * 0.2).to_array(),
                        0.05,
                        bridge,
                    )
                    .is_none()
            };
        Some((center, clear))
    }

    pub fn cast(&mut self, ability: AbilityId) -> bool {
        self.cast_for(self.hero.instance, ability)
    }

    pub(crate) fn cast_for(&mut self, id: HeroInstanceId, ability: AbilityId) -> bool {
        let Some(hero) = self.hero_instance(id) else {
            return false;
        };
        let Some(index) = hero.ability_index(ability) else {
            return false;
        };
        let busy = self.outcome != MatchOutcome::InProgress
            || !hero.is_alive()
            || hero.ability_action.is_some()
            || hero.pending_attack.is_some();
        self.events.push(SimEvent::AbilityAttempt(ability));
        if busy {
            return false;
        }
        let hero = self.hero_instance(id).expect("active caster");
        let definition = &hero.definition.abilities[index];
        let state = &hero.ability_states[index];
        let Some(&rank) = state
            .rank
            .checked_sub(1)
            .and_then(|rank| definition.ranks.get(rank))
        else {
            self.events.push(SimEvent::AbilityLocked(ability));
            return false;
        };
        if state.cooldown > 0.0 {
            self.events.push(SimEvent::AbilityRejected {
                ability,
                reason: AbilityRejection::Cooldown,
            });
            return false;
        }
        if hero.mana < definition.mana {
            self.events.push(SimEvent::NotEnoughMana);
            self.events.push(SimEvent::AbilityRejected {
                ability,
                reason: AbilityRejection::Mana,
            });
            return false;
        }
        let ground = if ability.uses_ground_target() {
            let aim = hero
                .aim_position
                .unwrap_or(hero.position + hero.aim_direction * 12.0);
            let Some((point, true)) = self.placement_contact(hero.position, ability, aim) else {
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
        let direction = hero.aim_direction;
        let release_at = self.time + definition.windup;
        let action = AbilityAction {
            id: ability,
            direction,
            point: hero.aim_position,
            ground,
            clock: crate::commands::WindupClock::new(definition.windup),
            started_at: self.time,
            ready_at: release_at + definition.recovery,
            queued: Some(QueuedCast { index, rank }),
        };
        self.hero_instance_mut(id)
            .expect("active caster")
            .ability_action = Some(action);
        self.events.push(SimEvent::AbilityStarted(ability));
        self.events.push(SimEvent::CastStarted {
            caster: id,
            ability,
        });
        true
    }

    pub(crate) fn advance_cast_for(&mut self, id: HeroInstanceId, dt: f32) {
        let hero = self.hero_instance_mut(id).expect("active caster");
        let Some(mut action) = hero.ability_action.take() else {
            return;
        };
        let ability = action.id;
        if !hero.is_alive() {
            if action.queued.is_some() {
                self.events.push(SimEvent::AbilityCanceled(ability));
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: false,
                });
            }
            return;
        }
        let position = hero.position;
        if action.queued.is_some()
            && let Some(placement) = &mut action.ground
        {
            let target = action.point.unwrap_or(position + action.direction * 12.0);
            if let Some((center, clear)) = self.placement_contact(position, ability, target) {
                placement.center = center;
                placement.ready = clear;
            } else {
                placement.ready = false;
            }
        }
        if !action.advance(dt) {
            self.hero_instance_mut(id)
                .expect("active caster")
                .ability_action = Some(action);
            return;
        }
        if let Some(cast) = action.queued.take() {
            let hero = self.hero_instance(id).expect("active caster");
            let definition = &hero.definition.abilities[cast.index];
            if hero.mana < definition.mana {
                self.events.push(SimEvent::NotEnoughMana);
                self.events.push(SimEvent::AbilityRejected {
                    ability,
                    reason: AbilityRejection::Mana,
                });
                self.events.push(SimEvent::AbilityCanceled(ability));
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: false,
                });
                return;
            }
            if action.ground.is_some_and(|placement| !placement.ready) {
                self.events.push(SimEvent::InvalidPlacement(ability));
                self.events.push(SimEvent::AbilityCanceled(ability));
                self.events.push(SimEvent::CastEnded {
                    caster: id,
                    ability,
                    released: false,
                });
                return;
            }
            action.ready_at = self.time + definition.recovery;
            self.release_cast(id, &action, cast);
        }
        if self.time < action.ready_at {
            self.hero_instance_mut(id)
                .expect("active caster")
                .ability_action = Some(action);
        }
    }

    fn release_cast(&mut self, id: HeroInstanceId, action: &AbilityAction, cast: QueuedCast) {
        let hero = self.hero_instance_mut(id).expect("active caster");
        let mana = hero.definition.abilities[cast.index].mana;
        hero.mana -= mana;
        hero.ability_states[cast.index].cooldown = cast.rank.cooldown;
        let origin = hero.position;
        let facing = hero.facing;
        let killer = hero.combatant();
        let power = cast.rank.power;
        let ability = action.id;
        let direction = action.direction;
        let planar = || direction.with_y(0.0).try_normalize().unwrap_or(facing);
        self.events.push(SimEvent::AbilityReleased(ability));
        self.events.push(SimEvent::AbilityCost {
            ability,
            mana,
            windup_s: self.time - action.started_at,
        });
        self.events.push(SimEvent::CastEnded {
            caster: id,
            ability,
            released: true,
        });
        match ability {
            AbilityId::BrannShoulderCharge | AbilityId::SableSidestep => {
                let forward = planar();
                let direction = if ability == AbilityId::SableSidestep {
                    forward.cross(Vec3::Y)
                } else {
                    forward
                };
                let terrain = self.map.clone();
                let map = &*terrain;
                let start = origin;
                let interaction = if ability == AbilityId::SableSidestep {
                    crate::physics::locomotion::BodyInteraction::PassThrough
                } else {
                    crate::physics::locomotion::BodyInteraction::Block
                };
                let end = self.hero_motion(
                    self.hero_instance(id).expect("active caster"),
                    direction * 3.0 * power,
                    false,
                    interaction,
                );
                self.hero_instance_mut(id).expect("active caster").position = end;
                if ability == AbilityId::BrannShoulderCharge {
                    self.strike_hostile_units(killer, ability, 45.0 * power, |target| {
                        brann::charge_hits(map, start, end + direction * 0.02, target)
                    });
                }
                self.events.push(SimEvent::Dash);
                self.events.push(SimEvent::AbilityDash {
                    ability,
                    distance: start.distance(end),
                });
            }
            AbilityId::BrannAnchorSweep => {
                let terrain = self.map.clone();
                let map = &*terrain;
                let aim = planar();
                self.strike_hostile_units(killer, ability, 76.0 * power, |target| {
                    brann::sweep_hits(map, origin, aim, target)
                });
            }
            AbilityId::BrannShockwave => {
                self.shockwaves.push(Shockwave::new(origin, power, killer));
                self.events.push(SimEvent::ShockwaveReleased);
            }
            AbilityId::BrannGuardStance | AbilityId::IoneShield => {
                let hero = self.hero_instance_mut(id).expect("active caster");
                let amount = hero.definition.health * 0.18 * power;
                hero.statuses.push(StatusEffect::Shield {
                    amount,
                    remaining: 2.5,
                });
                self.events.push(SimEvent::ShieldApplied);
                self.events
                    .push(SimEvent::AbilityShield { ability, amount });
            }
            AbilityId::SablePiercingShot => {
                let direction = Bolt::direction_to(origin, action.point, direction);
                let mut bolt =
                    Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
                bolt.damage *= 1.65 * power;
                bolt.ability = Some(ability);
                bolt.speed = 38.0;
                bolt.effect = BoltEffect::Pierce {
                    hit_heroes: Vec::new(),
                    hit_minions: Vec::new(),
                };
                self.bolts.push(bolt);
            }
            AbilityId::SableSnaringLine => {
                let direction = Bolt::direction_to(origin, action.point, direction);
                let mut bolt =
                    Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
                bolt.damage *= 0.7 * power;
                bolt.ability = Some(ability);
                bolt.effect = BoltEffect::Snare(2.0 * power);
                self.bolts.push(bolt);
            }
            AbilityId::SableVolley => {
                let direction = Bolt::direction_to(origin, action.point, direction);
                for angle in [-0.24_f32, -0.12, 0.0, 0.12, 0.24] {
                    let direction = glam::Quat::from_rotation_y(angle) * direction;
                    let mut bolt =
                        Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
                    bolt.damage *= 0.85 * power;
                    bolt.ability = Some(ability);
                    self.bolts.push(bolt);
                }
            }
            AbilityId::IoneArcingOrb => {
                let center = action.ground.expect("the orb has a ground target").center;
                let arc = OrbArc::new(origin, center);
                let mut bolt =
                    Bolt::arcing_orb(self.hero_instance(id).expect("active caster"), arc, power);
                bolt.ability = Some(ability);
                self.bolts.push(bolt);
            }
            AbilityId::IoneGroundSlow | AbilityId::IoneStormZone => {
                let center = action.ground.expect("the zone has a ground target").center;
                let kind = if ability == AbilityId::IoneStormZone {
                    ZoneKind::Storm
                } else {
                    ZoneKind::GroundSlow
                };
                self.zones
                    .push(PlacedZone::new(kind, center, power, killer));
                self.events.push(SimEvent::ZoneCreated);
            }
        }
    }
}
