use bevy::{color::Mix, prelude::*};
use crosswinds_sim::{
    AbilityId, AbilityState, CombatBody, Combatant, CrowdControllable, HeroInstanceId, MatchState,
    Player, ZoneKind,
};
use gotel::{
    opentelemetry::{KeyValue, metrics::Histogram},
    process::Span,
};

use super::{AbilityCard, CARD};
use crate::{Game, script::ScriptSeats};

const PULSE_SECONDS: f64 = 0.32;
const PULSE_FADE_IN_SECONDS: f64 = 0.05;
const ACTIVE_FILL: Color = Color::srgb(0.115, 0.31, 0.285);
const ACTIVE_EDGE: Color = Color::srgb(0.36, 0.81, 0.69);
const PULSE_FILL: Color = Color::srgb(0.31, 0.26, 0.115);
const PULSE_EDGE: Color = Color::srgb(0.99, 0.72, 0.34);
const MUTED_FILL: Color = Color::srgb(0.055, 0.068, 0.082);
const MUTED_EDGE: Color = Color::srgb(0.68, 0.28, 0.42);
const FEEDBACK_SPAN: &str = "hud.skill.feedback";

pub(super) trait SustainedSkill {
    /// None indicates a skill with no persistent HUD state.
    fn active_in(self, game: &MatchState, hero: &dyn Player) -> Option<bool>;
}

impl SustainedSkill for AbilityId {
    fn active_in(self, game: &MatchState, hero: &dyn Player) -> Option<bool> {
        let kind = match self {
            Self::BrannGuardStance | Self::IoneShield => {
                return Some(hero.is_alive() && hero.shield_amount() > 0.0);
            }
            Self::PipFoldaway => {
                return Some(
                    hero.is_alive()
                        && game.pushable_walls().iter().any(|wall| {
                            wall.folding_screen().is_some_and(|screen| {
                                screen.owner == hero.instance_id().0
                                    && screen.phase != crosswinds_sim::ScreenPhase::Folding
                            })
                        }),
                );
            }
            Self::IoneGroundSlow => ZoneKind::GroundSlow,
            Self::IoneStormZone => ZoneKind::Storm,
            Self::VesperDampeningSquall => ZoneKind::DampeningSquall,
            Self::BrannShoulderCharge
            | Self::BrannAnchorSweep
            | Self::BrannShockwave
            | Self::SablePiercingShot
            | Self::SableSidestep
            | Self::SableSnaringLine
            | Self::SableVolley
            | Self::IoneArcingOrb
            | Self::VesperTollingBolt
            | Self::VesperGaleRepulse => return None,
            Self::PipExpressRoute | Self::PipParcelPost => return None,
            Self::PipGrandOpening => {
                return Some(
                    game.delivery_zones()
                        .iter()
                        .any(|zone| zone.owner == hero.instance_id()),
                );
            }
            Self::KestralBelayLine | Self::KestralCrossCut | Self::KestralLeewardVault => {
                return None;
            }
            Self::KestralTempestMooring => {
                return Some(
                    game.tempest_moorings()
                        .iter()
                        .any(|zone| zone.owner == hero.instance_id() && zone.is_active()),
                );
            }
            Self::VesperEyeOfTheBell => {
                return Some(
                    game.sanctuary_zones()
                        .iter()
                        .any(|zone| zone.owner == hero.instance_id() && zone.is_active()),
                );
            }
        };
        Some(game.zones().iter().any(|zone| {
            zone.kind == kind
                && zone.remaining > 0.0
                && matches!(zone.owner, Combatant::Hero { id, .. } if id == hero.instance_id())
        }))
    }
}

trait InstantSkill {
    fn released_since(&self, previous_cooldown: f32) -> bool;
}

impl InstantSkill for AbilityState {
    fn released_since(&self, previous_cooldown: f32) -> bool {
        // Release is the only operation that raises cooldown. The online HUD receives
        // it in authoritative snapshots, independently of the predicted cast pose.
        self.rank > 0 && self.cooldown > previous_cooldown
    }
}

#[derive(Component, Default)]
pub(super) struct AbilityFeedback {
    skill: Option<(HeroInstanceId, AbilityId)>,
    cooldown: f32,
    active_glow: f32,
    effect: Option<Effect>,
}

struct Effect {
    kind: &'static str,
    started: f64,
    span: Option<Span>,
}

#[derive(Resource)]
pub(super) struct FeedbackMetrics(Option<Histogram<f64>>);

impl Default for FeedbackMetrics {
    fn default() -> Self {
        Self(gotel::process::meter("crosswinds").map(|meter| {
            meter
                .f64_histogram("hud.skill.feedback.duration")
                .with_unit("ms")
                .build()
        }))
    }
}

impl Effect {
    fn start(kind: &'static str, started: f64) -> Self {
        let span = gotel::process::application().map(|_| {
            let span = Span::start(FEEDBACK_SPAN);
            span.attribute("feedback.kind", kind);
            span
        });
        Self {
            kind,
            started,
            span,
        }
    }

    fn finish(self, now: f64, outcome: &'static str, metrics: &FeedbackMetrics) {
        let duration_ms = (now - self.started) * 1000.0;
        if let Some(histogram) = &metrics.0 {
            histogram.record(
                duration_ms,
                &[
                    KeyValue::new("feedback.kind", self.kind),
                    KeyValue::new("outcome", outcome),
                ],
            );
        }
        let _guard = self.span.as_ref().map(|span| span.context().attach());
        info!(
            name: FEEDBACK_SPAN,
            { feedback.kind = self.kind, outcome, duration_ms },
            "Skill HUD feedback ended"
        );
        if let Some(span) = self.span {
            span.finish(outcome, None);
        }
    }
}

impl AbilityFeedback {
    fn reset(&mut self, now: f64, metrics: &FeedbackMetrics) {
        if let Some(effect) = self.effect.take() {
            effect.finish(now, "interrupted", metrics);
        }
        *self = Self::default();
    }

    fn sample(
        &mut self,
        state: &AbilityState,
        active: Option<bool>,
        now: f64,
        delta: f32,
        metrics: &FeedbackMetrics,
    ) -> (Color, Color) {
        let released = state.released_since(self.cooldown);
        self.cooldown = state.cooldown;
        if let Some(active) = active {
            if active && self.effect.is_none() {
                self.effect = Some(Effect::start("sustained", now));
            } else if !active && let Some(effect) = self.effect.take() {
                effect.finish(now, "completed", metrics);
            }
            let target = if active { 1.0 } else { 0.0 };
            let response = if active { 22.0 } else { 30.0 };
            self.active_glow = target + (self.active_glow - target) * (-response * delta).exp();
            if (self.active_glow - target).abs() < 0.01 {
                self.active_glow = target;
            }
            return (
                CARD.mix(&ACTIVE_FILL, self.active_glow),
                ACTIVE_EDGE.with_alpha(self.active_glow),
            );
        }

        if released {
            if let Some(effect) = self.effect.take() {
                effect.finish(now, "interrupted", metrics);
            }
            self.effect = Some(Effect::start("instant", now));
        }
        if let Some(effect) = &self.effect {
            let elapsed = now - effect.started;
            if elapsed < PULSE_SECONDS {
                let progress = if elapsed < PULSE_FADE_IN_SECONDS {
                    elapsed / PULSE_FADE_IN_SECONDS
                } else {
                    (PULSE_SECONDS - elapsed) / (PULSE_SECONDS - PULSE_FADE_IN_SECONDS)
                } as f32;
                // Zero slope at the start, peak, and end keeps the two fades continuous.
                let glow = progress * progress * (3.0 - 2.0 * progress);
                return (CARD.mix(&PULSE_FILL, glow), PULSE_EDGE.with_alpha(glow));
            }
            if let Some(effect) = self.effect.take() {
                effect.finish(now, "completed", metrics);
            }
        }
        (CARD, PULSE_EDGE.with_alpha(0.0))
    }
}

pub(super) fn animate(
    game: Res<Game>,
    seats: Option<Res<ScriptSeats>>,
    time: Res<Time<Real>>,
    metrics: Res<FeedbackMetrics>,
    mut last_game_time: Local<f32>,
    mut cards: Query<(
        &AbilityCard,
        &mut AbilityFeedback,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    let game = &game.0;
    let hero = seats
        .as_ref()
        .map_or(&game.hero, |seats| seats.controlled(game));
    let cc = hero.cc_mask();
    let now = time.elapsed_secs_f64();
    let rewound = game.time < *last_game_time;
    *last_game_time = game.time;
    for (card, mut feedback, mut fill, mut border) in &mut cards {
        let (color, edge) = if let Some((definition, state)) = hero.abilities().nth(card.0) {
            let skill = Some((hero.instance, definition.id));
            if rewound || feedback.skill != skill {
                feedback.reset(now, &metrics);
                feedback.skill = skill;
                feedback.cooldown = state.cooldown;
            }
            let (base_color, base_edge) = feedback.sample(
                state,
                definition.id.active_in(game, hero),
                now,
                time.delta_secs(),
                &metrics,
            );
            if hero.is_alive() && cc.blocks_casts() && state.rank > 0 {
                (MUTED_FILL, MUTED_EDGE)
            } else {
                (base_color, base_edge)
            }
        } else {
            feedback.reset(now, &metrics);
            (CARD, Color::NONE)
        };
        fill.set_if_neq(BackgroundColor(color));
        border.set_if_neq(BorderColor::all(edge));
    }
}

pub(super) fn clear(
    time: Res<Time<Real>>,
    metrics: Res<FeedbackMetrics>,
    mut cards: Query<&mut AbilityFeedback>,
) {
    for mut feedback in &mut cards {
        feedback.reset(time.elapsed_secs_f64(), &metrics);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::{HeroId, MATCH_TICK_SECONDS};

    #[test]
    fn instant_feedback_waits_for_release_and_pulses_only_once() {
        let mut game = MatchState::new(HeroId::Sable);
        let ability = AbilityId::SableSidestep;
        assert!(game.apply_command(crosswinds_sim::MatchCommand::RankUp { ability }));
        let metrics = FeedbackMetrics(None);
        let mut feedback = AbilityFeedback::default();
        let mut sample = |game: &MatchState, now| {
            let (_, state) = game
                .hero
                .abilities()
                .find(|(a, _)| a.id == ability)
                .unwrap();
            feedback
                .sample(state, None, now, 1.0 / 60.0, &metrics)
                .1
                .alpha()
        };

        assert!(game.cast(ability));
        assert_eq!(sample(&game, 0.0), 0.0);
        assert!(!game.cast(ability));
        for _ in 0..60 {
            game.tick(MATCH_TICK_SECONDS);
            if game
                .events
                .contains(&crosswinds_sim::SimEvent::AbilityReleased(ability))
            {
                break;
            }
        }
        assert_eq!(sample(&game, 1.0), 0.0);
        let rising = sample(&game, 1.025);
        let peak = sample(&game, 1.05);
        assert!(rising > 0.0 && rising < peak);
        assert!((peak - 1.0).abs() < f32::EPSILON);
        let falling = sample(&game, 1.15);
        let near_end = sample(&game, 1.30);
        assert!(falling < peak && near_end < falling && near_end > 0.0);
        assert_eq!(sample(&game, 1.4), 0.0);
        assert!(!game.cast(ability));
        assert_eq!(sample(&game, 1.5), 0.0);
    }

    #[test]
    fn sustained_feedback_tracks_the_real_shield_instead_of_the_cooldown() {
        let mut game = MatchState::new(HeroId::Brann);
        let ability = AbilityId::BrannGuardStance;
        assert!(game.apply_command(crosswinds_sim::MatchCommand::RankUp { ability }));
        let metrics = FeedbackMetrics(None);
        let mut feedback = AbilityFeedback::default();
        let mut sample = |game: &MatchState, now, delta| {
            let (_, state) = game
                .hero
                .abilities()
                .find(|(a, _)| a.id == ability)
                .unwrap();
            feedback
                .sample(
                    state,
                    ability.active_in(game, &game.hero),
                    now,
                    delta,
                    &metrics,
                )
                .0
        };

        assert!(game.cast(ability));
        assert_eq!(sample(&game, 0.0, 0.0), CARD);
        for _ in 0..60 {
            game.tick(MATCH_TICK_SECONDS);
            if ability.active_in(&game, &game.hero) == Some(true) {
                break;
            }
        }
        let rising = sample(&game, 0.25, 1.0 / 60.0);
        assert_ne!(rising, CARD);
        assert_ne!(rising, ACTIVE_FILL);
        assert_eq!(sample(&game, 0.5, 0.25), ACTIVE_FILL);
        assert_eq!(sample(&game, 1.5, 1.0), ACTIVE_FILL);
        game.hero.statuses.clear();
        let falling = sample(&game, 1.52, 1.0 / 60.0);
        assert_ne!(falling, ACTIVE_FILL);
        assert_ne!(falling, CARD);
        assert_eq!(sample(&game, 1.7, 0.18), CARD);
        assert!(
            game.hero
                .abilities()
                .any(|(a, state)| a.id == ability && state.cooldown > 0.0)
        );
    }
}
