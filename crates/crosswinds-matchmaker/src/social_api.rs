use std::{
    sync::{Arc, OnceLock},
    time::Instant,
};

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use crosswinds_matchmaker::{accounts, auth_api, social, storage};
use crosswinds_protocol::{
    social::{SocialAction, SocialState},
    spectator::{SpectatorTicket, SpectatorTicketRequest},
};
use gotel::{
    opentelemetry::{KeyValue, metrics::Counter},
    process::Span,
};

use crate::{ApiResult, Service, TraceHeaders, database_error, db, valid_regions};

async fn player(
    service: &Service,
    headers: &HeaderMap,
) -> Result<uuid::Uuid, (StatusCode, &'static str)> {
    let unauthorized = (StatusCode::UNAUTHORIZED, "Sign in to use Friends & Party");
    let token = auth_api::bearer(headers).ok_or(unauthorized)?;
    accounts::authenticate(&service.pool, token, storage::now())
        .await
        .map_err(database_error)?
        .map(|account| account.id)
        .ok_or(unauthorized)
}

pub(super) async fn status(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
) -> ApiResult<SocialState> {
    let player = player(&service, &headers).await?;
    let presence = Span::start("social.presence");
    let started = Instant::now();
    match social::observe_presence(&service.pool, player).await {
        Ok(true) => finish(presence, started, "leadership", "transferred", None),
        Ok(false) => presence.finish("ok", None),
        Err(error) => {
            finish(presence, started, "leadership", "failed", Some("db.query"));
            return Err(database_error(error));
        }
    }
    db("social.read", social::view(&service.pool, player))
        .await
        .map(Json)
        .map_err(database_error)
}

fn finish(
    span: Span,
    started: Instant,
    action: &'static str,
    outcome: &'static str,
    error: Option<&'static str>,
) {
    static ACTIONS: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        ACTIONS
            .get_or_init(|| meter.u64_counter("social.actions").build())
            .add(
                1,
                &[
                    KeyValue::new("social.action", action),
                    KeyValue::new("outcome", outcome),
                ],
            );
    }
    let _guard = span.context().attach();
    log::info!(target: "crosswinds.social", "party action={} outcome={} elapsed_ms={}", action, outcome, started.elapsed().as_millis());
    span.finish(outcome, error);
}

pub(super) async fn update(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    Json(mut action): Json<SocialAction>,
) -> ApiResult<SocialState> {
    let player = player(&service, &headers).await?;
    let operation = Span::start("social.action");
    let started = Instant::now();
    let action_name = match &action {
        SocialAction::Report { .. } => "report",
        SocialAction::Mute { .. } => "mute",
        SocialAction::RequestFriend { .. }
        | SocialAction::AcceptFriend { .. }
        | SocialAction::RemoveFriend { .. } => "friendship",
        SocialAction::CreateParty
        | SocialAction::Leave
        | SocialAction::RemoveMember { .. }
        | SocialAction::Promote { .. } => "membership",
        SocialAction::Invite { .. }
        | SocialAction::AcceptInvite { .. }
        | SocialAction::DeclineInvite { .. } => "invitation",
        SocialAction::Claim { .. } | SocialAction::SwapWithBench { .. } => "role",
        SocialAction::StartCheck => "check",
        SocialAction::StartCoop => "coop_check",
        SocialAction::SendMessage { .. } => "chat_send",
        SocialAction::ReportMessage { .. } => "chat_report",
        SocialAction::SetChatBlock { .. } => "chat_block",
        SocialAction::Ready { .. } => "ready",
        SocialAction::CancelCheck { .. } => "cancel",
        SocialAction::Launch { .. } => "launch",
    };
    operation.attribute("social.action", action_name);
    if let SocialAction::Ready { preferences, .. } = &mut action {
        preferences.primary = None;
        preferences.secondary = None;
        preferences.party = None;
        if !valid_regions(&service, preferences) {
            finish(
                operation,
                started,
                action_name,
                "rejected",
                Some("social.region"),
            );
            return Err((
                StatusCode::BAD_REQUEST,
                "No Campaign region meets your ping limit",
            ));
        }
    }
    let admission = TraceHeaders::from_context(&operation.context());
    let result = social::apply(&service.pool, player, action, admission.traceparent()).await;
    match result {
        Ok(()) => {
            let outcome = if action_name == "cancel" {
                "cancelled"
            } else {
                "ok"
            };
            if matches!(action_name, "membership" | "invitation" | "chat_block") {
                service.voice.membership_changed();
            }
            finish(operation, started, action_name, outcome, None);
        }
        Err(social::Error::FriendLimit) => {
            finish(
                operation,
                started,
                action_name,
                "rejected",
                Some("social.friend_limit"),
            );
            return Err((
                StatusCode::CONFLICT,
                "The friend list is full. Each player can have up to 256 friends.",
            ));
        }
        Err(social::Error::Conflict) => {
            finish(
                operation,
                started,
                action_name,
                "rejected",
                Some("social.conflict"),
            );
            return Err((StatusCode::CONFLICT, "That action is unavailable."));
        }
        Err(social::Error::Database(error)) => {
            finish(operation, started, action_name, "failed", Some("db.query"));
            return Err(database_error(error));
        }
    }
    db("social.read", social::view(&service.pool, player))
        .await
        .map(Json)
        .map_err(database_error)
}

pub(super) async fn spectate(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    Json(request): Json<SpectatorTicketRequest>,
) -> ApiResult<SpectatorTicket> {
    let viewer = player(&service, &headers).await?;
    let span = Span::start("social.spectate_ticket");
    let started = Instant::now();
    match social::issue_spectator_ticket(&service.pool, viewer, &request.match_id).await {
        Ok(ticket) => {
            let policy = match ticket.policy {
                crosswinds_protocol::social::SpectatePolicy::Live => "live",
                crosswinds_protocol::social::SpectatePolicy::Delayed => "delayed",
                crosswinds_protocol::social::SpectatePolicy::Disabled => "disabled",
            };
            span.attribute("spectator.policy", policy);
            finish(span, started, "spectate_ticket", "ok", None);
            Ok(Json(ticket))
        }
        Err(social::Error::Conflict) => {
            finish(
                span,
                started,
                "spectate_ticket",
                "rejected",
                Some("social.spectate_unavailable"),
            );
            Err((
                StatusCode::CONFLICT,
                "That friend match is not available to spectate.",
            ))
        }
        Err(social::Error::FriendLimit) => {
            finish(
                span,
                started,
                "spectate_ticket",
                "rejected",
                Some("social.conflict"),
            );
            Err((StatusCode::CONFLICT, "That action is unavailable."))
        }
        Err(social::Error::Database(error)) => {
            finish(span, started, "spectate_ticket", "failed", Some("db.query"));
            Err(database_error(error))
        }
    }
}
