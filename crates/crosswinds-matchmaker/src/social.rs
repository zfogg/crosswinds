use crosswinds_protocol::{
    matchmaking::QueueEntry,
    social::{
        FRIEND_LIMIT, FriendMatch, Party, PartyMember, PartyMessage, SocialAction, SocialPlayer,
        SocialState, SpectatePolicy,
    },
    spectator::SpectatorTicket,
};
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{db::ladder::begin_repeatable_read_only_transaction, db::social as q, storage};

type Tx<'a> = Transaction<'a, Postgres>;
const PRESENCE_SECONDS: i64 = 45;

#[derive(Debug)]
pub enum Error {
    Conflict,
    FriendLimit,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(sqlx::FromRow)]
struct Lobby {
    id: Uuid,
    leader: Uuid,
    active_check: Option<Uuid>,
    coop_check: bool,
    check_expires: Option<i64>,
    last_launch: Option<Uuid>,
    queue_ticket: Option<Uuid>,
}

impl Lobby {
    fn check(&self) -> Option<Uuid> {
        self.active_check.filter(|_| {
            self.check_expires
                .is_some_and(|deadline| deadline > storage::now())
        })
    }
}

async fn lobby(tx: &mut Tx<'_>, player: Uuid) -> sqlx::Result<Option<Lobby>> {
    q::get_social_lobby_for_player(&mut **tx, player)
        .await
        .map(|row| {
            row.map(|row| Lobby {
                id: row.id,
                leader: row.leader,
                active_check: row.active_check,
                coop_check: row.coop_check,
                check_expires: row.check_expires,
                last_launch: row.last_launch,
                queue_ticket: row.queue_ticket,
            })
        })
}

fn profile(name: String, tag: i64) -> SocialPlayer {
    let tag = format!("{tag:06}");
    SocialPlayer {
        handle: format!("{name}#{tag}"),
        tag,
    }
}

/// A connected party member can inherit leadership after the leader's presence lease expires.
pub async fn observe_presence(pool: &PgPool, player: Uuid) -> sqlx::Result<bool> {
    let now = storage::now();
    q::touch_player_social_presence(pool, now, player).await?;
    q::touch_social_member_presence(pool, now, player).await?;
    let candidate = q::can_promote_party_leader(pool, player, now - PRESENCE_SECONDS).await?;
    if !candidate {
        return Ok(false);
    }
    let mut tx = storage::edit(pool).await?;
    let promoted =
        q::promote_expired_party_leader(&mut *tx, player, now - PRESENCE_SECONDS).await?;
    if let Some(party) = promoted {
        invalidate_check(&mut tx, party).await?;
    }
    tx.commit().await?;
    Ok(promoted.is_some())
}

pub async fn view(pool: &PgPool, player: Uuid) -> sqlx::Result<SocialState> {
    let mut tx = pool.begin().await?;
    begin_repeatable_read_only_transaction(&mut *tx).await?;
    let mut state = SocialState::default();
    let mutes = q::list_player_mutes(&mut *tx, player).await?;
    state.mutes = mutes
        .into_iter()
        .filter_map(|row| {
            Some(crosswinds_protocol::social::PlayerMute {
                tag: format!("{:06}", row.public_tag?),
                text: row.text_muted,
                voice: row.voice_muted,
            })
        })
        .collect();
    let friends = q::list_friends(&mut *tx, player, storage::now() - PRESENCE_SECONDS).await?;
    for row in friends {
        let (Some(name), Some(tag)) = (row.display_name, row.public_tag) else {
            continue;
        };
        let player = profile(name, tag);
        let list = if row.accepted {
            if row.online {
                state.online_friends.push(player.tag.clone());
            }
            &mut state.friends
        } else if row.outgoing {
            &mut state.outgoing_requests
        } else {
            &mut state.incoming_requests
        };
        list.push(player);
    }
    let active_matches = q::list_friend_active_matches(&mut *tx, player).await?;
    for row in active_matches {
        let Some(tag) = row.public_tag else {
            continue;
        };
        state.active_matches.push(FriendMatch {
            tag: format!("{tag:06}"),
            match_id: row.reservation_id.to_string(),
            mode: row
                .mode
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "Campaign".into()),
            hero: row
                .hero
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| "Live match".into()),
            started_at: row.started_at,
            policy: SpectatePolicy::Delayed,
            delay_seconds: 120,
            private_room: false,
        });
    }
    let invites = q::list_social_invites(&mut *tx, player).await?;
    state.invites = invites
        .into_iter()
        .filter_map(|row| Some(profile(row.display_name?, row.public_tag?)))
        .collect();
    state.blocked = q::list_chat_blocked_tags(&mut *tx, player)
        .await?
        .into_iter()
        .flatten()
        .map(|tag| format!("{tag:06}"))
        .collect();
    if let Some(lobby) = lobby(&mut tx, player).await? {
        state.messages = chat_history(&mut tx, lobby.id, player).await?;
        let check = lobby.check();
        let members =
            q::list_party_members(&mut *tx, lobby.leader, lobby.queue_ticket, lobby.id).await?;
        state.party = Some(Party {
            id: lobby.id.to_string(),
            members: members
                .into_iter()
                .filter_map(|row| {
                    Some(PartyMember {
                        player: profile(row.display_name?, row.public_tag?),
                        role: row.slot as u8,
                        leader: row.is_leader,
                        ready: check.is_some() && row.is_ready,
                        queued: row.is_queued,
                    })
                })
                .collect(),
            check: check.map(|check| check.to_string()),
            coop_check: check.is_some() && lobby.coop_check,
            queued: lobby.queue_ticket.is_some(),
        });
    }
    tx.commit().await?;
    Ok(state)
}

fn spectator_signing_key() -> [u8; 32] {
    static KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    *KEY.get_or_init(|| {
        if let Ok(secret) = std::env::var("SPECTATOR_SIGNING_KEY")
            && !secret.is_empty()
        {
            return crosswinds_protocol::spectator::spectator_key_from_secret(&secret);
        }
        let seed = format!("{}-{}", Uuid::new_v4(), Uuid::new_v4());
        crosswinds_protocol::spectator::spectator_key_from_secret(&seed)
    })
}

pub fn sign_spectator_token(match_id: &str, delay_seconds: u32, expires_at: i64) -> String {
    crosswinds_protocol::spectator::sign_spectator_token(
        &spectator_signing_key(),
        match_id,
        delay_seconds,
        expires_at,
    )
}

pub fn verify_spectator_token(token: &str, match_id: &str, now: i64) -> Option<u32> {
    crosswinds_protocol::spectator::verify_spectator_token(
        &spectator_signing_key(),
        token,
        match_id,
        now,
    )
}

/// Validates friendship and active reservation state, returning a signed read-only spectator ticket.
/// Never issues a player seat invitation.
pub async fn issue_spectator_ticket(
    pool: &PgPool,
    viewer: Uuid,
    match_id: &str,
) -> Result<SpectatorTicket, Error> {
    let reservation_id = Uuid::parse_str(match_id).map_err(|_| Error::Conflict)?;
    let row = q::get_spectatable_reservation(pool, reservation_id, viewer).await?;
    let Some(row) = row else {
        return Err(Error::Conflict);
    };
    let Some(port) = row.port else {
        return Err(Error::Conflict);
    };
    let region = row.region;
    let port = u16::try_from(port).map_err(|_| Error::Conflict)?;
    let now = storage::now();
    let delay_seconds = 120;
    let expires_at = now + 300;
    let match_id_str = reservation_id.to_string();
    let token = sign_spectator_token(&match_id_str, delay_seconds, expires_at);
    Ok(SpectatorTicket {
        match_id: match_id_str,
        region,
        port,
        policy: SpectatePolicy::Delayed,
        delay_seconds,
        token,
        expires_at,
    })
}

#[cfg(test)]
mod spectator_token_tests {
    use super::*;

    #[test]
    fn signed_spectator_token_verifies_and_rejects_tamper_or_expiry() {
        let match_id = "11111111-1111-4111-8111-111111111111";
        let now = 1_700_000_000;
        let token = sign_spectator_token(match_id, 120, now + 300);
        assert_eq!(verify_spectator_token(&token, match_id, now), Some(120));
        assert_eq!(verify_spectator_token(&token, "other-match", now), None);
        assert_eq!(verify_spectator_token(&token, match_id, now + 301), None);
        let tampered = format!("{token}0");
        assert_eq!(verify_spectator_token(&tampered, match_id, now), None);
    }
}

async fn chat_history(
    tx: &mut Tx<'_>,
    party: Uuid,
    viewer: Uuid,
) -> sqlx::Result<Vec<PartyMessage>> {
    let rows = q::list_party_chat_history(&mut **tx, viewer, party).await?;
    Ok(rows
        .into_iter()
        .rev()
        .filter_map(|row| {
            Some(PartyMessage {
                id: row.id,
                sender: profile(row.display_name?, row.public_tag?),
                body: row.body,
            })
        })
        .collect())
}

async fn send_chat(tx: &mut Tx<'_>, party: Uuid, player: Uuid, body: &str) -> Result<(), Error> {
    let body = body.trim();
    if !(1..=240).contains(&body.chars().count()) || body.chars().any(char::is_control) {
        return Err(Error::Conflict);
    }
    let inserted = q::insert_party_chat_message(&mut **tx, party, player, body).await?;
    if inserted == 0 {
        return Err(Error::Conflict);
    }
    q::prune_party_chat_messages(&mut **tx, party).await?;
    Ok(())
}

async fn report_chat(
    tx: &mut Tx<'_>,
    party: Uuid,
    player: Uuid,
    message: i64,
) -> Result<(), Error> {
    let report = q::insert_party_chat_report(&mut **tx, player, party, message).await?;
    if report == 0 {
        return Err(Error::Conflict);
    }
    Ok(())
}

async fn target(tx: &mut Tx<'_>, tag: &str) -> Result<Uuid, Error> {
    let tag = tag.parse::<i64>().map_err(|_| Error::Conflict)?;
    q::get_player_id_by_public_tag(&mut **tx, Some(tag))
        .await?
        .ok_or(Error::Conflict)
}

async fn request_friend(tx: &mut Tx<'_>, player: Uuid, handle: &str) -> Result<(), Error> {
    let (name, tag) = handle.trim().rsplit_once('#').ok_or(Error::Conflict)?;
    let other = target(tx, tag).await?;
    let matches = q::player_display_name_matches(&mut **tx, name, other).await?;
    if player == other || !matches {
        return Err(Error::Conflict);
    }
    check_friend_limit(tx, player, other).await?;
    q::insert_friend_request(&mut **tx, player, other).await?;
    Ok(())
}

async fn check_friend_limit(tx: &mut Tx<'_>, first: Uuid, second: Uuid) -> Result<(), Error> {
    // Friendship edits share the advisory transaction lock, so competing
    // accepts cannot both claim the last available slot.
    let full =
        q::is_either_player_at_friend_limit(&mut **tx, first, second, FRIEND_LIMIT as i64).await?;
    if full {
        Err(Error::FriendLimit)
    } else {
        Ok(())
    }
}

async fn change_friend(
    tx: &mut Tx<'_>,
    player: Uuid,
    tag: &str,
    accept: bool,
) -> Result<(), Error> {
    let other = target(tx, tag).await?;
    if accept {
        let accepted = q::get_friendship_accepted_status(&mut **tx, player, other).await?;
        match accepted {
            Some(true) => return Ok(()),
            Some(false) => check_friend_limit(tx, player, other).await?,
            None => return Err(Error::Conflict),
        }
        let changed = q::accept_friendship(&mut **tx, player, other).await?;
        if changed == 0 {
            return Err(Error::Conflict);
        }
    } else {
        q::delete_friendship(&mut **tx, player, other).await?;
        q::delete_invites_between_players(&mut **tx, player, other).await?;
    }
    Ok(())
}

async fn invalidate_check(tx: &mut Tx<'_>, party: Uuid) -> sqlx::Result<()> {
    q::clear_party_check(&mut **tx, party).await?;
    q::clear_party_member_preferences(&mut **tx, party).await?;
    Ok(())
}

async fn add_member(tx: &mut Tx<'_>, party: Uuid, player: Uuid) -> Result<(), Error> {
    let slot = q::find_available_party_slot(&mut **tx, party)
        .await?
        .ok_or(Error::Conflict)?;
    q::insert_party_member(&mut **tx, party, player, slot).await?;
    let peers = q::list_other_party_members(&mut **tx, party, player).await?;
    storage::record_party_join(tx, party, player, &peers, None).await?;
    q::delete_invites_for_player(&mut **tx, player).await?;
    invalidate_check(tx, party).await?;
    Ok(())
}

async fn remove_member(tx: &mut Tx<'_>, party: &Lobby, player: Uuid) -> Result<(), Error> {
    roster_changed(tx, party).await?;
    let result = q::delete_party_member(&mut **tx, party.id, player).await?;
    if result == 0 {
        return Err(Error::Conflict);
    }
    q::delete_invites_by_inviter(&mut **tx, party.id, player).await?;
    if player == party.leader {
        let next = q::get_next_party_leader(&mut **tx, party.id).await?;
        if let Some(next) = next {
            q::set_party_leader(&mut **tx, party.id, next).await?;
        } else {
            q::delete_party(&mut **tx, party.id).await?;
        }
    }
    Ok(())
}

async fn roster_changed(tx: &mut Tx<'_>, party: &Lobby) -> sqlx::Result<()> {
    if let Some(ticket) = party.queue_ticket {
        storage::cancel_social_ticket(tx, ticket).await?;
    }
    invalidate_check(tx, party.id).await
}

async fn swap_with_bench(
    tx: &mut Tx<'_>,
    party: &Lobby,
    player: Uuid,
    role: i16,
) -> Result<(), Error> {
    let occupants = q::list_bench_swap_occupants(&mut **tx, party.id, role).await?;
    let [_, active] = occupants.as_slice() else {
        return Err(Error::Conflict);
    };
    if player != party.leader && player != *active {
        return Err(Error::Conflict);
    }
    roster_changed(tx, party).await?;
    q::swap_party_bench_slots(&mut **tx, role, party.id).await?;
    Ok(())
}

type ReadyPlayer = (Uuid, i16, Option<Json<QueueEntry>>);

fn coop_region(players: &[ReadyPlayer]) -> Option<&str> {
    let first = players.first()?.2.as_ref()?;
    first
        .region_ping_ms
        .keys()
        .filter_map(|region| {
            let worst = players.iter().try_fold(0, |worst, (_, _, entry)| {
                let entry = entry.as_ref()?;
                let ping = *entry.region_ping_ms.get(region)?;
                (ping <= entry.max_ping_ms).then_some(worst.max(ping))
            })?;
            Some((worst, region.as_str()))
        })
        .min()
        .map(|(_, region)| region)
}

async fn launch(
    tx: &mut Tx<'_>,
    party: &Lobby,
    check: Uuid,
    traceparent: Option<&str>,
) -> Result<(), Error> {
    if party.last_launch == Some(check) {
        return Ok(());
    }
    if party.check() != Some(check) || party.queue_ticket.is_some() {
        return Err(Error::Conflict);
    }
    let players: Vec<ReadyPlayer> = q::list_active_party_members_for_launch(&mut **tx, party.id)
        .await?
        .into_iter()
        .map(|row| {
            let entry = row
                .preferences
                .and_then(|json| serde_json::from_value::<QueueEntry>(json.0).ok())
                .map(Json);
            (row.player_id, row.slot, entry)
        })
        .collect();
    let Some(mode) = players
        .first()
        .and_then(|row| row.2.as_ref())
        .map(|entry| entry.mode)
    else {
        return Err(Error::Conflict);
    };
    if players
        .iter()
        .any(|(_, _, preferences)| preferences.as_ref().is_none_or(|entry| entry.mode != mode))
    {
        return Err(Error::Conflict);
    }
    let ids: Vec<_> = players.iter().map(|(id, _, _)| *id).collect();
    let unavailable = q::any_player_in_queue(&mut **tx, &ids).await?;
    if unavailable {
        return Err(Error::Conflict);
    }
    let now = storage::now();
    let region = if party.coop_check {
        Some(coop_region(&players).ok_or(Error::Conflict)?.to_owned())
    } else {
        None
    };
    if let Some(region) = &region {
        q::create_coop_reservation(
            &mut **tx,
            check,
            region,
            now,
            Some(storage::startup_deadline(now)),
        )
        .await?;
    }
    q::create_social_ticket(&mut **tx, check, players.len() as i16, now).await?;
    for (player, slot, preferences) in players {
        let prefs_value = preferences
            .map(|entry| serde_json::to_value(entry.0))
            .transpose()
            .map_err(|_| Error::Conflict)?
            .ok_or(Error::Conflict)?;
        q::insert_social_queue_player(
            &mut **tx,
            player,
            check,
            Json(&prefs_value),
            now,
            Some(slot),
            traceparent,
            region.as_ref().map(|_| check),
            region.as_ref().map(|_| slot - 1),
            region.is_some(),
        )
        .await?;
    }
    invalidate_check(tx, party.id).await?;
    q::mark_party_launched(&mut **tx, Some(check), party.id).await?;
    Ok(())
}

pub async fn apply(
    pool: &PgPool,
    player: Uuid,
    action: SocialAction,
    traceparent: Option<&str>,
) -> Result<(), Error> {
    let mut tx = storage::edit(pool).await?;
    let found = lobby(&mut tx, player).await?;
    match action {
        SocialAction::Report { tag, reason } => {
            use crosswinds_protocol::social::ReportReason;
            let target = target(&mut tx, &tag).await?;
            if target == player {
                return Err(Error::Conflict);
            }
            let reason = match reason {
                ReportReason::Harassment => "harassment",
                ReportReason::Cheating => "cheating",
                ReportReason::InappropriateName => "inappropriate_name",
                ReportReason::Other => "other",
            };
            q::insert_player_report(&mut *tx, player, target, reason).await?;
        }
        SocialAction::Mute {
            tag,
            channel,
            muted,
        } => {
            use crosswinds_protocol::social::MuteChannel;
            let target = target(&mut tx, &tag).await?;
            if target == player {
                return Err(Error::Conflict);
            }
            let text = matches!(channel, MuteChannel::Text).then_some(muted);
            let voice = matches!(channel, MuteChannel::Voice).then_some(muted);
            q::upsert_player_mute(&mut *tx, player, target, text, voice).await?;
            q::delete_empty_player_mute(&mut *tx, player, target).await?;
        }
        SocialAction::RequestFriend { handle } => request_friend(&mut tx, player, &handle).await?,
        SocialAction::AcceptFriend { tag } => change_friend(&mut tx, player, &tag, true).await?,
        SocialAction::RemoveFriend { tag } => change_friend(&mut tx, player, &tag, false).await?,
        SocialAction::SetChatBlock { tag, blocked } => {
            let other = target(&mut tx, &tag).await?;
            if player == other {
                return Err(Error::Conflict);
            }
            if blocked {
                q::insert_chat_block(&mut *tx, player, other).await?;
            } else {
                q::delete_chat_block(&mut *tx, player, other).await?;
            }
        }
        SocialAction::CreateParty if found.is_none() => {
            let party = Uuid::new_v4();
            q::create_social_party(&mut *tx, party, player).await?;
            add_member(&mut tx, party, player).await?;
        }
        SocialAction::AcceptInvite { ref tag } | SocialAction::DeclineInvite { ref tag } => {
            let other = target(&mut tx, tag).await?;
            let invited = q::consume_social_invite(&mut *tx, player, other).await?;
            let party = invited.ok_or(Error::Conflict)?;
            if matches!(action, SocialAction::AcceptInvite { .. }) {
                if found.is_some() {
                    return Err(Error::Conflict);
                }
                let invited_lobby = lobby(&mut tx, other)
                    .await?
                    .filter(|lobby| lobby.id == party)
                    .ok_or(Error::Conflict)?;
                roster_changed(&mut tx, &invited_lobby).await?;
                add_member(&mut tx, party, player).await?;
            }
        }
        action => {
            party_action(
                &mut tx,
                found.ok_or(Error::Conflict)?,
                player,
                action,
                traceparent,
            )
            .await?
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn party_action(
    tx: &mut Tx<'_>,
    party: Lobby,
    player: Uuid,
    action: SocialAction,
    traceparent: Option<&str>,
) -> Result<(), Error> {
    let leader = player == party.leader;
    match action {
        SocialAction::SendMessage { party_id, body }
            if Uuid::parse_str(&party_id).ok() == Some(party.id) =>
        {
            send_chat(tx, party.id, player, &body).await?;
        }
        SocialAction::ReportMessage { id } => report_chat(tx, party.id, player, id).await?,
        SocialAction::Leave => remove_member(tx, &party, player).await?,
        SocialAction::RemoveMember { tag } if leader => {
            let other = target(tx, &tag).await?;
            if other == player {
                return Err(Error::Conflict);
            }
            remove_member(tx, &party, other).await?;
        }
        SocialAction::Promote { tag } if leader => {
            let other = target(tx, &tag).await?;
            let changed = q::promote_party_member_if_in_party(&mut **tx, other, party.id).await?;
            if changed == 0 {
                return Err(Error::Conflict);
            }
            invalidate_check(tx, party.id).await?;
        }
        SocialAction::Invite { tag } if leader => {
            let other = target(tx, &tag).await?;
            let accepted = q::are_players_accepted_friends(&mut **tx, player, other).await?;
            if !accepted || lobby(tx, other).await?.is_some() {
                return Err(Error::Conflict);
            }
            q::upsert_social_invite(&mut **tx, party.id, other, player).await?;
        }
        SocialAction::Claim { role } if role <= 5 => {
            let role = i16::from(role);
            let current = q::get_social_member_slot(&mut **tx, player).await?;
            if current == role {
                return Ok(());
            }
            let available = q::is_party_slot_available(&mut **tx, party.id, role).await?;
            if !available {
                return Err(Error::Conflict);
            }
            roster_changed(tx, &party).await?;
            q::set_social_member_slot(&mut **tx, role, player).await?;
        }
        SocialAction::SwapWithBench { role } if (1..=5).contains(&role) => {
            swap_with_bench(tx, &party, player, i16::from(role)).await?;
        }
        SocialAction::StartCheck | SocialAction::StartCoop
            if leader && party.queue_ticket.is_none() && party.check().is_none() =>
        {
            invalidate_check(tx, party.id).await?;
            q::start_party_ready_check(
                &mut **tx,
                Some(Uuid::new_v4()),
                Some(storage::now() + 60),
                matches!(action, SocialAction::StartCoop),
                party.id,
            )
            .await?;
        }
        SocialAction::Ready { check, preferences }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let value = serde_json::to_value(preferences).map_err(|_| Error::Conflict)?;
            let changed =
                q::set_social_member_ready_preferences(&mut **tx, Some(Json(&value)), player)
                    .await?;
            if changed == 0 {
                return Err(Error::Conflict);
            }
        }
        SocialAction::CancelCheck { check }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let active = q::is_social_member_active_slot(&mut **tx, player).await?;
            if !active && !leader {
                return Err(Error::Conflict);
            }
            invalidate_check(tx, party.id).await?;
        }
        SocialAction::Launch { check } if leader => {
            launch(
                tx,
                &party,
                Uuid::parse_str(&check).map_err(|_| Error::Conflict)?,
                traceparent,
            )
            .await?;
        }
        _ => return Err(Error::Conflict),
    }
    Ok(())
}
