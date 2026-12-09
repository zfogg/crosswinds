use std::time::SystemTime;

use crosswinds_sim::{Combatant, MatchOutcome, SimEvent, Team};
use gotel::{
    opentelemetry::{
        Context,
        trace::{SpanKind, Status, TraceContextExt},
    },
    process::Span,
};

fn span(name: &'static str, parent: &Context) -> Span {
    Span::at(name, SpanKind::Internal, parent, SystemTime::now())
}

pub(crate) fn match_event(event: &SimEvent, time: f32, parent: impl FnOnce() -> Context) {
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
            crate::logging::finish_span!(error, "script.error", "failed", Some(reason));
        }
    }

    pub(crate) fn complete(self) {
        self.finish("completed");
    }

    pub(crate) fn fail(self, reason: &'static str) {
        if self.failed {
            self.finish("failed");
        } else {
            crate::logging::finish_span!(self.operation, "script.run", "failed", Some(reason));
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
