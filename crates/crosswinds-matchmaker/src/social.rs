use crosswinds_db::{
    queries::{ladder as ladder_q, social as q},
    tokio_postgres::types::Json,
};
use crosswinds_protocol::{
    matchmaking::QueueEntry,
    social::{
        FRIEND_LIMIT, FriendMatch, Party, PartyMember, PartyMessage, SocialAction, SocialPlayer,
        SocialState, SpectatePolicy,
    },
    spectator::SpectatorTicket,
};
use uuid::Uuid;

use crate::{
    db_exec::{self, DbError, DbPool, DbResult, DbTx},
    storage,
};

const PRESENCE_SECONDS: i64 = 45;

#[derive(Debug)]
pub enum Error {
    Conflict,
    FriendLimit,
    Database(DbError),
}

impl From<DbError> for Error {
    fn from(error: DbError) -> Self {
        Self::Database(error)
    }
}

impl From<crosswinds_db::tokio_postgres::Error> for Error {
    fn from(error: crosswinds_db::tokio_postgres::Error) -> Self {
        Self::Database(DbError::from(error))
    }
}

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

async fn lobby(tx: &DbTx<'_>, player: Uuid) -> DbResult<Option<Lobby>> {
    let row = db_exec::traced_opt("get_social_lobby_for_player", 1, || async {
        let stmt = q::get_social_lobby_for_player();
        stmt.bind(tx, &player).opt().await
    })
    .await?;
    Ok(row.map(|row| Lobby {
        id: row.id,
        leader: row.leader,
        active_check: row.active_check,
        coop_check: row.coop_check,
        check_expires: row.check_expires,
        last_launch: row.last_launch,
        queue_ticket: row.queue_ticket,
    }))
}

fn profile(name: String, tag: i64) -> SocialPlayer {
    let tag = format!("{tag:06}");
    SocialPlayer {
        handle: format!("{name}#{tag}"),
        tag,
    }
}

/// A connected party member can inherit leadership after the leader's presence lease expires.
pub async fn observe_presence(pool: &DbPool, player: Uuid) -> DbResult<bool> {
    let now = storage::now();
    let stale_before = now - PRESENCE_SECONDS;
    let mut client = db_exec::get_client(pool).await?;
    db_exec::traced("touch_player_social_presence", 2, || async {
        let stmt = q::touch_player_social_presence();
        stmt.bind(&client, &now, &player).await
    })
    .await?;
    db_exec::traced("touch_social_member_presence", 2, || async {
        let stmt = q::touch_social_member_presence();
        stmt.bind(&client, &now, &player).await
    })
    .await?;
    let candidate = db_exec::traced("can_promote_party_leader", 2, || async {
        let stmt = q::can_promote_party_leader();
        stmt.bind(&client, &player, &stale_before).one().await
    })
    .await?;
    if !candidate {
        return Ok(false);
    }
    let tx = storage::edit(&mut client).await?;
    let promoted = db_exec::traced_opt("promote_expired_party_leader", 2, || async {
        let stmt = q::promote_expired_party_leader();
        stmt.bind(&tx, &player, &stale_before).opt().await
    })
    .await?;
    if let Some(party) = promoted {
        invalidate_check(&tx, party).await?;
    }
    tx.commit().await?;
    Ok(promoted.is_some())
}

pub async fn view(pool: &DbPool, player: Uuid) -> DbResult<SocialState> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = client.transaction().await?;
    db_exec::traced("begin_repeatable_read_only_transaction", 0, || async {
        let stmt = ladder_q::begin_repeatable_read_only_transaction();
        stmt.bind(&tx).await
    })
    .await?;
    let mut state = SocialState::default();
    let mutes = db_exec::traced("list_player_mutes", 1, || async {
        let stmt = q::list_player_mutes();
        stmt.bind(&tx, &player).all().await
    })
    .await?;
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
    let online_after = storage::now() - PRESENCE_SECONDS;
    let friends = db_exec::traced("list_friends", 2, || async {
        let stmt = q::list_friends();
        stmt.bind(&tx, &player, &online_after).all().await
    })
    .await?;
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
    let now = storage::now();
    let active_matches = db_exec::traced("list_friend_active_matches", 2, || async {
        let stmt = q::list_friend_active_matches();
        stmt.bind(&tx, &player, &now).all().await
    })
    .await?;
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
    let invites = db_exec::traced("list_social_invites", 1, || async {
        let stmt = q::list_social_invites();
        stmt.bind(&tx, &player).all().await
    })
    .await?;
    state.invites = invites
        .into_iter()
        .filter_map(|row| Some(profile(row.display_name?, row.public_tag?)))
        .collect();
    state.blocked = db_exec::traced("list_chat_blocked_tags", 1, || async {
        let stmt = q::list_chat_blocked_tags();
        stmt.bind(&tx, &player).all().await
    })
    .await?
    .into_iter()
    .flatten()
    .map(|tag| format!("{tag:06}"))
    .collect();
    if let Some(lobby) = lobby(&tx, player).await? {
        state.messages = chat_history(&tx, lobby.id, player).await?;
        let check = lobby.check();
        let members = db_exec::traced("list_party_members", 3, || async {
            let stmt = q::list_party_members();
            stmt.bind(&tx, &lobby.leader, &lobby.queue_ticket, &lobby.id)
                .all()
                .await
        })
        .await?;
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
    pool: &DbPool,
    viewer: Uuid,
    match_id: &str,
) -> Result<SpectatorTicket, Error> {
    let reservation_id = Uuid::parse_str(match_id).map_err(|_| Error::Conflict)?;
    let now = storage::now();
    let client = db_exec::get_client(pool).await?;
    let row = db_exec::traced_opt("get_spectatable_reservation", 3, || async {
        let stmt = q::get_spectatable_reservation();
        stmt.bind(&client, &reservation_id, &viewer, &now)
            .opt()
            .await
    })
    .await?;
    let Some(row) = row else {
        return Err(Error::Conflict);
    };
    let region = row.region;
    let port = u16::try_from(row.port).map_err(|_| Error::Conflict)?;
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

async fn chat_history(tx: &DbTx<'_>, party: Uuid, viewer: Uuid) -> DbResult<Vec<PartyMessage>> {
    let rows = db_exec::traced("list_party_chat_history", 2, || async {
        let stmt = q::list_party_chat_history();
        stmt.bind(tx, &viewer, &party).all().await
    })
    .await?;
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

async fn send_chat(tx: &DbTx<'_>, party: Uuid, player: Uuid, body: &str) -> Result<(), Error> {
    let body = body.trim();
    if !(1..=240).contains(&body.chars().count()) || body.chars().any(char::is_control) {
        return Err(Error::Conflict);
    }
    let inserted = db_exec::traced("insert_party_chat_message", 3, || async {
        let stmt = q::insert_party_chat_message();
        stmt.bind(tx, &party, &player, &body).await
    })
    .await?;
    if inserted == 0 {
        return Err(Error::Conflict);
    }
    db_exec::traced("prune_party_chat_messages", 1, || async {
        let stmt = q::prune_party_chat_messages();
        stmt.bind(tx, &party).await
    })
    .await?;
    Ok(())
}

async fn report_chat(tx: &DbTx<'_>, party: Uuid, player: Uuid, message: i64) -> Result<(), Error> {
    let report = db_exec::traced("insert_party_chat_report", 3, || async {
        let stmt = q::insert_party_chat_report();
        stmt.bind(tx, &player, &party, &message).await
    })
    .await?;
    if report == 0 {
        return Err(Error::Conflict);
    }
    Ok(())
}

async fn target(tx: &DbTx<'_>, tag: &str) -> Result<Uuid, Error> {
    let tag = tag.parse::<i64>().map_err(|_| Error::Conflict)?;
    let tag_opt = Some(tag);
    db_exec::traced_opt("get_player_id_by_public_tag", 1, || async {
        let stmt = q::get_player_id_by_public_tag();
        stmt.bind(tx, &tag_opt).opt().await
    })
    .await?
    .ok_or(Error::Conflict)
}

async fn request_friend(tx: &DbTx<'_>, player: Uuid, handle: &str) -> Result<(), Error> {
    let (name, tag) = handle.trim().rsplit_once('#').ok_or(Error::Conflict)?;
    let other = target(tx, tag).await?;
    let matches = db_exec::traced("player_display_name_matches", 2, || async {
        let stmt = q::player_display_name_matches();
        stmt.bind(tx, &name, &other).one().await
    })
    .await?;
    if player == other || !matches {
        return Err(Error::Conflict);
    }
    check_friend_limit(tx, player, other).await?;
    db_exec::traced("insert_friend_request", 2, || async {
        let stmt = q::insert_friend_request();
        stmt.bind(tx, &player, &other).await
    })
    .await?;
    Ok(())
}

async fn check_friend_limit(tx: &DbTx<'_>, first: Uuid, second: Uuid) -> Result<(), Error> {
    // Friendship edits share the advisory transaction lock, so competing
    // accepts cannot both claim the last available slot.
    let limit = FRIEND_LIMIT as i64;
    let full = db_exec::traced("is_either_player_at_friend_limit", 3, || async {
        let stmt = q::is_either_player_at_friend_limit();
        stmt.bind(tx, &first, &second, &limit).one().await
    })
    .await?;
    if full {
        Err(Error::FriendLimit)
    } else {
        Ok(())
    }
}

async fn change_friend(tx: &DbTx<'_>, player: Uuid, tag: &str, accept: bool) -> Result<(), Error> {
    let other = target(tx, tag).await?;
    if accept {
        let accepted = db_exec::traced_opt("get_friendship_accepted_status", 2, || async {
            let stmt = q::get_friendship_accepted_status();
            stmt.bind(tx, &player, &other).opt().await
        })
        .await?;
        match accepted {
            Some(true) => return Ok(()),
            Some(false) => check_friend_limit(tx, player, other).await?,
            None => return Err(Error::Conflict),
        }
        let changed = db_exec::traced("accept_friendship", 2, || async {
            let stmt = q::accept_friendship();
            stmt.bind(tx, &player, &other).await
        })
        .await?;
        if changed == 0 {
            return Err(Error::Conflict);
        }
    } else {
        db_exec::traced("delete_friendship", 2, || async {
            let stmt = q::delete_friendship();
            stmt.bind(tx, &player, &other).await
        })
        .await?;
        db_exec::traced("delete_invites_between_players", 2, || async {
            let stmt = q::delete_invites_between_players();
            stmt.bind(tx, &player, &other).await
        })
        .await?;
    }
    Ok(())
}

async fn invalidate_check(tx: &DbTx<'_>, party: Uuid) -> DbResult<()> {
    db_exec::traced("clear_party_check", 1, || async {
        let stmt = q::clear_party_check();
        stmt.bind(tx, &party).await
    })
    .await?;
    db_exec::traced("clear_party_member_preferences", 1, || async {
        let stmt = q::clear_party_member_preferences();
        stmt.bind(tx, &party).await
    })
    .await?;
    Ok(())
}

async fn add_member(tx: &DbTx<'_>, party: Uuid, player: Uuid) -> Result<(), Error> {
    let slot = db_exec::traced_opt("find_available_party_slot", 1, || async {
        let stmt = q::find_available_party_slot();
        stmt.bind(tx, &party).opt().await
    })
    .await?
    .ok_or(Error::Conflict)?;
    db_exec::traced("insert_party_member", 3, || async {
        let stmt = q::insert_party_member();
        stmt.bind(tx, &party, &player, &slot).await
    })
    .await?;
    let peers = db_exec::traced("list_other_party_members", 2, || async {
        let stmt = q::list_other_party_members();
        stmt.bind(tx, &party, &player).all().await
    })
    .await?;
    storage::record_party_join(tx, party, player, &peers, None).await?;
    db_exec::traced("delete_invites_for_player", 1, || async {
        let stmt = q::delete_invites_for_player();
        stmt.bind(tx, &player).await
    })
    .await?;
    invalidate_check(tx, party).await?;
    Ok(())
}

async fn remove_member(tx: &DbTx<'_>, party: &Lobby, player: Uuid) -> Result<(), Error> {
    roster_changed(tx, party).await?;
    let result = db_exec::traced("delete_party_member", 2, || async {
        let stmt = q::delete_party_member();
        stmt.bind(tx, &party.id, &player).await
    })
    .await?;
    if result == 0 {
        return Err(Error::Conflict);
    }
    db_exec::traced("delete_invites_by_inviter", 2, || async {
        let stmt = q::delete_invites_by_inviter();
        stmt.bind(tx, &party.id, &player).await
    })
    .await?;
    if player == party.leader {
        let next = db_exec::traced_opt("get_next_party_leader", 1, || async {
            let stmt = q::get_next_party_leader();
            stmt.bind(tx, &party.id).opt().await
        })
        .await?;
        if let Some(next) = next {
            db_exec::traced("set_party_leader", 2, || async {
                let stmt = q::set_party_leader();
                stmt.bind(tx, &next, &party.id).await
            })
            .await?;
        } else {
            db_exec::traced("delete_party", 1, || async {
                let stmt = q::delete_party();
                stmt.bind(tx, &party.id).await
            })
            .await?;
        }
    }
    Ok(())
}

async fn roster_changed(tx: &DbTx<'_>, party: &Lobby) -> DbResult<()> {
    if let Some(ticket) = party.queue_ticket {
        storage::cancel_social_ticket(tx, ticket).await?;
    }
    invalidate_check(tx, party.id).await
}

async fn swap_with_bench(
    tx: &DbTx<'_>,
    party: &Lobby,
    player: Uuid,
    role: i16,
) -> Result<(), Error> {
    let role_i32 = i32::from(role);
    let occupants = db_exec::traced("list_bench_swap_occupants", 2, || async {
        let stmt = q::list_bench_swap_occupants();
        stmt.bind(tx, &party.id, &role_i32).all().await
    })
    .await?;
    let [_, active] = occupants.as_slice() else {
        return Err(Error::Conflict);
    };
    if player != party.leader && player != *active {
        return Err(Error::Conflict);
    }
    roster_changed(tx, party).await?;
    db_exec::traced("swap_party_bench_slots", 2, || async {
        let stmt = q::swap_party_bench_slots();
        stmt.bind(tx, &role_i32, &party.id).await
    })
    .await?;
    Ok(())
}

type ReadyPlayer = (Uuid, i16, Option<QueueEntry>);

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
    tx: &DbTx<'_>,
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
    let players: Vec<ReadyPlayer> =
        db_exec::traced("list_active_party_members_for_launch", 1, || async {
            let stmt = q::list_active_party_members_for_launch();
            stmt.bind(tx, &party.id).all().await
        })
        .await?
        .into_iter()
        .map(|row| {
            let entry = row
                .preferences
                .and_then(|json| serde_json::from_value::<QueueEntry>(json).ok());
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
    let unavailable = db_exec::traced("any_player_in_queue", 1, || async {
        let stmt = q::any_player_in_queue();
        stmt.bind(tx, &ids).one().await
    })
    .await?;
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
        let expires_at = Some(storage::startup_deadline(now));
        db_exec::traced("create_coop_reservation", 4, || async {
            let stmt = q::create_coop_reservation();
            stmt.bind(tx, &check, region, &now, &expires_at).await
        })
        .await?;
    }
    let expected_size = players.len() as i16;
    db_exec::traced("create_social_ticket", 3, || async {
        let stmt = q::create_social_ticket();
        stmt.bind(tx, &check, &expected_size, &now).await
    })
    .await?;
    for (player, slot, preferences) in players {
        let prefs_value = preferences
            .map(serde_json::to_value)
            .transpose()
            .map_err(|_| Error::Conflict)?
            .ok_or(Error::Conflict)?;
        let locked_role = Some(slot);
        let reservation_id = region.as_ref().map(|_| check);
        let seat = region.as_ref().map(|_| slot - 1);
        let accepted = region.is_some();
        db_exec::traced("insert_social_queue_player", 9, || async {
            let stmt = q::insert_social_queue_player();
            let json_arg = Json(&prefs_value);
            stmt.bind(
                tx,
                &player,
                &check,
                &json_arg,
                &now,
                &locked_role,
                &traceparent,
                &reservation_id,
                &seat,
                &accepted,
            )
            .await
        })
        .await?;
    }
    invalidate_check(tx, party.id).await?;
    let ticket_id = Some(check);
    db_exec::traced("mark_party_launched", 2, || async {
        let stmt = q::mark_party_launched();
        stmt.bind(tx, &ticket_id, &party.id).await
    })
    .await?;
    Ok(())
}

pub async fn apply(
    pool: &DbPool,
    player: Uuid,
    action: SocialAction,
    traceparent: Option<&str>,
) -> Result<(), Error> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = storage::edit(&mut client).await?;
    let found = lobby(&tx, player).await?;
    match action {
        SocialAction::Report { tag, reason } => {
            use crosswinds_protocol::social::ReportReason;
            let target = target(&tx, &tag).await?;
            if target == player {
                return Err(Error::Conflict);
            }
            let reason = match reason {
                ReportReason::Harassment => "harassment",
                ReportReason::Cheating => "cheating",
                ReportReason::InappropriateName => "inappropriate_name",
                ReportReason::Other => "other",
            };
            db_exec::traced("insert_player_report", 3, || async {
                let stmt = q::insert_player_report();
                stmt.bind(&tx, &player, &target, &reason).await
            })
            .await?;
        }
        SocialAction::Mute {
            tag,
            channel,
            muted,
        } => {
            use crosswinds_protocol::social::MuteChannel;
            let target = target(&tx, &tag).await?;
            if target == player {
                return Err(Error::Conflict);
            }
            let text = matches!(channel, MuteChannel::Text).then_some(muted);
            let voice = matches!(channel, MuteChannel::Voice).then_some(muted);
            db_exec::traced("upsert_player_mute", 4, || async {
                let stmt = q::upsert_player_mute();
                stmt.bind(&tx, &player, &target, &text, &voice).await
            })
            .await?;
            db_exec::traced("delete_empty_player_mute", 2, || async {
                let stmt = q::delete_empty_player_mute();
                stmt.bind(&tx, &player, &target).await
            })
            .await?;
        }
        SocialAction::RequestFriend { handle } => request_friend(&tx, player, &handle).await?,
        SocialAction::AcceptFriend { tag } => change_friend(&tx, player, &tag, true).await?,
        SocialAction::RemoveFriend { tag } => change_friend(&tx, player, &tag, false).await?,
        SocialAction::SetChatBlock { tag, blocked } => {
            let other = target(&tx, &tag).await?;
            if player == other {
                return Err(Error::Conflict);
            }
            if blocked {
                db_exec::traced("insert_chat_block", 2, || async {
                    let stmt = q::insert_chat_block();
                    stmt.bind(&tx, &player, &other).await
                })
                .await?;
            } else {
                db_exec::traced("delete_chat_block", 2, || async {
                    let stmt = q::delete_chat_block();
                    stmt.bind(&tx, &player, &other).await
                })
                .await?;
            }
        }
        SocialAction::CreateParty if found.is_none() => {
            let party = Uuid::new_v4();
            db_exec::traced("create_social_party", 2, || async {
                let stmt = q::create_social_party();
                stmt.bind(&tx, &party, &player).await
            })
            .await?;
            add_member(&tx, party, player).await?;
        }
        SocialAction::AcceptInvite { ref tag } | SocialAction::DeclineInvite { ref tag } => {
            let other = target(&tx, tag).await?;
            let invited = db_exec::traced_opt("consume_social_invite", 2, || async {
                let stmt = q::consume_social_invite();
                stmt.bind(&tx, &player, &other).opt().await
            })
            .await?;
            let party = invited.ok_or(Error::Conflict)?;
            if matches!(action, SocialAction::AcceptInvite { .. }) {
                if found.is_some() {
                    return Err(Error::Conflict);
                }
                let invited_lobby = lobby(&tx, other)
                    .await?
                    .filter(|lobby| lobby.id == party)
                    .ok_or(Error::Conflict)?;
                roster_changed(&tx, &invited_lobby).await?;
                add_member(&tx, party, player).await?;
            }
        }
        action => {
            party_action(
                &tx,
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
    tx: &DbTx<'_>,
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
            let changed = db_exec::traced("promote_party_member_if_in_party", 2, || async {
                let stmt = q::promote_party_member_if_in_party();
                stmt.bind(tx, &other, &party.id).await
            })
            .await?;
            if changed == 0 {
                return Err(Error::Conflict);
            }
            invalidate_check(tx, party.id).await?;
        }
        SocialAction::Invite { tag } if leader => {
            let other = target(tx, &tag).await?;
            let accepted = db_exec::traced("are_players_accepted_friends", 2, || async {
                let stmt = q::are_players_accepted_friends();
                stmt.bind(tx, &player, &other).one().await
            })
            .await?;
            if !accepted || lobby(tx, other).await?.is_some() {
                return Err(Error::Conflict);
            }
            db_exec::traced("upsert_social_invite", 3, || async {
                let stmt = q::upsert_social_invite();
                stmt.bind(tx, &party.id, &other, &player).await
            })
            .await?;
        }
        SocialAction::Claim { role } if role <= 5 => {
            let role = i16::from(role);
            let current = db_exec::traced("get_social_member_slot", 1, || async {
                let stmt = q::get_social_member_slot();
                stmt.bind(tx, &player).one().await
            })
            .await?;
            if current == role {
                return Ok(());
            }
            let available = db_exec::traced("is_party_slot_available", 2, || async {
                let stmt = q::is_party_slot_available();
                stmt.bind(tx, &party.id, &role).one().await
            })
            .await?;
            if !available {
                return Err(Error::Conflict);
            }
            roster_changed(tx, &party).await?;
            db_exec::traced("set_social_member_slot", 2, || async {
                let stmt = q::set_social_member_slot();
                stmt.bind(tx, &role, &player).await
            })
            .await?;
        }
        SocialAction::SwapWithBench { role } if (1..=5).contains(&role) => {
            swap_with_bench(tx, &party, player, i16::from(role)).await?;
        }
        SocialAction::StartCheck | SocialAction::StartCoop
            if leader && party.queue_ticket.is_none() && party.check().is_none() =>
        {
            invalidate_check(tx, party.id).await?;
            let active_check = Some(Uuid::new_v4());
            let check_expires = Some(storage::now() + 60);
            let coop_check = matches!(action, SocialAction::StartCoop);
            db_exec::traced("start_party_ready_check", 4, || async {
                let stmt = q::start_party_ready_check();
                stmt.bind(tx, &active_check, &check_expires, &coop_check, &party.id)
                    .await
            })
            .await?;
        }
        SocialAction::Ready { check, preferences }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let value = serde_json::to_value(preferences).map_err(|_| Error::Conflict)?;
            let prefs = Some(Json(&value));
            let changed = db_exec::traced("set_social_member_ready_preferences", 2, || async {
                let stmt = q::set_social_member_ready_preferences();
                stmt.bind(tx, &prefs, &player).await
            })
            .await?;
            if changed == 0 {
                return Err(Error::Conflict);
            }
        }
        SocialAction::CancelCheck { check }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let active = db_exec::traced("is_social_member_active_slot", 1, || async {
                let stmt = q::is_social_member_active_slot();
                stmt.bind(tx, &player).one().await
            })
            .await?;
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
