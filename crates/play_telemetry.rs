use std::{sync::OnceLock, time::SystemTime};

use crosswinds_sim::{
    AbilityId, AbilityRejection, BossPitPhase, Combatant, DeliveryZoneTransition,
    ExpressDashTransition, KestralTransition, MatchOutcome, PassiveTriggerKind, ScreenTransition,
    SimEvent, Team, TerrainImpulseSource, TerrainImpulseTransition, WindRibbonTransition,
};
use gotel::{
    opentelemetry::{
        Context, KeyValue,
        metrics::{Counter, Histogram},
        trace::{SpanKind, Status, TraceContextExt},
    },
    process::Span,
};

fn span(name: &'static str, parent: &Context) -> Span {
    Span::at(name, SpanKind::Internal, parent, SystemTime::now())
}

pub(crate) fn match_event(event: &SimEvent, time: f32, parent: impl FnOnce() -> Context) {
    // These can happen on every shot, so aggregate locally rather than exporting
    // a span or log for every projectile on the gameplay thread.
    if let SimEvent::ImpactMark { target, .. } = event {
        static MARKS: OnceLock<Counter<u64>> = OnceLock::new();
        let target = match target {
            crosswinds_sim::ImpactMarkTarget::Body(_) => "body",
            crosswinds_sim::ImpactMarkTarget::Movable(_) => "movable",
            crosswinds_sim::ImpactMarkTarget::Terrain(_) => "terrain",
            crosswinds_sim::ImpactMarkTarget::Core(_) => "core",
            crosswinds_sim::ImpactMarkTarget::Banner(_) => "banner",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            MARKS
                .get_or_init(|| meter.u64_counter("game.impact_marks").build())
                .add(1, &[KeyValue::new("target.kind", target)]);
        }
        return;
    }
    if let SimEvent::CampCleared {
        camp,
        kind,
        killer_team,
        stolen,
        ..
    } = event
    {
        static CLEARS: OnceLock<Counter<u64>> = OnceLock::new();
        static STEALS: OnceLock<Counter<u64>> = OnceLock::new();
        let kind_label = kind.telemetry_name();
        let team_label = team_name(*killer_team);
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CLEARS
                .get_or_init(|| meter.u64_counter("jungle.camp_cleared").build())
                .add(
                    1,
                    &[
                        KeyValue::new("camp.kind", kind_label),
                        KeyValue::new("game.team", team_label),
                        KeyValue::new("jungle.stolen", *stolen),
                    ],
                );
            if *stolen {
                STEALS
                    .get_or_init(|| meter.u64_counter("jungle.camp_steals").build())
                    .add(
                        1,
                        &[
                            KeyValue::new("camp.kind", kind_label),
                            KeyValue::new("game.team", team_label),
                        ],
                    );
            }
        }
        let operation = span("jungle.camp_cleared", &parent());
        operation.attribute("camp.id", i64::from(camp.0));
        operation.attribute("camp.kind", kind_label);
        operation.attribute("game.team", team_label);
        operation.attribute("jungle.stolen", *stolen);
        operation.attribute("game.time_seconds", f64::from(time));
        let _guard = operation.context().attach();
        bevy_log::info!(
            name: "jungle.camp_cleared",
            camp_kind = kind_label,
            team = team_label,
            stolen = *stolen,
            "jungle.camp_cleared"
        );
        operation.finish(if *stolen { "stolen" } else { "cleared" }, None);
        return;
    }
    if let SimEvent::CampBuffGranted {
        team,
        kind,
        transferred,
        ..
    } = event
    {
        static BUFFS: OnceLock<Counter<u64>> = OnceLock::new();
        let buff_label = kind.telemetry_name();
        let team_label = team_name(*team);
        if let Some(meter) = gotel::process::meter("crosswinds") {
            BUFFS
                .get_or_init(|| meter.u64_counter("jungle.buff_granted").build())
                .add(
                    1,
                    &[
                        KeyValue::new("buff.kind", buff_label),
                        KeyValue::new("game.team", team_label),
                        KeyValue::new("buff.transferred", *transferred),
                    ],
                );
        }
        let operation = span("jungle.buff_granted", &parent());
        operation.attribute("buff.kind", buff_label);
        operation.attribute("game.team", team_label);
        operation.attribute("buff.transferred", *transferred);
        operation.attribute("game.time_seconds", f64::from(time));
        let _guard = operation.context().attach();
        bevy_log::info!(
            name: "jungle.buff_granted",
            buff_kind = buff_label,
            team = team_label,
            transferred = *transferred,
            "jungle.buff_granted"
        );
        operation.finish(
            if *transferred {
                "transferred"
            } else {
                "granted"
            },
            None,
        );
        return;
    }
    if let SimEvent::CrowdControlApplied { kind, .. } = event {
        static APPLIED: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            APPLIED
                .get_or_init(|| meter.u64_counter("combat.cc_applied").build())
                .add(1, &[KeyValue::new("cc.kind", kind.telemetry_name())]);
        }
        return;
    }
    if let SimEvent::CrowdControlCleansed {
        filter, removed, ..
    } = event
    {
        static CLEANSED: OnceLock<Counter<u64>> = OnceLock::new();
        if *removed > 0
            && let Some(meter) = gotel::process::meter("crosswinds")
        {
            CLEANSED
                .get_or_init(|| meter.u64_counter("combat.cc_cleansed").build())
                .add(
                    *removed as u64,
                    &[KeyValue::new("cc.filter", filter.telemetry_name())],
                );
        }
        return;
    }
    if let SimEvent::ImpactFeedback { friendly, .. } = event {
        static FEEDBACK: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            FEEDBACK
                .get_or_init(|| meter.u64_counter("game.impact_feedback").build())
                .add(
                    1,
                    &[KeyValue::new(
                        "relation",
                        if *friendly { "friendly" } else { "hostile" },
                    )],
                );
        }
        return;
    }
    if let SimEvent::PriorityParcel { transition, .. } = event {
        let state = match transition {
            crosswinds_sim::DeliveryTransition::Ready => "ready",
            crosswinds_sim::DeliveryTransition::Fired => "fired",
            crosswinds_sim::DeliveryTransition::Hit => "hit",
            crosswinds_sim::DeliveryTransition::Ricochet => "ricochet",
            crosswinds_sim::DeliveryTransition::Reset => "reset",
        };
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.priority_parcel_changes").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.priority_parcel", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.priority_parcel", state, "game.priority_parcel");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::ContestedPush(transition) = event {
        let state = match transition {
            crosswinds_sim::ContestedPushTransition::Started => "started",
            crosswinds_sim::ContestedPushTransition::Blocked => "blocked",
            crosswinds_sim::ContestedPushTransition::Resumed => "resumed",
            crosswinds_sim::ContestedPushTransition::Ended => "ended",
            crosswinds_sim::ContestedPushTransition::Cancelled => "cancelled",
        };
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.contested_push_changes").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.contested_push", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.contested_push", state, "game.contested_push");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::BushVisibility { hidden } = event {
        let state = if *hidden { "hidden" } else { "visible" };
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.bush_visibility_changes").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.bush_visibility", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.bush_visibility", state, "game.bush_visibility");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::MinionMovableMode { enabled } = event {
        let state = if *enabled { "enabled" } else { "disabled" };
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| {
                    meter
                        .u64_counter("game.minion_movable_mode_changes")
                        .build()
                })
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.minion_movable_mode", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.minion_movable_mode", state, "game.minion_movable_mode");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::DeliveryZone(transition) = event {
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        let state = match transition {
            DeliveryZoneTransition::Created => "created",
            DeliveryZoneTransition::Replaced => "replaced",
            DeliveryZoneTransition::Expired => "expired",
            DeliveryZoneTransition::Destroyed => "destroyed",
            DeliveryZoneTransition::GustStarted => "gust_started",
            DeliveryZoneTransition::GustFinished => "gust_finished",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.delivery_zone_changes").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.delivery_zone", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.delivery_zone", state, "game.delivery_zone");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::PassiveTriggered { kind, .. } = event {
        static TRIGGERS: OnceLock<Counter<u64>> = OnceLock::new();
        let name = match kind {
            PassiveTriggerKind::BrannBallastReady => "brann_ballast_ready",
            PassiveTriggerKind::BrannAnchorSlam => "brann_anchor_slam",
            PassiveTriggerKind::SableTwinRigArmed => "sable_twin_rig_armed",
            PassiveTriggerKind::SableTwinRigFired => "sable_twin_rig_fired",
            PassiveTriggerKind::SableTailwind => "sable_tailwind",
            PassiveTriggerKind::IoneArcFlash => "ione_arc_flash",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            TRIGGERS
                .get_or_init(|| meter.u64_counter("game.passive_triggers").build())
                .add(1, &[KeyValue::new("passive.kind", name)]);
        }
        let operation = span("game.passive_trigger", &parent());
        operation.attribute("passive.kind", name);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.passive_trigger", passive = name, "game.passive_trigger");
        operation.finish(name, None);
        return;
    }
    if let SimEvent::Kestral(transition) = event {
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        let state = match transition {
            KestralTransition::AmbushPrimed => "ambush_primed",
            KestralTransition::BelayZipStarted => "belay_zip_started",
            KestralTransition::BelayVaulted => "belay_vaulted",
            KestralTransition::BelayYankedCover => "belay_yanked_cover",
            KestralTransition::BelayClashed => "belay_clashed",
            KestralTransition::CrossCutWallSpark => "cross_cut_wall_spark",
            KestralTransition::LeewardCoverVault => "leeward_cover_vault",
            KestralTransition::LeewardBushSlip => "leeward_bush_slip",
            KestralTransition::MooringPlanted => "mooring_planted",
            KestralTransition::MooringLineSnapped => "mooring_line_snapped",
            KestralTransition::MooringTethered => "mooring_tethered",
            KestralTransition::MooringDestroyed => "mooring_destroyed",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.kestral_transitions").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.kestral", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.kestral", state, "game.kestral");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::TerrainImpulse(transition, source) = event {
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        let state = match transition {
            TerrainImpulseTransition::Started => "started",
            TerrainImpulseTransition::Completed => "completed",
            TerrainImpulseTransition::Blocked => "blocked",
            TerrainImpulseTransition::Cancelled => "cancelled",
        };
        let source = match source {
            TerrainImpulseSource::Ability(crosswinds_sim::AbilityId::PipExpressRoute) => {
                "express_route"
            }
            TerrainImpulseSource::Ability(crosswinds_sim::AbilityId::PipParcelPost) => {
                "parcel_post"
            }
            TerrainImpulseSource::Ability(crosswinds_sim::AbilityId::PipGrandOpening) => {
                "grand_opening"
            }
            TerrainImpulseSource::Ability(crosswinds_sim::AbilityId::KestralBelayLine) => {
                "belay_line"
            }
            TerrainImpulseSource::Ability(_) => "ability",
            TerrainImpulseSource::BodyInteraction => "body_interaction",
            TerrainImpulseSource::Environment => "environment",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.terrain_impulse_changes").build())
                .add(
                    1,
                    &[
                        KeyValue::new("state", state),
                        KeyValue::new("source", source),
                    ],
                );
        }
        let operation = span("game.terrain_impulse", &parent());
        operation.attribute("state", state);
        operation.attribute("source", source);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.terrain_impulse", state, source, "game.terrain_impulse");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::ExpressDash(transition) = event {
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        let state = match transition {
            ExpressDashTransition::Started => "started",
            ExpressDashTransition::Completed => "completed",
            ExpressDashTransition::Blocked => "blocked",
            ExpressDashTransition::Cancelled => "cancelled",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.express_dash_changes").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.express_dash", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.express_dash", state, "game.express_dash");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::WindRibbon(transition) = event {
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        let state = match transition {
            WindRibbonTransition::Created => "created",
            WindRibbonTransition::Activated => "activated",
            WindRibbonTransition::Expired => "expired",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.wind_ribbon_changes").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.wind_ribbon", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.wind_ribbon", state, "game.wind_ribbon");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::FoldingScreen(transition) = event {
        static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
        let state = match transition {
            ScreenTransition::Deployed => "deployed",
            ScreenTransition::Opened => "opened",
            ScreenTransition::Blocked => "blocked",
            ScreenTransition::Recalled => "recalled",
            ScreenTransition::Replaced => "replaced",
            ScreenTransition::RecallContested => "recall_contested",
            ScreenTransition::Expired => "expired",
            ScreenTransition::Destroyed => "destroyed",
            ScreenTransition::Empowered => "empowered",
            ScreenTransition::EmpowermentEnded => "empowerment_ended",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            CHANGES
                .get_or_init(|| meter.u64_counter("game.folding_screen_changes").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("game.folding_screen", &parent());
        operation.attribute("state", state);
        let _guard = operation.context().attach();
        bevy_log::info!(name: "game.folding_screen", state, "game.folding_screen");
        operation.finish(state, None);
        return;
    }
    if let SimEvent::WindLiftUsed {
        vent_id,
        elevation_delta,
        ..
    } = event
    {
        static USES: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            USES.get_or_init(|| meter.u64_counter("wind_lift.uses").build())
                .add(
                    1,
                    &[KeyValue::new("wind_lift.vent_id", i64::from(*vent_id))],
                );
        }
        let operation = span("wind_lift.used", &parent());
        operation.attribute("wind_lift.vent_id", i64::from(*vent_id));
        operation.attribute("wind_lift.elevation_delta", f64::from(*elevation_delta));
        let _guard = operation.context().attach();
        bevy_log::info!(
            name: "wind_lift.used",
            vent_id = *vent_id,
            elevation_delta = *elevation_delta,
            "wind_lift.used"
        );
        operation.finish("used", None);
        return;
    }
    if let SimEvent::DualBridgeOverride { active, duration_s } = event {
        static OVERRIDES: OnceLock<Counter<u64>> = OnceLock::new();
        let state = if *active { "opened" } else { "closed" };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            OVERRIDES
                .get_or_init(|| meter.u64_counter("bridge.dual_overrides").build())
                .add(1, &[KeyValue::new("state", state)]);
        }
        let operation = span("bridge.dual_override", &parent());
        operation.attribute("state", state);
        operation.attribute("bridge.duration_seconds", f64::from(*duration_s));
        let _guard = operation.context().attach();
        bevy_log::info!(
            name: "bridge.dual_override",
            state,
            duration_s = *duration_s,
            "bridge.dual_override"
        );
        operation.finish(state, None);
        return;
    }
    if let SimEvent::BreachGatePushed { gate_id } = event {
        static GATE_PUSHES: OnceLock<Counter<u64>> = OnceLock::new();
        if let Some(meter) = gotel::process::meter("crosswinds") {
            GATE_PUSHES
                .get_or_init(|| meter.u64_counter("breach_gate.pushes").build())
                .add(1, &[KeyValue::new("gate.id", i64::from(*gate_id))]);
        }
        let operation = span("breach_gate.pushed", &parent());
        operation.attribute("gate.id", i64::from(*gate_id));
        let _guard = operation.context().attach();
        bevy_log::info!(
            name: "breach_gate.pushed",
            gate_id = *gate_id,
            "breach_gate.pushed"
        );
        operation.finish("pushed", None);
        return;
    }
    if let SimEvent::BossPitEvolved { phase } = event {
        static EVOLUTIONS: OnceLock<Counter<u64>> = OnceLock::new();
        let phase_name = match phase {
            BossPitPhase::SquallHerald => "squall_herald",
            BossPitPhase::TempestLeviathan => "tempest_leviathan",
        };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            EVOLUTIONS
                .get_or_init(|| meter.u64_counter("boss_pit.evolutions").build())
                .add(1, &[KeyValue::new("phase", phase_name)]);
        }
        let operation = span("boss_pit.evolved", &parent());
        operation.attribute("phase", phase_name);
        operation.attribute("game.time_seconds", f64::from(time));
        let _guard = operation.context().attach();
        bevy_log::info!(name: "boss_pit.evolved", phase = phase_name, "boss_pit.evolved");
        operation.finish(phase_name, None);
        return;
    }
    if let SimEvent::BossPitBargeSummoned { team } = event {
        static BARGES: OnceLock<Counter<u64>> = OnceLock::new();
        let team_str = team_name(*team);
        if let Some(meter) = gotel::process::meter("crosswinds") {
            BARGES
                .get_or_init(|| meter.u64_counter("boss_pit.barge_summons").build())
                .add(1, &[KeyValue::new("game.team", team_str)]);
        }
        let operation = span("boss_pit.barge_summoned", &parent());
        operation.attribute("game.team", team_str);
        operation.attribute("game.time_seconds", f64::from(time));
        let _guard = operation.context().attach();
        bevy_log::info!(
            name: "boss_pit.barge_summoned",
            team = team_str,
            "boss_pit.barge_summoned"
        );
        operation.finish("summoned", None);
        return;
    }
    if let SimEvent::TerrainPushStarted { one_way } = event {
        static PUSHES: OnceLock<Counter<u64>> = OnceLock::new();
        let kind = if *one_way { "one_way" } else { "free" };
        if let Some(meter) = gotel::process::meter("crosswinds") {
            PUSHES
                .get_or_init(|| meter.u64_counter("terrain.pushes").build())
                .add(1, &[KeyValue::new("terrain.kind", kind)]);
        }
        let operation = span("game.terrain_push", &parent());
        operation.attribute("terrain.kind", kind);
        operation.finish("started", None);
        return;
    }
    let cast = match *event {
        SimEvent::CastStarted { ability, .. } => Some((ability, "started", None, None)),
        SimEvent::AbilityCost {
            ability, windup_s, ..
        } => Some((ability, "released", Some(windup_s), None)),
        SimEvent::AbilityCanceled(ability) => Some((ability, "cancelled", None, None)),
        SimEvent::AbilityLocked(ability) => {
            Some((ability, "rejected", None, Some("ability.locked")))
        }
        SimEvent::InvalidPlacement(ability) => {
            Some((ability, "rejected", None, Some("ability.placement")))
        }
        SimEvent::AbilityRejected { ability, reason } => Some((
            ability,
            "rejected",
            None,
            Some(match reason {
                AbilityRejection::Cooldown => "ability.cooldown",
                AbilityRejection::Mana => "ability.mana",
                AbilityRejection::CrowdControlled => "ability.crowd_controlled",
            }),
        )),
        _ => None,
    };
    if let Some((ability, outcome, windup, reason)) = cast {
        let operation = span("game.ability", &parent());
        operation.attribute("ability.name", ability_name(ability));
        operation.attribute("game.time_seconds", f64::from(time));
        if let Some(reason) = reason {
            operation.attribute("ability.reason", reason);
        }
        if let Some(windup) = windup {
            operation.attribute("ability.windup_seconds", f64::from(windup));
        }
        record_ability(ability, outcome, windup);
        operation.finish(outcome, None);
        return;
    }
    let tower_attack = match *event {
        SimEvent::AttackCanceled {
            source: Combatant::Tower { team, .. },
        } => Some((team, "canceled")),
        SimEvent::Damage(hit) => match (hit.source, hit.target) {
            (Combatant::Tower { team, .. }, Combatant::Hero { .. }) => Some((team, "hit")),
            _ => None,
        },
        _ => None,
    };
    if let Some((team, outcome)) = tower_attack {
        let operation = span("game.tower_attack", &parent());
        operation.attribute("game.team", team_name(team));
        operation.attribute("game.time_seconds", f64::from(time));
        operation.finish(outcome, None);
        return;
    }

    let (objective, stage, team) = match event {
        SimEvent::AnchorOpened => ("anchor", "opened", None),
        SimEvent::AnchorCaptured(team) => ("anchor", "captured", Some(*team)),
        SimEvent::AnchorClosed => ("anchor", "closed", None),
        SimEvent::Death(death) => match death.victim {
            Combatant::Tower { team, .. } => ("tower", "destroyed", Some(team)),
            _ => return,
        },
        _ => return,
    };
    let operation = span("game.objective", &parent());
    operation.attribute("game.objective", objective);
    operation.attribute("game.time_seconds", f64::from(time));
    if let Some(team) = team {
        operation.attribute("game.team", team_name(team));
    }
    operation.finish(stage, None);
}

fn record_ability(ability: AbilityId, outcome: &'static str, windup: Option<f32>) {
    static EVENTS: OnceLock<Counter<u64>> = OnceLock::new();
    static WINDUP: OnceLock<Histogram<f64>> = OnceLock::new();
    let Some(meter) = gotel::process::meter("crosswinds") else {
        return;
    };
    let attributes = [
        KeyValue::new("ability.name", ability_name(ability)),
        KeyValue::new("outcome", outcome),
    ];
    EVENTS
        .get_or_init(|| meter.u64_counter("ability.events").build())
        .add(1, &attributes);
    if let Some(windup) = windup {
        WINDUP
            .get_or_init(|| {
                meter
                    .f64_histogram("ability.windup")
                    .with_boundaries(vec![0.05, 0.1, 0.2, 0.35, 0.5, 0.75, 1.0])
                    .with_unit("s")
                    .build()
            })
            .record(f64::from(windup), &attributes);
    }
}

fn ability_name(ability: AbilityId) -> &'static str {
    ability.meta().telemetry_name
}

pub(crate) fn result(outcome: MatchOutcome, time: f32, parent: &Context) {
    let winner = match outcome {
        MatchOutcome::TideVictory => Team::Tide,
        MatchOutcome::GaleVictory => Team::Gale,
        MatchOutcome::InProgress => return,
    };
    let operation = span("game.result", parent);
    operation.attribute("game.winner", team_name(winner));
    operation.attribute("game.time_seconds", f64::from(time));
    operation.finish("completed", None);
}

fn team_name(team: Team) -> &'static str {
    match team {
        Team::Tide => "tide",
        Team::Gale => "gale",
    }
}

pub(crate) struct ScriptRun {
    operation: Span,
    execution: &'static str,
    failed: bool,
}

impl ScriptRun {
    pub(crate) fn new(execution: &'static str, parent: &Context) -> Self {
        let operation = span("script.run", parent);
        operation.attribute("script.execution", execution);
        Self {
            operation,
            execution,
            failed: false,
        }
    }

    pub(crate) fn started(&self) {
        let operation = span("script.started", &self.context());
        operation.attribute("script.execution", self.execution);
        operation.finish("started", None);
    }

    pub(crate) fn context(&self) -> Context {
        self.operation.context()
    }

    pub(crate) fn report_failure(&mut self, reason: &'static str) {
        if !self.failed {
            self.failed = true;
            self.operation.attribute("error.type", reason);
            let context = self.context();
            context.span().set_status(Status::error(reason));
            let error = span("script.error", &context);
            error.attribute("script.execution", self.execution);
            crate::finish_span!(error, "script.error", "failed", Some(reason));
        }
    }

    pub(crate) fn complete(self) {
        self.finish("completed");
    }

    pub(crate) fn fail(self, reason: &'static str) {
        if self.failed {
            self.finish("failed");
        } else {
            crate::finish_span!(self.operation, "script.run", "failed", Some(reason));
        }
    }

    pub(crate) fn stop(self, outcome: &'static str, reason: &'static str) {
        self.operation.attribute("script.reason", reason);
        self.finish(outcome);
    }

    fn finish(self, outcome: &'static str) {
        self.operation
            .finish(if self.failed { "failed" } else { outcome }, None);
    }
}
