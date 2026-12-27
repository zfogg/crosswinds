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

use crate::storage;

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
    sqlx::query_as("SELECT p.* FROM social_parties p JOIN social_members m ON m.party_id=p.id WHERE m.player_id=$1")
        .bind(player).fetch_optional(&mut **tx).await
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
    sqlx::query("UPDATE players SET social_seen_at=$2 WHERE id=$1 AND social_seen_at<$2-8")
        .bind(player)
        .bind(now)
        .execute(pool)
        .await?;
    sqlx::query("UPDATE social_members SET seen_at=$2 WHERE player_id=$1 AND seen_at<$2-8")
        .bind(player)
        .bind(now)
        .execute(pool)
        .await?;
    let candidate: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM social_members me JOIN social_parties p ON p.id=me.party_id
         JOIN social_members owner ON owner.player_id=p.leader
         WHERE me.player_id=$1 AND me.slot>0 AND p.queue_ticket IS NULL AND owner.seen_at<$2)",
    )
    .bind(player)
    .bind(now - PRESENCE_SECONDS)
    .fetch_one(pool)
    .await?;
    if !candidate {
        return Ok(false);
    }
    let mut tx = storage::edit(pool).await?;
    let promoted: Option<Uuid> = sqlx::query_scalar(
        "UPDATE social_parties p SET leader=$1 FROM social_members me, social_members owner
         WHERE me.party_id=p.id AND me.player_id=$1 AND me.slot>0 AND p.queue_ticket IS NULL
         AND owner.player_id=p.leader AND owner.seen_at<$2 RETURNING p.id",
    )
    .bind(player)
    .bind(now - PRESENCE_SECONDS)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(party) = promoted {
        invalidate_check(&mut tx, party).await?;
    }
    tx.commit().await?;
    Ok(promoted.is_some())
}

pub async fn view(pool: &PgPool, player: Uuid) -> sqlx::Result<SocialState> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let mut state = SocialState::default();
    let mutes: Vec<(i64, bool, bool)> = sqlx::query_as(
        "SELECT p.public_tag,m.text_muted,m.voice_muted
         FROM player_mutes m JOIN players p ON p.id=m.target_id
         WHERE m.player_id=$1 AND (m.text_muted OR m.voice_muted) ORDER BY p.public_tag",
    )
    .bind(player)
    .fetch_all(&mut *tx)
    .await?;
    state.mutes = mutes
        .into_iter()
        .map(
            |(tag, text, voice)| crosswinds_protocol::social::PlayerMute {
                tag: format!("{tag:06}"),
                text,
                voice,
            },
        )
        .collect();
    let friends: Vec<(String, i64, bool, bool, bool)> = sqlx::query_as(
        "SELECT p.display_name,p.public_tag,f.accepted,f.requester=$1,p.social_seen_at>$2
         FROM friendships f JOIN players p ON p.id=CASE WHEN low_player=$1 THEN high_player ELSE low_player END
         WHERE $1 IN (low_player,high_player) ORDER BY lower(p.display_name),p.public_tag",
    ).bind(player).bind(storage::now() - PRESENCE_SECONDS).fetch_all(&mut *tx).await?;
    for (name, tag, accepted, outgoing, online) in friends {
        let player = profile(name, tag);
        let list = if accepted {
            if online {
                state.online_friends.push(player.tag.clone());
            }
            &mut state.friends
        } else if outgoing {
            &mut state.outgoing_requests
        } else {
            &mut state.incoming_requests
        };
        list.push(player);
    }
    let now = storage::now();
    type ActiveMatchRow = (i64, Uuid, i64, Option<String>, Option<String>);
    let active_matches: Vec<ActiveMatchRow> = sqlx::query_as(
        "SELECT p.public_tag,
                r.id,
                COALESCE(q.flushed_at, r.deadline),
                q.preferences->>'mode',
                q.preferences->>'hero'
         FROM friendships f
         JOIN players p ON p.id = CASE WHEN f.low_player = $1 THEN f.high_player ELSE f.low_player END
         JOIN queue_players q ON q.player_id = p.id
         JOIN reservations r ON r.id = q.reservation_id
         WHERE $1 IN (f.low_player, f.high_player)
           AND f.accepted
           AND r.state = 'assigned'
           AND (r.expires_at IS NULL OR r.expires_at > $2)
           AND NOT EXISTS (SELECT 1 FROM match_results mr WHERE mr.match_id = r.id)
         ORDER BY COALESCE(q.flushed_at, r.deadline) DESC, p.public_tag",
    )
    .bind(player)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    for (tag, reservation_id, started_at, mode, hero) in active_matches {
        state.active_matches.push(FriendMatch {
            tag: format!("{tag:06}"),
            match_id: reservation_id.to_string(),
            mode: mode
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "Campaign".into()),
            hero: hero
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| "Live match".into()),
            started_at,
            policy: SpectatePolicy::Delayed,
            delay_seconds: 120,
            private_room: false,
        });
    }
    let invites: Vec<(String, i64)> = sqlx::query_as(
        "SELECT p.display_name,p.public_tag FROM social_invites i JOIN players p ON p.id=i.inviter
         WHERE i.player_id=$1 ORDER BY lower(p.display_name),p.public_tag",
    )
    .bind(player)
    .fetch_all(&mut *tx)
    .await?;
    state.invites = invites
        .into_iter()
        .map(|(name, tag)| profile(name, tag))
        .collect();
    state.blocked = sqlx::query_scalar::<_, i64>("SELECT p.public_tag FROM party_chat_blocks b JOIN players p ON p.id=b.blocked_player WHERE b.player_id=$1")
        .bind(player).fetch_all(&mut *tx).await?.into_iter().map(|tag| format!("{tag:06}")).collect();
    if let Some(lobby) = lobby(&mut tx, player).await? {
        state.messages = chat_history(&mut tx, lobby.id, player).await?;
        let check = lobby.check();
        let members: Vec<(String, i64, i16, bool, bool, bool)> = sqlx::query_as(
            "SELECT p.display_name,p.public_tag,m.slot,m.player_id=$2,m.preferences IS NOT NULL,
             EXISTS(SELECT 1 FROM queue_players q WHERE q.ticket_id=$3 AND q.player_id=m.player_id)
             FROM social_members m JOIN players p ON p.id=m.player_id WHERE m.party_id=$1
             ORDER BY m.slot=0,m.slot",
        )
        .bind(lobby.id)
        .bind(lobby.leader)
        .bind(lobby.queue_ticket)
        .fetch_all(&mut *tx)
        .await?;
        state.party = Some(Party {
            id: lobby.id.to_string(),
            members: members
                .into_iter()
                .map(|(name, tag, slot, leader, ready, queued)| PartyMember {
                    player: profile(name, tag),
                    role: slot as u8,
                    leader,
                    ready: check.is_some() && ready,
                    queued,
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
    let now = storage::now();
    let row: Option<(String, Option<i32>)> = sqlx::query_as(
        "SELECT r.region, r.port
         FROM reservations r
         WHERE r.id = $1
           AND r.state = 'assigned'
           AND r.port IS NOT NULL
           AND (r.expires_at IS NULL OR r.expires_at > $3)
           AND NOT EXISTS (SELECT 1 FROM match_results mr WHERE mr.match_id = r.id)
           AND EXISTS (
               SELECT 1
               FROM queue_players q
               JOIN friendships f ON f.accepted
                 AND ((f.low_player = $2 AND f.high_player = q.player_id)
                   OR (f.high_player = $2 AND f.low_player = q.player_id))
               WHERE q.reservation_id = r.id
           )",
    )
    .bind(reservation_id)
    .bind(viewer)
    .bind(now)
    .fetch_optional(pool)
    .await?;
    let Some((region, Some(port))) = row else {
        return Err(Error::Conflict);
    };
    let port = u16::try_from(port).map_err(|_| Error::Conflict)?;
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

async fn chat_history(
    tx: &mut Tx<'_>,
    party: Uuid,
    viewer: Uuid,
) -> sqlx::Result<Vec<PartyMessage>> {
    let rows: Vec<(i64, String, i64, String)> = sqlx::query_as(
        "SELECT c.id,p.display_name,p.public_tag,c.body
         FROM party_messages c JOIN players p ON p.id=c.sender JOIN social_members me ON me.player_id=$2
         WHERE c.party_id=$1 AND c.id>me.chat_after AND NOT EXISTS (
           SELECT 1 FROM party_chat_blocks b WHERE
           (b.player_id=$2 AND b.blocked_player=c.sender) OR (b.player_id=c.sender AND b.blocked_player=$2))
         ORDER BY c.id DESC LIMIT 24",
    ).bind(party).bind(viewer).fetch_all(&mut **tx).await?;
    Ok(rows
        .into_iter()
        .rev()
        .map(|(id, name, tag, body)| PartyMessage {
            id,
            sender: profile(name, tag),
            body,
        })
        .collect())
}

async fn send_chat(tx: &mut Tx<'_>, party: Uuid, player: Uuid, body: &str) -> Result<(), Error> {
    let body = body.trim();
    if !(1..=240).contains(&body.chars().count()) || body.chars().any(char::is_control) {
        return Err(Error::Conflict);
    }
    let inserted = sqlx::query(
        "INSERT INTO party_messages (party_id,sender,body)
         SELECT $1,$2,$3 WHERE NOT EXISTS (SELECT 1 FROM party_messages WHERE
             party_id=$1 AND sender=$2 AND sent_at>now()-interval '500 milliseconds')",
    )
    .bind(party)
    .bind(player)
    .bind(body)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Err(Error::Conflict);
    }
    sqlx::query(
        "DELETE FROM party_messages WHERE party_id=$1 AND id < (
        SELECT id FROM party_messages WHERE party_id=$1 ORDER BY id DESC OFFSET 63 LIMIT 1
    )",
    )
    .bind(party)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn report_chat(
    tx: &mut Tx<'_>,
    party: Uuid,
    player: Uuid,
    message: i64,
) -> Result<(), Error> {
    let report = sqlx::query(
        "INSERT INTO party_chat_reports (reporter,message_id,sender,body)
         SELECT $2,c.id,c.sender,c.body FROM party_messages c JOIN social_members me ON me.player_id=$2
         WHERE c.party_id=$1 AND c.id=$3 AND c.id>me.chat_after AND c.sender<>$2
         ON CONFLICT DO NOTHING",
    ).bind(party).bind(player).bind(message).execute(&mut **tx).await?;
    if report.rows_affected() == 0 {
        return Err(Error::Conflict);
    }
    Ok(())
}

async fn target(tx: &mut Tx<'_>, tag: &str) -> Result<Uuid, Error> {
    let tag = tag.parse::<i64>().map_err(|_| Error::Conflict)?;
    sqlx::query_scalar("SELECT id FROM players WHERE public_tag=$1")
        .bind(tag)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::Conflict)
}

async fn request_friend(tx: &mut Tx<'_>, player: Uuid, handle: &str) -> Result<(), Error> {
    let (name, tag) = handle.trim().rsplit_once('#').ok_or(Error::Conflict)?;
    let other = target(tx, tag).await?;
    let matches: bool =
        sqlx::query_scalar("SELECT lower(display_name)=lower($2) FROM players WHERE id=$1")
            .bind(other)
            .bind(name)
            .fetch_one(&mut **tx)
            .await?;
    if player == other || !matches {
        return Err(Error::Conflict);
    }
    check_friend_limit(tx, player, other).await?;
    sqlx::query(
        "INSERT INTO friendships (low_player,high_player,requester)
                 VALUES (least($1,$2),greatest($1,$2),$1) ON CONFLICT DO NOTHING",
    )
    .bind(player)
    .bind(other)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn check_friend_limit(tx: &mut Tx<'_>, first: Uuid, second: Uuid) -> Result<(), Error> {
    // Friendship edits share the advisory transaction lock, so competing
    // accepts cannot both claim the last available slot.
    let full: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM unnest(ARRAY[$1,$2]::uuid[]) AS each(id)
          WHERE (SELECT count(*) FROM friendships
                 WHERE accepted AND (low_player=each.id OR high_player=each.id)) >= $3)",
    )
    .bind(first)
    .bind(second)
    .bind(FRIEND_LIMIT as i64)
    .fetch_one(&mut **tx)
    .await?;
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
        let accepted: Option<bool> = sqlx::query_scalar(
            "SELECT accepted FROM friendships WHERE low_player=least($1,$2)
             AND high_player=greatest($1,$2) AND requester=$2",
        )
        .bind(player)
        .bind(other)
        .fetch_optional(&mut **tx)
        .await?;
        match accepted {
            Some(true) => return Ok(()),
            Some(false) => check_friend_limit(tx, player, other).await?,
            None => return Err(Error::Conflict),
        }
        let changed = sqlx::query(
            "UPDATE friendships SET accepted=true WHERE low_player=least($1,$2)
             AND high_player=greatest($1,$2) AND requester=$2",
        )
        .bind(player)
        .bind(other)
        .execute(&mut **tx)
        .await?;
        if changed.rows_affected() == 0 {
            return Err(Error::Conflict);
        }
    } else {
        sqlx::query(
            "DELETE FROM friendships WHERE low_player=least($1,$2) AND high_player=greatest($1,$2)",
        )
        .bind(player)
        .bind(other)
        .execute(&mut **tx)
        .await?;
        sqlx::query("DELETE FROM social_invites WHERE (inviter=$1 AND player_id=$2) OR (inviter=$2 AND player_id=$1)")
            .bind(player).bind(other).execute(&mut **tx).await?;
    }
    Ok(())
}

async fn invalidate_check(tx: &mut Tx<'_>, party: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE social_parties SET active_check=NULL,check_expires=NULL WHERE id=$1")
        .bind(party)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE social_members SET preferences=NULL WHERE party_id=$1")
        .bind(party)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn add_member(tx: &mut Tx<'_>, party: Uuid, player: Uuid) -> Result<(), Error> {
    let slot: i16 = sqlx::query_scalar(
        "SELECT slot::smallint FROM unnest(ARRAY[1,2,3,4,5,0]) WITH ORDINALITY AS available(slot,position)
         WHERE NOT EXISTS (SELECT 1 FROM social_members WHERE party_id=$1 AND social_members.slot=available.slot)
         ORDER BY position LIMIT 1",
    ).bind(party).fetch_optional(&mut **tx).await?.ok_or(Error::Conflict)?;
    sqlx::query("INSERT INTO social_members (party_id,player_id,slot) VALUES ($1,$2,$3)")
        .bind(party)
        .bind(player)
        .bind(slot)
        .execute(&mut **tx)
        .await?;
    let peers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT player_id FROM social_members WHERE party_id=$1 AND player_id<>$2",
    )
    .bind(party)
    .bind(player)
    .fetch_all(&mut **tx)
    .await?;
    storage::record_party_join(tx, party, player, &peers, None).await?;
    sqlx::query("DELETE FROM social_invites WHERE player_id=$1")
        .bind(player)
        .execute(&mut **tx)
        .await?;
    invalidate_check(tx, party).await?;
    Ok(())
}

async fn remove_member(tx: &mut Tx<'_>, party: &Lobby, player: Uuid) -> Result<(), Error> {
    roster_changed(tx, party).await?;
    let result = sqlx::query("DELETE FROM social_members WHERE party_id=$1 AND player_id=$2")
        .bind(party.id)
        .bind(player)
        .execute(&mut **tx)
        .await?;
    if result.rows_affected() == 0 {
        return Err(Error::Conflict);
    }
    sqlx::query("DELETE FROM social_invites WHERE party_id=$1 AND inviter=$2")
        .bind(party.id)
        .bind(player)
        .execute(&mut **tx)
        .await?;
    if player == party.leader {
        let next: Option<Uuid> = sqlx::query_scalar(
            "SELECT player_id FROM social_members WHERE party_id=$1 ORDER BY slot=0,slot LIMIT 1",
        )
        .bind(party.id)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(next) = next {
            sqlx::query("UPDATE social_parties SET leader=$2 WHERE id=$1")
                .bind(party.id)
                .bind(next)
                .execute(&mut **tx)
                .await?;
        } else {
            sqlx::query("DELETE FROM social_parties WHERE id=$1")
                .bind(party.id)
                .execute(&mut **tx)
                .await?;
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
    let occupants: Vec<Uuid> = sqlx::query_scalar(
        "SELECT player_id FROM social_members WHERE party_id=$1 AND slot IN (0,$2) ORDER BY slot",
    )
    .bind(party.id)
    .bind(role)
    .fetch_all(&mut **tx)
    .await?;
    let [_, active] = occupants.as_slice() else {
        return Err(Error::Conflict);
    };
    if player != party.leader && player != *active {
        return Err(Error::Conflict);
    }
    roster_changed(tx, party).await?;
    sqlx::query("UPDATE social_members SET slot=$2-slot WHERE party_id=$1 AND slot IN (0,$2)")
        .bind(party.id)
        .bind(role)
        .execute(&mut **tx)
        .await?;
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
    let players: Vec<ReadyPlayer> = sqlx::query_as(
        "SELECT player_id,slot,preferences FROM social_members WHERE party_id=$1 AND slot>0 ORDER BY slot",
    ).bind(party.id).fetch_all(&mut **tx).await?;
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
    let unavailable: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM queue_players WHERE player_id=ANY($1))")
            .bind(&ids)
            .fetch_one(&mut **tx)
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
        sqlx::query("INSERT INTO reservations (id,region,deadline,state,expires_at,coop) VALUES ($1,$2,$3,'starting',$4,true)")
            .bind(check).bind(region).bind(now).bind(storage::startup_deadline(now)).execute(&mut **tx).await?;
    }
    sqlx::query("INSERT INTO tickets (id,expected_size,queued_at) VALUES ($1,$2,$3)")
        .bind(check)
        .bind(players.len() as i16)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    for (player, slot, preferences) in players {
        sqlx::query("INSERT INTO queue_players (player_id,ticket_id,preferences,flushed_at,locked_role,admission_traceparent,reservation_id,seat,accepted)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(player).bind(check).bind(preferences).bind(now).bind(slot).bind(traceparent)
            .bind(region.as_ref().map(|_| check)).bind(region.as_ref().map(|_| slot-1)).bind(region.is_some())
            .execute(&mut **tx).await?;
    }
    invalidate_check(tx, party.id).await?;
    sqlx::query("UPDATE social_parties SET last_launch=$2,queue_ticket=$2 WHERE id=$1")
        .bind(party.id)
        .bind(check)
        .execute(&mut **tx)
        .await?;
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
            sqlx::query(
                "INSERT INTO player_reports (player_id,target_id,reason) VALUES ($1,$2,$3)
                 ON CONFLICT DO NOTHING",
            )
            .bind(player)
            .bind(target)
            .bind(reason)
            .execute(&mut *tx)
            .await?;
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
            sqlx::query(
                "INSERT INTO player_mutes (player_id,target_id,text_muted,voice_muted)
                 VALUES ($1,$2,coalesce($3,false),coalesce($4,false))
                 ON CONFLICT (player_id,target_id) DO UPDATE SET
                   text_muted=coalesce($3,player_mutes.text_muted),
                   voice_muted=coalesce($4,player_mutes.voice_muted)",
            )
            .bind(player)
            .bind(target)
            .bind(text)
            .bind(voice)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM player_mutes WHERE player_id=$1 AND target_id=$2
                 AND NOT text_muted AND NOT voice_muted",
            )
            .bind(player)
            .bind(target)
            .execute(&mut *tx)
            .await?;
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
                sqlx::query("INSERT INTO party_chat_blocks (player_id,blocked_player) VALUES ($1,$2) ON CONFLICT DO NOTHING")
                    .bind(player).bind(other).execute(&mut *tx).await?;
            } else {
                sqlx::query(
                    "DELETE FROM party_chat_blocks WHERE player_id=$1 AND blocked_player=$2",
                )
                .bind(player)
                .bind(other)
                .execute(&mut *tx)
                .await?;
            }
        }
        SocialAction::CreateParty if found.is_none() => {
            let party = Uuid::new_v4();
            sqlx::query("INSERT INTO social_parties (id,leader) VALUES ($1,$2)")
                .bind(party)
                .bind(player)
                .execute(&mut *tx)
                .await?;
            add_member(&mut tx, party, player).await?;
        }
        SocialAction::AcceptInvite { ref tag } | SocialAction::DeclineInvite { ref tag } => {
            let other = target(&mut tx, tag).await?;
            let invited: Option<Uuid> = sqlx::query_scalar(
                "DELETE FROM social_invites WHERE player_id=$1 AND inviter=$2 RETURNING party_id",
            )
            .bind(player)
            .bind(other)
            .fetch_optional(&mut *tx)
            .await?;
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
            let changed = sqlx::query(
                "UPDATE social_parties SET leader=$2 WHERE id=$1 AND EXISTS
                (SELECT 1 FROM social_members WHERE party_id=$1 AND player_id=$2)",
            )
            .bind(party.id)
            .bind(other)
            .execute(&mut **tx)
            .await?;
            if changed.rows_affected() == 0 {
                return Err(Error::Conflict);
            }
            invalidate_check(tx, party.id).await?;
        }
        SocialAction::Invite { tag } if leader => {
            let other = target(tx, &tag).await?;
            let accepted: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM friendships WHERE low_player=least($1,$2)
                 AND high_player=greatest($1,$2) AND accepted)",
            )
            .bind(player)
            .bind(other)
            .fetch_one(&mut **tx)
            .await?;
            if !accepted || lobby(tx, other).await?.is_some() {
                return Err(Error::Conflict);
            }
            sqlx::query(
                "INSERT INTO social_invites (party_id,player_id,inviter) VALUES ($1,$2,$3)
                         ON CONFLICT (party_id,player_id) DO UPDATE SET inviter=excluded.inviter",
            )
            .bind(party.id)
            .bind(other)
            .bind(player)
            .execute(&mut **tx)
            .await?;
        }
        SocialAction::Claim { role } if role <= 5 => {
            let role = i16::from(role);
            let current: i16 =
                sqlx::query_scalar("SELECT slot FROM social_members WHERE player_id=$1")
                    .bind(player)
                    .fetch_one(&mut **tx)
                    .await?;
            if current == role {
                return Ok(());
            }
            let available: bool = sqlx::query_scalar(
                "SELECT NOT EXISTS(SELECT 1 FROM social_members WHERE party_id=$1 AND slot=$2)",
            )
            .bind(party.id)
            .bind(role)
            .fetch_one(&mut **tx)
            .await?;
            if !available {
                return Err(Error::Conflict);
            }
            roster_changed(tx, &party).await?;
            sqlx::query("UPDATE social_members SET slot=$2 WHERE player_id=$1")
                .bind(player)
                .bind(role)
                .execute(&mut **tx)
                .await?;
        }
        SocialAction::SwapWithBench { role } if (1..=5).contains(&role) => {
            swap_with_bench(tx, &party, player, i16::from(role)).await?;
        }
        SocialAction::StartCheck | SocialAction::StartCoop
            if leader && party.queue_ticket.is_none() && party.check().is_none() =>
        {
            invalidate_check(tx, party.id).await?;
            sqlx::query("UPDATE social_parties SET active_check=$2,check_expires=$3,coop_check=$4 WHERE id=$1")
                .bind(party.id)
                .bind(Uuid::new_v4())
                .bind(storage::now() + 60)
                .bind(matches!(action, SocialAction::StartCoop))
                .execute(&mut **tx)
                .await?;
        }
        SocialAction::Ready { check, preferences }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let changed = sqlx::query(
                "UPDATE social_members SET preferences=$2 WHERE player_id=$1 AND slot>0",
            )
            .bind(player)
            .bind(Json(preferences))
            .execute(&mut **tx)
            .await?;
            if changed.rows_affected() == 0 {
                return Err(Error::Conflict);
            }
        }
        SocialAction::CancelCheck { check }
            if party.check() == Uuid::parse_str(&check).ok() && party.check().is_some() =>
        {
            let active: bool =
                sqlx::query_scalar("SELECT slot>0 FROM social_members WHERE player_id=$1")
                    .bind(player)
                    .fetch_one(&mut **tx)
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
