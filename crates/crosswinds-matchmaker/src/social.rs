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
    let row = db_exec::traced_opt(
        "GetSocialLobbyForPlayer",
        "SELECT p.* FROM social_parties p JOIN social_members m ON m.party_id = p.id WHERE m.player_id = $1",
        1,
        || async { let stmt = q::get_social_lobby_for_player(); stmt.bind(tx, &player).opt().await },
    )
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
    db_exec::traced(
        "TouchPlayerSocialPresence",
        "UPDATE players SET social_seen_at = $1::bigint WHERE id = $2 AND social_seen_at < $1::bigint - 8",
        2,
        || async { let stmt = q::touch_player_social_presence(); stmt.bind(&client, &now, &player).await },
    )
    .await?;
    db_exec::traced(
        "TouchSocialMemberPresence",
        "UPDATE social_members SET seen_at = $1::bigint WHERE player_id = $2 AND seen_at < $1::bigint - 8",
        2,
        || async { let stmt = q::touch_social_member_presence(); stmt.bind(&client, &now, &player).await },
    )
    .await?;
    let candidate = db_exec::traced(
        "CanPromotePartyLeader",
        "SELECT EXISTS (SELECT 1 FROM social_members me JOIN social_parties p ON p.id = me.party_id JOIN social_members owner ON owner.player_id = p.leader WHERE me.player_id = $1 AND me.slot > 0 AND p.queue_ticket IS NULL AND owner.seen_at < $2)::bool AS candidate",
        2,
        || async { let stmt = q::can_promote_party_leader(); stmt.bind(&client, &player, &stale_before)
                .one().await },
    )
    .await?;
    if !candidate {
        return Ok(false);
    }
    let tx = storage::edit(&mut client).await?;
    let promoted = db_exec::traced_opt(
        "PromoteExpiredPartyLeader",
        "UPDATE social_parties p SET leader = $1 FROM social_members me, social_members owner WHERE me.party_id = p.id AND me.player_id = $1 AND me.slot > 0 AND p.queue_ticket IS NULL AND owner.player_id = p.leader AND owner.seen_at < $2 RETURNING p.id",
        2,
        || async { let stmt = q::promote_expired_party_leader(); stmt.bind(&tx, &player, &stale_before)
                .opt().await },
    )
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
    db_exec::traced(
        "BeginRepeatableReadOnlyTransaction",
        "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY",
        0,
        || async {
            let stmt = ladder_q::begin_repeatable_read_only_transaction();
            stmt.bind(&tx).await
        },
    )
    .await?;
    let mut state = SocialState::default();
    let mutes = db_exec::traced(
        "ListPlayerMutes",
        "SELECT p.public_tag, m.text_muted, m.voice_muted FROM player_mutes m JOIN players p ON p.id = m.target_id WHERE m.player_id = $1 AND (m.text_muted OR m.voice_muted) ORDER BY p.public_tag",
        1,
        || async { let stmt = q::list_player_mutes(); stmt.bind(&tx, &player).all().await },
    )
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
    let friends = db_exec::traced(
        "ListFriends",
        "SELECT p.display_name, p.public_tag, f.accepted, (f.requester = $1::uuid)::bool AS outgoing, (p.social_seen_at > $2::bigint)::bool AS online FROM friendships f JOIN players p ON p.id = CASE WHEN f.low_player = $1::uuid THEN f.high_player ELSE f.low_player END WHERE $1::uuid IN (f.low_player, f.high_player) ORDER BY lower(p.display_name), p.public_tag",
        2,
        || async { let stmt = q::list_friends(); stmt.bind(&tx, &player, &online_after).all().await },
    )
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
    let active_matches = db_exec::traced(
        "ListFriendActiveMatches",
        "SELECT p.public_tag, r.id AS reservation_id, coalesce(q.flushed_at, r.deadline)::bigint AS started_at, (q.preferences ->> 'mode')::text AS mode, (q.preferences ->> 'hero')::text AS hero FROM friendships f JOIN players p ON p.id = CASE WHEN f.low_player = $1::uuid THEN f.high_player ELSE f.low_player END JOIN queue_players q ON q.player_id = p.id JOIN reservations r ON r.id = q.reservation_id WHERE $1::uuid IN (f.low_player, f.high_player) AND f.accepted AND r.state = 'assigned' ORDER BY coalesce(q.flushed_at, r.deadline) DESC, p.public_tag",
        1,
        || async { let stmt = q::list_friend_active_matches(); stmt.bind(&tx, &player).all().await },
    )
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
    let invites = db_exec::traced(
        "ListSocialInvites",
        "SELECT p.display_name, p.public_tag FROM social_invites i JOIN players p ON p.id = i.inviter WHERE i.player_id = $1 ORDER BY lower(p.display_name), p.public_tag",
        1,
        || async { let stmt = q::list_social_invites(); stmt.bind(&tx, &player).all().await },
    )
    .await?;
    state.invites = invites
        .into_iter()
        .filter_map(|row| Some(profile(row.display_name?, row.public_tag?)))
        .collect();
    state.blocked = db_exec::traced(
        "ListChatBlockedTags",
        "SELECT p.public_tag FROM party_chat_blocks b JOIN players p ON p.id = b.blocked_player WHERE b.player_id = $1",
        1,
        || async { let stmt = q::list_chat_blocked_tags(); stmt.bind(&tx, &player).all().await },
    )
    .await?
    .into_iter()
    .flatten()
    .map(|tag| format!("{tag:06}"))
    .collect();
    if let Some(lobby) = lobby(&tx, player).await? {
        state.messages = chat_history(&tx, lobby.id, player).await?;
        let check = lobby.check();
        let members = db_exec::traced(
            "ListPartyMembers",
            "SELECT p.display_name, p.public_tag, m.slot, (m.player_id = $1::uuid)::bool AS is_leader, (m.preferences IS NOT NULL)::bool AS is_ready, EXISTS (SELECT 1 FROM queue_players q WHERE q.ticket_id = $2::uuid AND q.player_id = m.player_id)::bool AS is_queued FROM social_members m JOIN players p ON p.id = m.player_id WHERE m.party_id = $3 ORDER BY m.slot = 0, m.slot",
            3,
            || async { let stmt = q::list_party_members(); stmt.bind(&tx, &lobby.leader, &lobby.queue_ticket, &lobby.id)
                    .all().await },
    )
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
    let client = db_exec::get_client(pool).await?;
    let row = db_exec::traced_opt(
        "GetSpectatableReservation",
        "SELECT r.region, r.port FROM reservations r WHERE r.id = $1 AND r.state = 'assigned' AND r.port IS NOT NULL AND EXISTS (SELECT 1 FROM queue_players q JOIN friendships f ON f.accepted AND ((f.low_player = $2::uuid AND f.high_player = q.player_id) OR (f.high_player = $2::uuid AND f.low_player = q.player_id)) WHERE q.reservation_id = r.id)",
        2,
        || async { let stmt = q::get_spectatable_reservation(); stmt.bind(&client, &reservation_id, &viewer)
                .opt().await },
    )
    .await?;
    let Some(row) = row else {
        return Err(Error::Conflict);
    };
    let region = row.region;
    let port = u16::try_from(row.port).map_err(|_| Error::Conflict)?;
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

async fn chat_history(tx: &DbTx<'_>, party: Uuid, viewer: Uuid) -> DbResult<Vec<PartyMessage>> {
    let rows = db_exec::traced(
        "ListPartyChatHistory",
        "SELECT c.id, p.display_name, p.public_tag, c.body FROM party_messages c JOIN players p ON p.id = c.sender JOIN social_members me ON me.player_id = $1 WHERE c.party_id = $2 AND c.id > me.chat_after AND NOT EXISTS (SELECT 1 FROM party_chat_blocks b WHERE (b.player_id = $1 AND b.blocked_player = c.sender) OR (b.player_id = c.sender AND b.blocked_player = $1)) ORDER BY c.id DESC LIMIT 24",
        2,
        || async { let stmt = q::list_party_chat_history(); stmt.bind(tx, &viewer, &party).all().await },
    )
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
    let inserted = db_exec::traced(
        "InsertPartyChatMessage",
        "INSERT INTO party_messages (party_id, sender, body) SELECT $1, $2, $3 WHERE NOT EXISTS (SELECT 1 FROM party_messages WHERE party_id = $1 AND sender = $2 AND sent_at > now() - interval '500 milliseconds')",
        3,
        || async { let stmt = q::insert_party_chat_message(); stmt.bind(tx, &party, &player, &body).await },
    )
    .await?;
    if inserted == 0 {
        return Err(Error::Conflict);
    }
    db_exec::traced(
        "PrunePartyChatMessages",
        "DELETE FROM party_messages pm WHERE pm.party_id = $1 AND pm.id < (SELECT pm2.id FROM party_messages pm2 WHERE pm2.party_id = $1 ORDER BY pm2.id DESC OFFSET 63 LIMIT 1)",
        1,
        || async { let stmt = q::prune_party_chat_messages(); stmt.bind(tx, &party).await },
    )
    .await?;
    Ok(())
}

async fn report_chat(tx: &DbTx<'_>, party: Uuid, player: Uuid, message: i64) -> Result<(), Error> {
    let report = db_exec::traced(
        "InsertPartyChatReport",
        "INSERT INTO party_chat_reports (reporter, message_id, sender, body) SELECT $1, c.id, c.sender, c.body FROM party_messages c JOIN social_members me ON me.player_id = $1 WHERE c.party_id = $2 AND c.id = $3 AND c.id > me.chat_after AND c.sender <> $1 ON CONFLICT DO NOTHING",
        3,
        || async { let stmt = q::insert_party_chat_report(); stmt.bind(tx, &player, &party, &message).await },
    )
    .await?;
    if report == 0 {
        return Err(Error::Conflict);
    }
    Ok(())
}

async fn target(tx: &DbTx<'_>, tag: &str) -> Result<Uuid, Error> {
    let tag = tag.parse::<i64>().map_err(|_| Error::Conflict)?;
    let tag_opt = Some(tag);
    db_exec::traced_opt(
        "GetPlayerIdByPublicTag",
        "SELECT id FROM players WHERE public_tag = $1",
        1,
        || async {
            let stmt = q::get_player_id_by_public_tag();
            stmt.bind(tx, &tag_opt).opt().await
        },
    )
    .await?
    .ok_or(Error::Conflict)
}

async fn request_friend(tx: &DbTx<'_>, player: Uuid, handle: &str) -> Result<(), Error> {
    let (name, tag) = handle.trim().rsplit_once('#').ok_or(Error::Conflict)?;
    let other = target(tx, tag).await?;
    let matches = db_exec::traced(
        "PlayerDisplayNameMatches",
        "SELECT (lower(display_name) = lower($1::text))::bool AS matches FROM players WHERE id = $2",
        2,
        || async { let stmt = q::player_display_name_matches(); stmt.bind(tx, &name, &other).one().await },
    )
    .await?;
    if player == other || !matches {
        return Err(Error::Conflict);
    }
    check_friend_limit(tx, player, other).await?;
    db_exec::traced(
        "InsertFriendRequest",
        "INSERT INTO friendships (low_player, high_player, requester) VALUES (least($1::uuid, $2::uuid), greatest($1::uuid, $2::uuid), $1::uuid) ON CONFLICT DO NOTHING",
        2,
        || async { let stmt = q::insert_friend_request(); stmt.bind(tx, &player, &other).await },
    )
    .await?;
    Ok(())
}

async fn check_friend_limit(tx: &DbTx<'_>, first: Uuid, second: Uuid) -> Result<(), Error> {
    // Friendship edits share the advisory transaction lock, so competing
    // accepts cannot both claim the last available slot.
    let limit = FRIEND_LIMIT as i64;
    let full = db_exec::traced(
        "IsEitherPlayerAtFriendLimit",
        "SELECT EXISTS (SELECT 1 FROM unnest(ARRAY[$1::uuid, $2::uuid]::uuid[]) AS each(id) WHERE (SELECT count(*) FROM friendships WHERE accepted AND (low_player = each.id OR high_player = each.id)) >= $3::bigint)::bool AS full",
        3,
        || async { let stmt = q::is_either_player_at_friend_limit(); stmt.bind(tx, &first, &second, &limit)
                .one().await },
    )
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
        let accepted = db_exec::traced_opt(
            "GetFriendshipAcceptedStatus",
            "SELECT accepted FROM friendships WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid) AND requester = $2::uuid",
            2,
            || async { let stmt = q::get_friendship_accepted_status(); stmt.bind(tx, &player, &other)
                    .opt().await },
    )
        .await?;
        match accepted {
            Some(true) => return Ok(()),
            Some(false) => check_friend_limit(tx, player, other).await?,
            None => return Err(Error::Conflict),
        }
        let changed = db_exec::traced(
            "AcceptFriendship",
            "UPDATE friendships SET accepted = true WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid) AND requester = $2::uuid",
            2,
            || async { let stmt = q::accept_friendship(); stmt.bind(tx, &player, &other).await },
    )
        .await?;
        if changed == 0 {
            return Err(Error::Conflict);
        }
    } else {
        db_exec::traced(
            "DeleteFriendship",
            "DELETE FROM friendships WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid)",
            2,
            || async { let stmt = q::delete_friendship(); stmt.bind(tx, &player, &other).await },
    )
        .await?;
        db_exec::traced(
            "DeleteInvitesBetweenPlayers",
            "DELETE FROM social_invites WHERE (inviter = $1 AND player_id = $2) OR (inviter = $2 AND player_id = $1)",
            2,
            || async { let stmt = q::delete_invites_between_players(); stmt.bind(tx, &player, &other).await },
    )
        .await?;
    }
    Ok(())
}

async fn invalidate_check(tx: &DbTx<'_>, party: Uuid) -> DbResult<()> {
    db_exec::traced(
        "ClearPartyCheck",
        "UPDATE social_parties SET active_check = NULL, check_expires = NULL WHERE id = $1",
        1,
        || async {
            let stmt = q::clear_party_check();
            stmt.bind(tx, &party).await
        },
    )
    .await?;
    db_exec::traced(
        "ClearPartyMemberPreferences",
        "UPDATE social_members SET preferences = NULL WHERE party_id = $1",
        1,
        || async {
            let stmt = q::clear_party_member_preferences();
            stmt.bind(tx, &party).await
        },
    )
    .await?;
    Ok(())
}

async fn add_member(tx: &DbTx<'_>, party: Uuid, player: Uuid) -> Result<(), Error> {
    let slot = db_exec::traced_opt(
        "FindAvailablePartySlot",
        "SELECT slot::smallint AS slot FROM unnest(ARRAY[1, 2, 3, 4, 5, 0]) WITH ORDINALITY AS available(slot, position) WHERE NOT EXISTS (SELECT 1 FROM social_members WHERE party_id = $1 AND social_members.slot = available.slot) ORDER BY position LIMIT 1",
        1,
        || async { let stmt = q::find_available_party_slot(); stmt.bind(tx, &party).opt().await },
    )
    .await?
    .ok_or(Error::Conflict)?;
    db_exec::traced(
        "InsertPartyMember",
        "INSERT INTO social_members (party_id, player_id, slot) VALUES ($1, $2, $3)",
        3,
        || async {
            let stmt = q::insert_party_member();
            stmt.bind(tx, &party, &player, &slot).await
        },
    )
    .await?;
    let peers = db_exec::traced(
        "ListOtherPartyMembers",
        "SELECT player_id FROM social_members WHERE party_id = $1 AND player_id <> $2",
        2,
        || async {
            let stmt = q::list_other_party_members();
            stmt.bind(tx, &party, &player).all().await
        },
    )
    .await?;
    storage::record_party_join(tx, party, player, &peers, None).await?;
    db_exec::traced(
        "DeleteInvitesForPlayer",
        "DELETE FROM social_invites WHERE player_id = $1",
        1,
        || async {
            let stmt = q::delete_invites_for_player();
            stmt.bind(tx, &player).await
        },
    )
    .await?;
    invalidate_check(tx, party).await?;
    Ok(())
}

async fn remove_member(tx: &DbTx<'_>, party: &Lobby, player: Uuid) -> Result<(), Error> {
    roster_changed(tx, party).await?;
    let result = db_exec::traced(
        "DeletePartyMember",
        "DELETE FROM social_members WHERE party_id = $1 AND player_id = $2",
        2,
        || async {
            let stmt = q::delete_party_member();
            stmt.bind(tx, &party.id, &player).await
        },
    )
    .await?;
    if result == 0 {
        return Err(Error::Conflict);
    }
    db_exec::traced(
        "DeleteInvitesByInviter",
        "DELETE FROM social_invites WHERE party_id = $1 AND inviter = $2",
        2,
        || async {
            let stmt = q::delete_invites_by_inviter();
            stmt.bind(tx, &party.id, &player).await
        },
    )
    .await?;
    if player == party.leader {
        let next = db_exec::traced_opt(
            "GetNextPartyLeader",
            "SELECT player_id FROM social_members WHERE party_id = $1 ORDER BY slot = 0, slot LIMIT 1",
            1,
            || async { let stmt = q::get_next_party_leader(); stmt.bind(tx, &party.id).opt().await },
    )
        .await?;
        if let Some(next) = next {
            db_exec::traced(
                "SetPartyLeader",
                "UPDATE social_parties SET leader = $1 WHERE id = $2",
                2,
                || async {
                    let stmt = q::set_party_leader();
                    stmt.bind(tx, &next, &party.id).await
                },
            )
            .await?;
        } else {
            db_exec::traced(
                "DeleteParty",
                "DELETE FROM social_parties WHERE id = $1",
                1,
                || async {
                    let stmt = q::delete_party();
                    stmt.bind(tx, &party.id).await
                },
            )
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
    let occupants = db_exec::traced(
        "ListBenchSwapOccupants",
        "SELECT player_id FROM social_members WHERE party_id = $1 AND slot IN (0, $2) ORDER BY slot",
        2,
        || async { let stmt = q::list_bench_swap_occupants(); stmt.bind(tx, &party.id, &role_i32)
                .all().await },
    )
    .await?;
    let [_, active] = occupants.as_slice() else {
        return Err(Error::Conflict);
    };
    if player != party.leader && player != *active {
        return Err(Error::Conflict);
    }
    roster_changed(tx, party).await?;
    db_exec::traced(
        "SwapPartyBenchSlots",
        "UPDATE social_members SET slot = $1 - slot WHERE party_id = $2 AND slot IN (0, $1)",
        2,
        || async {
            let stmt = q::swap_party_bench_slots();
            stmt.bind(tx, &role_i32, &party.id).await
        },
    )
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
    let players: Vec<ReadyPlayer> = db_exec::traced(
        "ListActivePartyMembersForLaunch",
        "SELECT player_id, slot, preferences FROM social_members WHERE party_id = $1 AND slot > 0 ORDER BY slot",
        1,
        || async { let stmt = q::list_active_party_members_for_launch(); stmt.bind(tx, &party.id)
                .all().await },
    )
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
    let unavailable = db_exec::traced(
        "AnyPlayerInQueue",
        "SELECT EXISTS (SELECT 1 FROM queue_players WHERE player_id = ANY($1::uuid[]))::bool AS unavailable",
        1,
        || async { let stmt = q::any_player_in_queue(); stmt.bind(tx, &ids).one().await },
    )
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
        db_exec::traced(
            "CreateCoopReservation",
            "INSERT INTO reservations (id, region, deadline, state, expires_at, coop) VALUES ($1, $2, $3, 'starting', $4, true)",
            4,
            || async { let stmt = q::create_coop_reservation(); stmt.bind(tx, &check, region, &now, &expires_at).await },
    )
        .await?;
    }
    let expected_size = players.len() as i16;
    db_exec::traced(
        "CreateSocialTicket",
        "INSERT INTO tickets (id, expected_size, queued_at) VALUES ($1, $2, $3)",
        3,
        || async {
            let stmt = q::create_social_ticket();
            stmt.bind(tx, &check, &expected_size, &now).await
        },
    )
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
        db_exec::traced(
            "InsertSocialQueuePlayer",
            "INSERT INTO queue_players (player_id, ticket_id, preferences, flushed_at, locked_role, admission_traceparent, reservation_id, seat, accepted) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            9,
            || async { let stmt = q::insert_social_queue_player(); let json_arg = Json(&prefs_value); stmt.bind(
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
                ).await },
    )
        .await?;
    }
    invalidate_check(tx, party.id).await?;
    let ticket_id = Some(check);
    db_exec::traced(
        "MarkPartyLaunched",
        "UPDATE social_parties SET last_launch = $1, queue_ticket = $1 WHERE id = $2",
        2,
        || async {
            let stmt = q::mark_party_launched();
            stmt.bind(tx, &ticket_id, &party.id).await
        },
    )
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
            db_exec::traced(
                "InsertPlayerReport",
                "INSERT INTO player_reports (player_id, target_id, reason) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
                3,
                || async { let stmt = q::insert_player_report(); stmt.bind(&tx, &player, &target, &reason).await },
    )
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
            db_exec::traced(
                "UpsertPlayerMute",
                "INSERT INTO player_mutes (player_id, target_id, text_muted, voice_muted) VALUES ($1, $2, coalesce($3::boolean, false), coalesce($4::boolean, false)) ON CONFLICT (player_id, target_id) DO UPDATE SET text_muted = coalesce($3::boolean, player_mutes.text_muted), voice_muted = coalesce($4::boolean, player_mutes.voice_muted)",
                4,
                || async { let stmt = q::upsert_player_mute(); stmt.bind(&tx, &player, &target, &text, &voice).await },
    )
            .await?;
            db_exec::traced(
                "DeleteEmptyPlayerMute",
                "DELETE FROM player_mutes WHERE player_id = $1 AND target_id = $2 AND NOT text_muted AND NOT voice_muted",
                2,
                || async { let stmt = q::delete_empty_player_mute(); stmt.bind(&tx, &player, &target).await },
    )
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
                db_exec::traced(
                    "InsertChatBlock",
                    "INSERT INTO party_chat_blocks (player_id, blocked_player) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                    2,
                    || async { let stmt = q::insert_chat_block(); stmt.bind(&tx, &player, &other).await },
    )
                .await?;
            } else {
                db_exec::traced(
                    "DeleteChatBlock",
                    "DELETE FROM party_chat_blocks WHERE player_id = $1 AND blocked_player = $2",
                    2,
                    || async {
                        let stmt = q::delete_chat_block();
                        stmt.bind(&tx, &player, &other).await
                    },
                )
                .await?;
            }
        }
        SocialAction::CreateParty if found.is_none() => {
            let party = Uuid::new_v4();
            db_exec::traced(
                "CreateSocialParty",
                "INSERT INTO social_parties (id, leader) VALUES ($1, $2)",
                2,
                || async {
                    let stmt = q::create_social_party();
                    stmt.bind(&tx, &party, &player).await
                },
            )
            .await?;
            add_member(&tx, party, player).await?;
        }
        SocialAction::AcceptInvite { ref tag } | SocialAction::DeclineInvite { ref tag } => {
            let other = target(&tx, tag).await?;
            let invited = db_exec::traced_opt(
                "ConsumeSocialInvite",
                "DELETE FROM social_invites WHERE player_id = $1 AND inviter = $2 RETURNING party_id",
                2,
                || async { let stmt = q::consume_social_invite(); stmt.bind(&tx, &player, &other).opt().await },
    )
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
            let changed = db_exec::traced(
                "PromotePartyMemberIfInParty",
                "UPDATE social_parties SET leader = $1 WHERE id = $2 AND EXISTS (SELECT 1 FROM social_members WHERE party_id = $2 AND player_id = $1)",
                2,
                || async { let stmt = q::promote_party_member_if_in_party(); stmt.bind(tx, &other, &party.id).await },
    )
            .await?;
            if changed == 0 {
                return Err(Error::Conflict);
            }
            invalidate_check(tx, party.id).await?;
        }
        SocialAction::Invite { tag } if leader => {
            let other = target(tx, &tag).await?;
            let accepted = db_exec::traced(
                "ArePlayersAcceptedFriends",
                "SELECT EXISTS (SELECT 1 FROM friendships WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid) AND accepted)::bool AS accepted",
                2,
                || async { let stmt = q::are_players_accepted_friends(); stmt.bind(tx, &player, &other)
                        .one().await },
    )
            .await?;
            if !accepted || lobby(tx, other).await?.is_some() {
                return Err(Error::Conflict);
            }
            db_exec::traced(
                "UpsertSocialInvite",
                "INSERT INTO social_invites (party_id, player_id, inviter) VALUES ($1, $2, $3) ON CONFLICT (party_id, player_id) DO UPDATE SET inviter = excluded.inviter",
                3,
                || async { let stmt = q::upsert_social_invite(); stmt.bind(tx, &party.id, &other, &player).await },
    )
            .await?;
        }
        SocialAction::Claim { role } if role <= 5 => {
            let role = i16::from(role);
            let current = db_exec::traced(
                "GetSocialMemberSlot",
                "SELECT slot FROM social_members WHERE player_id = $1",
                1,
                || async {
                    let stmt = q::get_social_member_slot();
                    stmt.bind(tx, &player).one().await
                },
            )
            .await?;
            if current == role {
                return Ok(());
            }
            let available = db_exec::traced(
                "IsPartySlotAvailable",
                "SELECT (NOT EXISTS (SELECT 1 FROM social_members WHERE party_id = $1 AND slot = $2))::bool AS available",
                2,
                || async { let stmt = q::is_party_slot_available(); stmt.bind(tx, &party.id, &role).one().await },
    )
            .await?;
            if !available {
                return Err(Error::Conflict);
            }
            roster_changed(tx, &party).await?;
            db_exec::traced(
                "SetSocialMemberSlot",
                "UPDATE social_members SET slot = $1 WHERE player_id = $2",
                2,
                || async {
                    let stmt = q::set_social_member_slot();
                    stmt.bind(tx, &role, &player).await
                },
            )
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
            db_exec::traced(
                "StartPartyReadyCheck",
                "UPDATE social_parties SET active_check = $1, check_expires = $2, coop_check = $3 WHERE id = $4",
                4,
                || async { let stmt = q::start_party_ready_check(); stmt.bind(tx, &active_check, &check_expires, &coop_check, &party.id).await },
    )
            .await?;
        }
        SocialAction::Ready { check, preferences }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let value = serde_json::to_value(preferences).map_err(|_| Error::Conflict)?;
            let prefs = Some(Json(&value));
            let changed = db_exec::traced(
                "SetSocialMemberReadyPreferences",
                "UPDATE social_members SET preferences = $1 WHERE player_id = $2 AND slot > 0",
                2,
                || async {
                    let stmt = q::set_social_member_ready_preferences();
                    stmt.bind(tx, &prefs, &player).await
                },
            )
            .await?;
            if changed == 0 {
                return Err(Error::Conflict);
            }
        }
        SocialAction::CancelCheck { check }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let active = db_exec::traced(
                "IsSocialMemberActiveSlot",
                "SELECT (slot > 0)::bool AS active FROM social_members WHERE player_id = $1",
                1,
                || async {
                    let stmt = q::is_social_member_active_slot();
                    stmt.bind(tx, &player).one().await
                },
            )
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
