//! Smite-style Active Relics dispatched via static trait objects (`RelicBehavior`),
//! mirroring `HeroKit` in `crates/crosswinds-sim/src/skills/hero_kit.rs`.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    ChannelInterrupt, CleanseFilter, CombatBody, CrowdControllable, HeroInstanceId, HeroState,
    MatchState, Player, SimEvent, StatusEffect,
};

/// Duration of CC immunity granted after cleansing with `PurifyCharm`.
pub const PURIFY_IMMUNITY_SECONDS: f32 = 1.25;
/// Maximum blink distance in meters for `StormBlink`.
pub const STORM_BLINK_RANGE: f32 = 7.5;
/// Combat lockout duration (seconds since taking damage) that blocks `StormBlink`.
pub const STORM_BLINK_COMBAT_LOCKOUT_SECONDS: f32 = 3.0;
/// Duration of stasis / damage immunity granted by `AegisBell`.
pub const AEGIS_STASIS_DURATION_SECONDS: f32 = 2.0;
/// Detection radius in meters for `StormLantern`.
pub const STORM_LANTERN_RADIUS: f32 = 14.0;
/// Reveal duration in seconds applied to nearby enemy heroes by `StormLantern`.
pub const STORM_LANTERN_REVEAL_SECONDS: f32 = 5.0;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub enum RelicId {
    /// Cleanse all CC + 1.25s CC immunity (#41).
    PurifyCharm,
    /// Short-range instant dash (blocked if damaged in last 3s).
    StormBlink,
    /// Brief stasis / damage immunity (cannot move, attack, or cast).
    AegisBell,
    /// Reveals nearby bushes & enemies within radius (#43).
    StormLantern,
}

impl RelicId {
    pub const ALL: [Self; 4] = [
        Self::PurifyCharm,
        Self::StormBlink,
        Self::AegisBell,
        Self::StormLantern,
    ];

    pub fn behavior(self) -> &'static dyn RelicBehavior {
        static PURIFY: PurifyCharmRelic = PurifyCharmRelic;
        static BLINK: StormBlinkRelic = StormBlinkRelic;
        static AEGIS: AegisBellRelic = AegisBellRelic;
        static LANTERN: StormLanternRelic = StormLanternRelic;
        match self {
            Self::PurifyCharm => &PURIFY,
            Self::StormBlink => &BLINK,
            Self::AegisBell => &AEGIS,
            Self::StormLantern => &LANTERN,
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::PurifyCharm => "PUR",
            Self::StormBlink => "BLK",
            Self::AegisBell => "AEG",
            Self::StormLantern => "LNT",
        }
    }

    /// Bounded telemetry label suitable for OTLP attributes (`relic.id`).
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::PurifyCharm => "purify_charm",
            Self::StormBlink => "storm_blink",
            Self::AegisBell => "aegis_bell",
            Self::StormLantern => "storm_lantern",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct RelicState {
    pub id: RelicId,
    pub cooldown: f32,
}

impl RelicState {
    pub fn new(id: RelicId) -> Self {
        Self { id, cooldown: 0.0 }
    }

    pub fn is_ready(&self) -> bool {
        self.cooldown <= 0.0
    }
}

/// Read-only context checked before activating a relic.
pub struct RelicContext<'a> {
    pub hero: &'a HeroState,
    pub state: &'a MatchState,
}

/// Authoritative execution context passed to [`RelicBehavior::activate`].
pub struct RelicExecution<'a> {
    pub hero_id: HeroInstanceId,
    pub state: &'a mut MatchState,
}

pub trait RelicBehavior: Sync {
    fn id(&self) -> RelicId;
    fn name(&self) -> &'static str;
    fn tooltip(&self) -> &'static str;
    fn cooldown(&self) -> f32;
    fn can_activate(&self, ctx: &RelicContext<'_>) -> bool;
    fn activate(&self, ctx: &mut RelicExecution<'_>) -> bool;
}

struct PurifyCharmRelic;

impl RelicBehavior for PurifyCharmRelic {
    fn id(&self) -> RelicId {
        RelicId::PurifyCharm
    }

    fn name(&self) -> &'static str {
        "Purify Charm"
    }

    fn tooltip(&self) -> &'static str {
        "Cleanse all crowd control and gain 1.25s CC immunity."
    }

    fn cooldown(&self) -> f32 {
        120.0
    }

    fn can_activate(&self, ctx: &RelicContext<'_>) -> bool {
        // Purify is explicitly usable while stunned, rooted, silenced, or slowed.
        ctx.hero.is_alive() && !ctx.hero.in_stasis()
    }

    fn activate(&self, ctx: &mut RelicExecution<'_>) -> bool {
        ctx.state.cleanse_hero(ctx.hero_id, CleanseFilter::AllCc);
        if let Some(hero) = ctx.state.hero_instance_mut(ctx.hero_id) {
            hero.grant_cc_immunity(PURIFY_IMMUNITY_SECONDS);
            true
        } else {
            false
        }
    }
}

struct StormBlinkRelic;

impl RelicBehavior for StormBlinkRelic {
    fn id(&self) -> RelicId {
        RelicId::StormBlink
    }

    fn name(&self) -> &'static str {
        "Storm Blink"
    }

    fn tooltip(&self) -> &'static str {
        "Instantly blink forward up to 7.5m. Blocked for 3s after taking damage."
    }

    fn cooldown(&self) -> f32 {
        90.0
    }

    fn can_activate(&self, ctx: &RelicContext<'_>) -> bool {
        let cc = ctx.hero.cc_mask();
        ctx.hero.is_alive()
            && !ctx.hero.in_stasis()
            && !cc.blocks_movement()
            && ctx.hero.cover_ride.is_none()
            && !ctx.hero.damaged_recently()
            && !ctx.state.is_express_dashing(ctx.hero.instance)
    }

    fn activate(&self, ctx: &mut RelicExecution<'_>) -> bool {
        let (direction, landed) = {
            let Some(hero) = ctx.state.hero_instance(ctx.hero_id) else {
                return false;
            };
            let direction = hero
                .aim_direction()
                .with_y(0.0)
                .try_normalize()
                .or_else(|| hero.facing.with_y(0.0).try_normalize())
                .unwrap_or(Vec3::NEG_Z);
            let step = direction * STORM_BLINK_RANGE;
            let landed = ctx.state.hero_motion(
                hero,
                step,
                false,
                crate::physics::locomotion::BodyInteraction::PassThrough,
            );
            (direction, landed)
        };
        let Some(hero) = ctx.state.hero_instance_mut(ctx.hero_id) else {
            return false;
        };
        if let Some(kind) = hero.interrupt_channel(ChannelInterrupt::Moved) {
            ctx.state.events.push(SimEvent::ChannelInterrupted {
                hero: ctx.hero_id,
                kind,
                reason: ChannelInterrupt::Moved,
            });
        }
        if let Some(hero) = ctx.state.hero_instance_mut(ctx.hero_id) {
            hero.position = landed;
            hero.previous_position = landed;
            hero.face(direction);
            true
        } else {
            false
        }
    }
}

struct AegisBellRelic;

impl RelicBehavior for AegisBellRelic {
    fn id(&self) -> RelicId {
        RelicId::AegisBell
    }

    fn name(&self) -> &'static str {
        "Aegis Bell"
    }

    fn tooltip(&self) -> &'static str {
        "Enter 2.0s stasis: immune to all damage and CC, unable to move or act."
    }

    fn cooldown(&self) -> f32 {
        120.0
    }

    fn can_activate(&self, ctx: &RelicContext<'_>) -> bool {
        let cc = ctx.hero.cc_mask();
        ctx.hero.is_alive()
            && !ctx.hero.in_stasis()
            && !cc.blocks_casts()
            && !ctx.state.is_express_dashing(ctx.hero.instance)
    }

    fn activate(&self, ctx: &mut RelicExecution<'_>) -> bool {
        let Some(hero) = ctx.state.hero_instance_mut(ctx.hero_id) else {
            return false;
        };
        let interrupted_channel = hero.interrupt_channel(ChannelInterrupt::AttackOrCast);
        let canceled_attack = hero.pending_attack.take().map(|_| hero.combatant());
        let canceled_cast = hero.ability_action.take().map(|cast| cast.id);
        hero.enter_stasis(AEGIS_STASIS_DURATION_SECONDS);
        hero.grant_cc_immunity(AEGIS_STASIS_DURATION_SECONDS);

        if let Some(kind) = interrupted_channel {
            ctx.state.events.push(SimEvent::ChannelInterrupted {
                hero: ctx.hero_id,
                kind,
                reason: ChannelInterrupt::AttackOrCast,
            });
        }
        if let Some(source) = canceled_attack {
            ctx.state.events.push(SimEvent::AttackCanceled { source });
        }
        if let Some(ability) = canceled_cast {
            ctx.state.events.push(SimEvent::AbilityCanceled(ability));
            ctx.state.events.push(SimEvent::CastEnded {
                caster: ctx.hero_id,
                ability,
                released: false,
            });
        }
        true
    }
}

struct StormLanternRelic;

impl RelicBehavior for StormLanternRelic {
    fn id(&self) -> RelicId {
        RelicId::StormLantern
    }

    fn name(&self) -> &'static str {
        "Storm Lantern"
    }

    fn tooltip(&self) -> &'static str {
        "Reveal nearby bushes and enemy heroes within 14m for 5.0s."
    }

    fn cooldown(&self) -> f32 {
        75.0
    }

    fn can_activate(&self, ctx: &RelicContext<'_>) -> bool {
        let cc = ctx.hero.cc_mask();
        ctx.hero.is_alive() && !ctx.hero.in_stasis() && !cc.blocks_attacks()
    }

    fn activate(&self, ctx: &mut RelicExecution<'_>) -> bool {
        let Some(caster) = ctx.state.hero_instance(ctx.hero_id) else {
            return false;
        };
        let origin = caster.position;
        let caster_team = caster.team;
        let radius_sq = STORM_LANTERN_RADIUS * STORM_LANTERN_RADIUS;
        for enemy in ctx.state.heroes_mut() {
            if enemy.team != caster_team
                && enemy.is_alive()
                && enemy.position.distance_squared(origin) <= radius_sq
            {
                if let Some(existing) = enemy.statuses.iter_mut().find(|status| {
                    matches!(status, StatusEffect::Revealed { to, .. } if *to == caster_team)
                }) {
                    if let StatusEffect::Revealed { remaining, .. } = existing {
                        *remaining = remaining.max(STORM_LANTERN_REVEAL_SECONDS);
                    }
                } else {
                    enemy.statuses.push(StatusEffect::Revealed {
                        to: caster_team,
                        remaining: STORM_LANTERN_REVEAL_SECONDS,
                    });
                }
            }
        }
        true
    }
}
