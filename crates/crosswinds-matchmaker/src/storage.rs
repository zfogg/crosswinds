use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use crosswinds_protocol::{
    RoomMode, TEAM_SIZE,
    matchmaking::{QueueEntry, QueueStatus},
};
use skillratings::weng_lin::{WengLinConfig, WengLinRating, expected_score_two_teams};
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    pairing::{Pairing, Player, Ticket},
    ratings::{self, MATCH_SIZE, RoleRating},
    teammates::{GroupRating, History},
};

pub const READY_SECONDS: i64 = 30;
const QUEUE_LEASE_SECONDS: i64 = 35;
const STARTUP_LEASE_SECONDS: i64 = 120;
const ROOM_LEASE_SECONDS: i64 = 4 * 3600;
// Leave time for the server to deliver the result and exit on its own.
const RESULTS_PORT_LEASE_SECONDS: i64 = 40;

pub(crate) fn startup_deadline(now: i64) -> i64 {
    now + STARTUP_LEASE_SECONDS
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    use sqlx::migrate::{Migrate, MigrateError};

    let migrator = sqlx::migrate!();
    let mut connection = pool.acquire().await?;
    let result = migrator.run(&mut *connection).await;
    if result.is_err() {
        // SQLx retains its session lock on migration failure.
        connection.close_on_drop();
    }
    if !matches!(result, Err(MigrateError::VersionMismatch(1))) {
        return result;
    }

    // The pre-LF Windows checkout applied identical SQL with mixed line endings.
    const LF: &str = "97696cf280e0b6495cf77549ca0219d5ca58cc9f3f062267730e6352efa955870b4a0c4c9cb4d088e608ca442c91b37b";
    const MIXED: &str = "916f354dec71ba9a3d04161ca17bd1d6a862082a5c2a0f4fb09248a768bfffca7996ca62b8811bc873ba12fd98fb4c34";
    let embedded = migrator
        .iter()
        .find(|migration| migration.version == 1)
        .map(|migration| migration.checksum.as_ref());
    sqlx::query(
        "UPDATE _sqlx_migrations SET checksum=decode($1,'hex')
         WHERE version=1 AND success AND checksum=decode($2,'hex') AND decode($1,'hex')=$3",
    )
    .bind(LF)
    .bind(MIXED)
    .bind(embedded)
    .execute(&mut *connection)
    .await?;
    connection.unlock().await?;
    migrator.run(&mut *connection).await
}

// A transaction holds this lock only while it updates queue membership, never
// while Rust scores matches or while a room process starts.
pub(crate) async fn edit(pool: &PgPool) -> sqlx::Result<Transaction<'_, Postgres>> {
    let acquire = gotel::process::Span::start("db.begin");
    let begun = pool.begin().await;
    crate::finish_span!(
        acquire,
        "db.begin",
        if begun.is_ok() { "begun" } else { "failed" },
        begun.as_ref().err().map(|_| "db.begin"),
    );
    let mut tx = begun?;
    sqlx::query("SELECT pg_advisory_xact_lock(43524401760411)")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

pub async fn identify(pool: &PgPool, bearer: Uuid) -> sqlx::Result<Uuid> {
    use gotel::{opentelemetry::Context, sequel::Dialect, tracers::sqlx09::Tracer};
    use sqlx::{SqlSafeStr, SqlStr};
    use std::sync::OnceLock;

    const FIND: &str = "SELECT id FROM players WHERE credential = $1";
    const UPSERT: &str = "INSERT INTO players (id, credential) VALUES ($1, $2)
         ON CONFLICT (credential) DO UPDATE SET credential = excluded.credential RETURNING id";
    static TRACER: OnceLock<Tracer> = OnceLock::new();

    let digest = blake3::hash(bearer.as_bytes());
    let find = |sql: SqlStr| {
        sqlx::query_scalar(sql)
            .bind(digest.as_bytes().as_slice())
            .fetch_optional(pool)
    };
    let upsert = |sql: SqlStr| {
        sqlx::query_scalar(sql)
            .bind(Uuid::new_v4())
            .bind(digest.as_bytes().as_slice())
            .fetch_one(pool)
    };
    if let Some(app) = gotel::process::application() {
        let tracer = TRACER.get_or_init(|| {
            Tracer::new(app, "postgresql", Dialect::PostgreSql, "campaign")
                .expect("static database naming")
        });
        let context = Context::current();
        if let Some(id) = tracer
            .query(&context, "PlayerByCredential", FIND, 1, find)
            .await?
        {
            return Ok(id);
        }
        return tracer
            .query(&context, "UpsertPlayerCredential", UPSERT, 2, upsert)
            .await;
    }

    if let Some(id) = find(FIND.into_sql_str()).await? {
        return Ok(id);
    }
    upsert(UPSERT.into_sql_str()).await
}

pub fn party_code(code: &str) -> Option<(i16, Uuid)> {
    let (size, code) = code.split_once('-')?;
    let size = size.parse().ok()?;
    (2..=5)
        .contains(&size)
        .then_some((size, Uuid::parse_str(code).ok()?))
}

/// Record when a pair first belongs to this party. Social parties span modes.
pub(crate) async fn record_party_join(
    tx: &mut Transaction<'_, Postgres>,
    party: Uuid,
    player: Uuid,
    peers: &[Uuid],
    mode: Option<RoomMode>,
) -> sqlx::Result<()> {
    if peers.is_empty() {
        return Ok(());
    }
    let event = gotel::process::Span::start("party.membership_recorded");
    event.attribute("game.mode", mode.map_or("shared", RoomMode::name));
    let result = sqlx::query(
        "INSERT INTO party_occasions (party_id,low_player,high_player,joined_at,arena,shared)
         SELECT $1,least($2,peer),greatest($2,peer),$3,$4,$5
         FROM unnest($6::uuid[]) AS members(peer) WHERE peer<>$2
         ON CONFLICT DO NOTHING",
    )
    .bind(party)
    .bind(player)
    .bind(now())
    .bind(mode == Some(RoomMode::Arena))
    .bind(mode.is_none())
    .bind(peers)
    .execute(&mut **tx)
    .await;
    match result {
        Ok(result) => {
            event.attribute("party.pairs_added", result.rows_affected() as i64);
            event.finish(
                if result.rows_affected() > 0 {
                    "recorded"
                } else {
                    "existing"
                },
                None,
            );
            Ok(())
        }
        Err(error) => {
            event.finish("failed", Some("db.party_membership"));
            Err(error)
        }
    }
}

pub async fn join(pool: &PgPool, player: Uuid, entry: QueueEntry) -> sqlx::Result<bool> {
    join_with_trace(pool, player, entry, None).await
}

/// Save the server's admission span context with the same transaction as the queue entry.
pub async fn join_with_trace(
    pool: &PgPool,
    player: Uuid,
    entry: QueueEntry,
    admission_traceparent: Option<&str>,
) -> sqlx::Result<bool> {
    let mut tx = edit(pool).await?;
    let existing: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM queue_players WHERE player_id = $1)")
            .bind(player)
            .fetch_one(&mut *tx)
            .await?;
    if existing {
        return Ok(true);
    }
    let party = entry.party.as_deref().and_then(party_code);
    let (expected, code) = party.map_or((1, None), |(size, id)| (size, Some(id)));
    let time = now();
    let (ticket, expected_size): (Uuid, i16) = sqlx::query_as(
        "INSERT INTO tickets (id, party_code, expected_size, queued_at)
         VALUES ($1,$2,$3,$4) ON CONFLICT (party_code) DO UPDATE SET party_code = excluded.party_code
         RETURNING id, expected_size",
    )
    .bind(Uuid::new_v4())
    .bind(code)
    .bind(expected)
    .bind(time)
    .fetch_one(&mut *tx)
    .await?;
    let (count, incompatible): (i64, bool) = sqlx::query_as(
        "SELECT count(*),coalesce(bool_or(coalesce(preferences->>'mode','Campaign')<>$2),false)
         FROM queue_players WHERE ticket_id=$1",
    )
    .bind(ticket)
    .bind(entry.mode.name())
    .fetch_one(&mut *tx)
    .await?;
    if expected != expected_size || count >= i64::from(expected) || incompatible {
        return Ok(false);
    }
    if let Some(code) = code {
        let peers: Vec<Uuid> =
            sqlx::query_scalar("SELECT player_id FROM queue_players WHERE ticket_id=$1")
                .bind(ticket)
                .fetch_all(&mut *tx)
                .await?;
        record_party_join(&mut tx, code, player, &peers, Some(entry.mode)).await?;
    }
    sqlx::query(
        "INSERT INTO queue_players (player_id,ticket_id,preferences,flushed_at,admission_traceparent) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(player)
    .bind(ticket)
    .bind(Json(entry))
    .bind(time)
    .bind(admission_traceparent)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

#[derive(sqlx::FromRow)]
struct EntryStatus {
    queued_at: i64,
    expected_size: i16,
    joined: i64,
    reservation_id: Option<Uuid>,
    state: Option<String>,
    deadline: Option<i64>,
    seat: Option<i16>,
    accepted: bool,
    accepted_count: i64,
    invitation: Option<Vec<u8>>,
    arena: bool,
}

pub async fn status(pool: &PgPool, player: Uuid) -> sqlx::Result<QueueStatus> {
    let time = now();
    sqlx::query("UPDATE queue_players SET flushed_at = $2 WHERE player_id = $1")
        .bind(player)
        .bind(time)
        .execute(pool)
        .await?;
    let row: Option<EntryStatus> = sqlx::query_as(
        "SELECT t.queued_at,t.expected_size,
           (SELECT count(*) FROM queue_players WHERE ticket_id=q.ticket_id) joined,
           q.reservation_id,r.state,r.deadline,q.seat,q.accepted,q.invitation,coalesce(r.arena,q.preferences->>'mode'='Arena',false) AS arena,
           (SELECT count(*) FROM queue_players WHERE reservation_id=q.reservation_id AND accepted) accepted_count
         FROM queue_players q JOIN tickets t ON t.id=q.ticket_id
         LEFT JOIN reservations r ON r.id=q.reservation_id WHERE q.player_id=$1",
    )
    .bind(player)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(QueueStatus::Idle);
    };
    let age_secs = time.saturating_sub(row.queued_at).max(0) as u64;
    let mode = if row.arena {
        RoomMode::Arena
    } else {
        RoomMode::Campaign
    };
    Ok(
        match (row.state.as_deref(), row.reservation_id, row.invitation) {
            (Some("ready"), Some(id), _) => QueueStatus::Ready {
                mode,
                match_id: id.to_string(),
                age_secs,
                remaining_secs: row.deadline.unwrap_or(time).saturating_sub(time).max(0) as u64,
                accepted: row.accepted_count as u8,
                you_accepted: row.accepted,
            },
            (Some("assigned"), Some(id), Some(invitation)) => {
                let seat = row.seat.expect("reservation has a seat") as u8;
                QueueStatus::Assigned {
                    mode,
                    match_id: id.to_string(),
                    role: seat % 5 + 1,
                    seat,
                    invitation,
                }
            }
            (Some(_), _, _) => QueueStatus::Starting { mode },
            (None, _, _) if row.joined < i64::from(row.expected_size) => QueueStatus::Party {
                mode,
                joined: row.joined as u8,
            },
            _ => QueueStatus::Searching { mode, age_secs },
        },
    )
}

async fn release(
    tx: &mut Transaction<'_, Postgres>,
    reservation: Uuid,
    remove: &[Uuid],
) -> sqlx::Result<()> {
    if !remove.is_empty() {
        let affected: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM queue_players WHERE reservation_id=$1 AND (player_id=ANY($2)
                OR ticket_id IN (SELECT party.queue_ticket FROM social_parties party
                    JOIN queue_players declined ON declined.ticket_id=party.queue_ticket
                    WHERE declined.reservation_id=$1 AND declined.player_id=ANY($2)))
             RETURNING ticket_id",
        )
        .bind(reservation)
        .bind(remove)
        .fetch_all(&mut **tx)
        .await?;
        sqlx::query(
            "DELETE FROM tickets t WHERE t.id=ANY($1)
             AND NOT EXISTS (SELECT 1 FROM queue_players q WHERE q.ticket_id=t.id)",
        )
        .bind(&affected)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "UPDATE tickets t SET expected_size=remaining.size, party_code=NULL
             FROM (SELECT ticket_id, count(*)::smallint AS size FROM queue_players
                   WHERE ticket_id=ANY($1) GROUP BY ticket_id) remaining
             WHERE t.id=remaining.ticket_id",
        )
        .bind(&affected)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query(
        "UPDATE queue_players SET reservation_id=NULL, seat=NULL, accepted=false, invitation=NULL, flushed_at=$2
         WHERE reservation_id=$1",
    )
    .bind(reservation)
    .bind(now())
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE reservations SET state='canceled' WHERE id=$1")
        .bind(reservation)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn cancel_social_ticket(
    tx: &mut Transaction<'_, Postgres>,
    ticket: Uuid,
) -> sqlx::Result<()> {
    let assignment: Option<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT q.reservation_id,r.state FROM queue_players q
         LEFT JOIN reservations r ON r.id=q.reservation_id WHERE q.ticket_id=$1 LIMIT 1",
    )
    .bind(ticket)
    .fetch_optional(&mut **tx)
    .await?;
    if matches!(&assignment, Some((Some(_), Some(state))) if state == "assigned") {
        return Ok(());
    }
    if let Some((Some(reservation), _)) = assignment {
        let players: Vec<Uuid> =
            sqlx::query_scalar("SELECT player_id FROM queue_players WHERE ticket_id=$1")
                .bind(ticket)
                .fetch_all(&mut **tx)
                .await?;
        release(tx, reservation, &players).await?;
    }
    sqlx::query("DELETE FROM tickets WHERE id=$1")
        .bind(ticket)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn cancel(pool: &PgPool, player: Uuid) -> sqlx::Result<bool> {
    cancel_with_wait(pool, player)
        .await
        .map(|(accepted, _)| accepted)
}

/// Return the enqueue timestamp when this cancellation actually removes an entry.
pub async fn cancel_with_wait(pool: &PgPool, player: Uuid) -> sqlx::Result<(bool, Option<i64>)> {
    let mut tx = edit(pool).await?;
    let row: Option<(Uuid, Option<Uuid>, Option<String>, i64)> = sqlx::query_as(
        "SELECT q.ticket_id,q.reservation_id,r.state,t.queued_at FROM queue_players q
         JOIN tickets t ON t.id=q.ticket_id
         LEFT JOIN reservations r ON r.id=q.reservation_id WHERE q.player_id=$1",
    )
    .bind(player)
    .fetch_optional(&mut *tx)
    .await?;
    let queued_at = match row {
        Some((_, Some(reservation), Some(state), queued_at)) if state == "ready" => {
            release(&mut tx, reservation, &[player]).await?;
            queued_at
        }
        Some((ticket, None, _, queued_at)) => {
            sqlx::query("DELETE FROM queue_players WHERE player_id=$1")
                .bind(player)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "DELETE FROM tickets t WHERE t.id=$1
                 AND NOT EXISTS (SELECT 1 FROM queue_players q WHERE q.ticket_id=t.id)",
            )
            .bind(ticket)
            .execute(&mut *tx)
            .await?;
            queued_at
        }
        Some(_) => return Ok((false, None)),
        None => return Ok((true, None)),
    };
    tx.commit().await?;
    Ok((true, Some(queued_at)))
}

pub async fn answer(
    pool: &PgPool,
    player: Uuid,
    reservation: Uuid,
    accept: bool,
) -> sqlx::Result<bool> {
    let mut tx = edit(pool).await?;
    let time = now();
    let ready: Option<Uuid> = sqlx::query_scalar(
        "SELECT q.player_id FROM queue_players q JOIN reservations r ON r.id=q.reservation_id
         WHERE q.player_id=$1 AND r.id=$2 AND r.state='ready' AND r.deadline>$3",
    )
    .bind(player)
    .bind(reservation)
    .bind(time)
    .fetch_optional(&mut *tx)
    .await?;
    if ready.is_none() {
        return Ok(false);
    }
    if !accept {
        release(&mut tx, reservation, &[player]).await?;
    } else {
        sqlx::query("UPDATE queue_players SET accepted=true WHERE player_id=$1")
            .bind(player)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE reservations SET state='starting',expires_at=$2 WHERE id=$1 AND
             (SELECT count(*) FROM queue_players WHERE reservation_id=$1 AND accepted)=10",
        )
        .bind(reservation)
        .bind(time + STARTUP_LEASE_SECONDS)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

pub async fn expire(pool: &PgPool) -> sqlx::Result<()> {
    expire_with_wait(pool, false).await.map(drop)
}

/// Remove stale entries and report a bounded number of enqueue timestamps when observed.
pub async fn expire_with_wait(pool: &PgPool, observe: bool) -> sqlx::Result<Vec<i64>> {
    let mut tx = edit(pool).await?;
    let time = now();
    let expired: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM reservations WHERE state='ready' AND deadline <= $1")
            .bind(time)
            .fetch_all(&mut *tx)
            .await?;
    for &reservation in &expired {
        let unready: Vec<Uuid> = sqlx::query_scalar(
            "SELECT player_id FROM queue_players WHERE reservation_id=$1 AND NOT accepted",
        )
        .bind(reservation)
        .fetch_all(&mut *tx)
        .await?;
        release(&mut tx, reservation, &unready).await?;
    }
    let queued = if observe {
        sqlx::query_scalar(
            "WITH expired AS (
                DELETE FROM tickets WHERE id IN (
                    SELECT ticket_id FROM queue_players WHERE reservation_id IS NULL AND flushed_at < $1
                ) RETURNING queued_at
             )
             SELECT queued_at FROM expired ORDER BY queued_at LIMIT 100",
        )
        .bind(time - QUEUE_LEASE_SECONDS)
        .fetch_all(&mut *tx)
        .await?
    } else {
        sqlx::query(
            "DELETE FROM tickets WHERE id IN (
                SELECT ticket_id FROM queue_players WHERE reservation_id IS NULL AND flushed_at < $1
             )",
        )
        .bind(time - QUEUE_LEASE_SECONDS)
        .execute(&mut *tx)
        .await?;
        Vec::new()
    };
    crate::ladder::finalize_seasons(&mut tx).await?;
    tx.commit().await?;
    if observe && !expired.is_empty() {
        let operation = gotel::process::Span::start("queue.decision");
        operation.attribute("queue.action", "ready_timeout");
        operation.attribute("queue.ready_checks", expired.len() as i64);
        operation.finish("expired", None);
    }
    Ok(queued)
}

#[derive(sqlx::FromRow)]
struct QueueRow {
    ticket_id: Uuid,
    queued_at: i64,
    player_id: Uuid,
    rating: f64,
    uncertainty: f64,
    preferences: Json<QueueEntry>,
    locked_role: Option<i16>,
    autofill_protected: bool,
    role_ratings: Json<BTreeMap<usize, RoleRating>>,
}

pub async fn waiting(pool: &PgPool) -> sqlx::Result<Vec<Ticket>> {
    let rows: Vec<QueueRow> = sqlx::query_as(
        "WITH eligible AS (
            SELECT t.id,t.queued_at FROM tickets t JOIN queue_players q ON q.ticket_id=t.id
            GROUP BY t.id HAVING count(*)=t.expected_size AND bool_and(q.reservation_id IS NULL)
         )
         SELECT q.ticket_id,e.queued_at,q.player_id,CASE WHEN q.preferences->>'mode'='Arena' THEN 25.0 ELSE p.rating END AS rating, CASE WHEN q.preferences->>'mode'='Arena' THEN 25.0/3 ELSE p.uncertainty END AS uncertainty,q.preferences,q.locked_role,p.autofill_protected,
            COALESCE((
                SELECT jsonb_object_agg(rr.role, jsonb_build_object(
                    'rating', rr.rating, 'uncertainty', rr.uncertainty, 'games', rr.games))
                FROM player_role_ratings rr WHERE rr.player_id=p.id
            ), '{}'::jsonb) AS role_ratings
         FROM eligible e JOIN queue_players q ON q.ticket_id=e.id JOIN players p ON p.id=q.player_id
         ORDER BY q.player_id",
    )
    .fetch_all(pool)
    .await?;
    let mut tickets = BTreeMap::new();
    for row in rows {
        let ticket = tickets.entry(row.ticket_id).or_insert_with(|| Ticket {
            id: row.ticket_id,
            queued_at: row.queued_at,
            players: Vec::new(),
        });
        ticket.players.push(Player {
            id: row.player_id,
            rating: row.rating,
            uncertainty: row.uncertainty,
            entry: row.preferences.0,
            locked_role: row.locked_role.map(|role| role as u8),
            autofill_protected: row.autofill_protected,
            role_ratings: std::array::from_fn(|i| row.role_ratings.0.get(&(i + 1)).copied()),
        });
    }
    Ok(tickets.into_values().collect())
}

pub async fn reserve(pool: &PgPool, pair: &Pairing) -> sqlx::Result<Option<Uuid>> {
    let mut tx = edit(pool).await?;
    let eligible: Vec<Uuid> = sqlx::query_scalar(
        "SELECT player_id FROM queue_players WHERE player_id=ANY($1)
         AND ticket_id=ANY($2) AND reservation_id IS NULL AND flushed_at >= $3
         AND coalesce(preferences->>'mode','Campaign')=$4",
    )
    .bind(&pair.seats[..])
    .bind(&pair.tickets)
    .bind(now() - QUEUE_LEASE_SECONDS)
    .bind(pair.mode.name())
    .fetch_all(&mut *tx)
    .await?;
    if eligible.len() != pair.seats.len() {
        return Ok(None);
    }
    let reservation = Uuid::new_v4();
    let arena = pair.mode == RoomMode::Arena;
    let season = if arena {
        None
    } else {
        Some(crate::ladder::current_season(&mut tx).await?)
    };
    sqlx::query(
        "INSERT INTO reservations (id,region,deadline,state,season_id,arena) VALUES ($1,$2,$3,'ready',$4,$5)",
    )
        .bind(reservation)
        .bind(&pair.region)
        .bind(now() + READY_SECONDS)
        .bind(season)
        .bind(arena)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE queue_players AS q SET reservation_id=$1, seat=assignment.seat-1
         FROM unnest($2::uuid[]) WITH ORDINALITY AS assignment(player,seat)
         WHERE q.player_id=assignment.player",
    )
    .bind(reservation)
    .bind(&pair.seats[..])
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(reservation))
}

#[derive(sqlx::FromRow)]
pub struct Room {
    pub id: Uuid,
    pub region: String,
    pub state: String,
    pub port: Option<i32>,
    pub expires_at: i64,
    pub arena: bool,
    pub coop: bool,
}

impl Room {
    pub fn mode(&self) -> RoomMode {
        if self.coop {
            RoomMode::Coop
        } else if self.arena {
            RoomMode::Arena
        } else {
            RoomMode::Campaign
        }
    }
}

pub async fn rooms(pool: &PgPool) -> sqlx::Result<Vec<Room>> {
    sqlx::query_as(
        "SELECT id,region,state,port,expires_at,arena,coop FROM reservations
         WHERE state IN ('starting','assigned') OR (state='canceled' AND port IS NOT NULL)
         ORDER BY deadline,id",
    )
    .fetch_all(pool)
    .await
}

pub async fn admission_contexts(pool: &PgPool, room: Uuid) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT admission_traceparent FROM queue_players
         WHERE reservation_id=$1 AND admission_traceparent IS NOT NULL
         ORDER BY seat LIMIT 10",
    )
    .bind(room)
    .fetch_all(pool)
    .await
}

pub async fn assign_port(pool: &PgPool, room: &Room, ports: &[u16]) -> sqlx::Result<Option<u16>> {
    let mut tx = edit(pool).await?;
    let occupied: Vec<i32> = sqlx::query_scalar(
        "SELECT port FROM reservations WHERE region=$1 AND port IS NOT NULL
         AND (state IN ('starting','assigned','canceled') OR (state='finished' AND expires_at > $2))",
    )
    .bind(&room.region)
    .bind(now())
    .fetch_all(&mut *tx)
    .await?;
    let Some(port) = ports
        .iter()
        .copied()
        .find(|&port| !occupied.contains(&i32::from(port)))
    else {
        return Ok(None);
    };
    let leased = sqlx::query("UPDATE reservations SET port=$2 WHERE id=$1 AND state='starting'")
        .bind(room.id)
        .bind(i32::from(port))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((leased.rows_affected() != 0).then_some(port))
}

/// Release the port of a canceled reservation after its room process has stopped.
pub async fn clear_canceled_port(pool: &PgPool, room: Uuid) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    sqlx::query("UPDATE reservations SET port=NULL WHERE id=$1 AND state='canceled'")
        .bind(room)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn publish(pool: &PgPool, room: Uuid, invitations: &[Vec<u8>]) -> sqlx::Result<()> {
    publish_room(pool, room, invitations).await.map(drop)
}

/// Return whether this call made the durable transition to assigned.
pub async fn publish_room(
    pool: &PgPool,
    room: Uuid,
    invitations: &[Vec<u8>],
) -> sqlx::Result<bool> {
    let mut tx = edit(pool).await?;
    for (seat, invitation) in invitations.iter().enumerate() {
        sqlx::query("UPDATE queue_players SET invitation=$3 WHERE reservation_id=$1 AND seat=$2")
            .bind(room)
            .bind(seat as i16)
            .bind(invitation)
            .execute(&mut *tx)
            .await?;
    }
    let assigned = sqlx::query(
        "UPDATE reservations SET state='assigned',expires_at=$2 WHERE id=$1 AND state='starting'",
    )
    .bind(room)
    .bind(now() + ROOM_LEASE_SECONDS)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(assigned.rows_affected() != 0)
}

pub async fn published_ticket_times(pool: &PgPool, room: Uuid) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar(
        "SELECT t.queued_at FROM tickets t WHERE EXISTS (
            SELECT 1 FROM queue_players q WHERE q.ticket_id=t.id AND q.reservation_id=$1
        )",
    )
    .bind(room)
    .fetch_all(pool)
    .await
}

pub async fn failed_room(pool: &PgPool, room: Uuid, requeue: bool) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    let coop: bool = sqlx::query_scalar("SELECT coop FROM reservations WHERE id=$1")
        .bind(room)
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or(false);
    let requeue = requeue && !coop;
    let remove = if requeue {
        Vec::new()
    } else {
        sqlx::query_scalar("SELECT player_id FROM queue_players WHERE reservation_id=$1")
            .bind(room)
            .fetch_all(&mut *tx)
            .await?
    };
    if requeue {
        sqlx::query("UPDATE queue_players SET flushed_at=$2 WHERE reservation_id=$1")
            .bind(room)
            .bind(now())
            .execute(&mut *tx)
            .await?;
    }
    release(&mut tx, room, &remove).await?;
    tx.commit().await
}

pub async fn assigned_seat(pool: &PgPool, room: Uuid, player: Uuid) -> sqlx::Result<Option<i16>> {
    sqlx::query_scalar(
        "SELECT q.seat FROM queue_players q JOIN reservations r ON r.id=q.reservation_id
         WHERE r.id=$1 AND q.player_id=$2 AND r.state='assigned'",
    )
    .bind(room)
    .bind(player)
    .fetch_optional(pool)
    .await
}

pub async fn abandon_room(pool: &PgPool, room: Uuid, seats: &[i16]) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    let players: Vec<Uuid> = sqlx::query_scalar(
        "SELECT q.player_id FROM queue_players q JOIN reservations r ON r.id=q.reservation_id
         WHERE r.id=$1 AND q.seat=ANY($2) AND r.state='assigned'",
    )
    .bind(room)
    .bind(seats)
    .fetch_all(&mut *tx)
    .await?;
    if !players.is_empty() {
        release(&mut tx, room, &players).await?;
    }
    tx.commit().await
}

pub async fn finish_coop(pool: &PgPool, room: Uuid) -> sqlx::Result<bool> {
    let mut tx = edit(pool).await?;
    let changed = sqlx::query("UPDATE reservations SET state='finished',expires_at=$2 WHERE id=$1 AND coop AND state='assigned'")
        .bind(room).bind(now()+RESULTS_PORT_LEASE_SECONDS).execute(&mut *tx).await?.rows_affected() != 0;
    if changed {
        sqlx::query("DELETE FROM tickets WHERE id IN (SELECT ticket_id FROM queue_players WHERE reservation_id=$1)")
            .bind(room).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(changed)
}

fn seat_role(seat: usize) -> i16 {
    (seat % TEAM_SIZE + 1) as i16
}

async fn save_role_ratings(
    tx: &mut Transaction<'_, Postgres>,
    rows: impl IntoIterator<Item = (Uuid, i16, RoleRating)>,
) -> sqlx::Result<()> {
    let mut ids = Vec::new();
    let mut roles = Vec::new();
    let mut ratings = Vec::new();
    let mut uncertainties = Vec::new();
    let mut games = Vec::new();
    for (id, role, rating) in rows {
        ids.push(id);
        roles.push(role);
        ratings.push(rating.rating);
        uncertainties.push(rating.uncertainty);
        games.push(rating.games);
    }
    sqlx::query(
        "INSERT INTO player_role_ratings (player_id,role,rating,uncertainty,games)
         SELECT * FROM unnest($1::uuid[], $2::smallint[], $3::float8[], $4::float8[], $5::bigint[])
         ON CONFLICT (player_id,role) DO UPDATE SET
            rating=EXCLUDED.rating, uncertainty=EXCLUDED.uncertainty, games=EXCLUDED.games",
    )
    .bind(ids)
    .bind(roles)
    .bind(ratings)
    .bind(uncertainties)
    .bind(games)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn teammate_history(pool: &PgPool, tickets: &[Ticket]) -> sqlx::Result<History> {
    let ids: Vec<_> = tickets
        .iter()
        .flat_map(|ticket| &ticket.players)
        .map(|player| player.id)
        .collect();
    if ids.len() < MATCH_SIZE {
        return Ok(History::default());
    }
    load_teammates(pool, &ids).await
}

async fn load_teammates<'a>(db: impl sqlx::PgExecutor<'a>, ids: &[Uuid]) -> sqlx::Result<History> {
    let rows: Vec<(Vec<Uuid>, f64, i64)> = sqlx::query_as(
        "SELECT members,effect,games FROM teammate_ratings WHERE members <@ $1::uuid[]",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(History {
        groups: rows
            .into_iter()
            .map(|(members, effect, games)| (members, GroupRating { effect, games }))
            .collect(),
    })
}

#[derive(serde::Serialize)]
struct GroupRow<'a> {
    members: &'a [Uuid],
    #[serde(flatten)]
    rating: GroupRating,
}

async fn save_teammates(tx: &mut Transaction<'_, Postgres>, history: &History) -> sqlx::Result<()> {
    let mut groups = history.groups.iter();
    loop {
        let rows: Vec<_> = groups
            .by_ref()
            .take(1_000)
            .map(|(members, &rating)| GroupRow { members, rating })
            .collect();
        if rows.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO teammate_ratings (members,effect,games)
             SELECT members,effect,games FROM jsonb_to_recordset($1::jsonb)
                 AS ratings(members uuid[], effect float8, games bigint)
             ON CONFLICT (members) DO UPDATE SET effect=EXCLUDED.effect,games=EXCLUDED.games",
        )
        .bind(Json(rows))
        .execute(&mut **tx)
        .await?;
    }
}

fn match_teams(seats: &[Uuid]) -> [[Uuid; TEAM_SIZE]; 2] {
    std::array::from_fn(|team| std::array::from_fn(|role| seats[team * TEAM_SIZE + role]))
}

fn tide_odds(inputs: &[WengLinRating; MATCH_SIZE]) -> f64 {
    expected_score_two_teams(
        &inputs[..TEAM_SIZE],
        &inputs[TEAM_SIZE..],
        &WengLinConfig::default(),
    )
    .0
}

fn record_teammates(history: &mut History, teams: [[Uuid; TEAM_SIZE]; 2], winner: i16, odds: f64) {
    let residual = f64::from(winner == 0) - odds;
    history.observe(teams[0], residual);
    history.observe(teams[1], -residual);
}

const CALIBRATION_SAMPLE: usize = 500;
const CALIBRATION_MIN_MATCHES: usize = 100;
const CALIBRATION_MIN_PLAYERS: usize = 40;

fn calibration_sample(
    seats: &[Uuid],
    ratings: &[WengLinRating; MATCH_SIZE],
    adjusted: &[WengLinRating; MATCH_SIZE],
    history: &[Option<RoleRating>; MATCH_SIZE],
) -> Option<(f64, f64, Vec<Uuid>)> {
    if !history.iter().all(|role| {
        role.is_some_and(|role| {
            role.games >= 8 && role.uncertainty < WengLinRating::new().uncertainty
        })
    }) {
        return None;
    }
    let worst = (0..TEAM_SIZE)
        .map(|role| (ratings[role].rating - ratings[TEAM_SIZE + role].rating).abs())
        .fold(0.0, f64::max);
    Some(((tide_odds(adjusted) - 0.5).abs(), worst, seats.to_vec()))
}

async fn save_calibration(
    tx: &mut Transaction<'_, Postgres>,
    room: Uuid,
    sample: Option<(f64, f64, Vec<Uuid>)>,
) -> sqlx::Result<()> {
    if let Some((odds, gap, seats)) = sample {
        sqlx::query(
            "INSERT INTO matchmaking_quality_samples (match_id, win_odds_gap, role_gap, players)
             VALUES ($1,$2,$3,$4) ON CONFLICT (match_id) DO UPDATE
             SET win_odds_gap=EXCLUDED.win_odds_gap, role_gap=EXCLUDED.role_gap, players=EXCLUDED.players",
        )
        .bind(room).bind(odds).bind(gap).bind(seats)
        .execute(&mut **tx).await?;
    }
    Ok(())
}

/// Calibrate conservatively from a recent, diverse sample of completed games.
/// An insufficient or non-diverse sample leaves the limits disabled.
pub async fn automatic_quality_limits(
    pool: &PgPool,
) -> sqlx::Result<crate::pairing::QualityLimits> {
    let rows: Vec<(f64, f64, Vec<Uuid>)> = sqlx::query_as(
        "SELECT s.win_odds_gap,s.role_gap,s.players
         FROM matchmaking_quality_samples s JOIN match_results r ON r.match_id=s.match_id
         ORDER BY r.recorded_at DESC,r.match_id DESC LIMIT $1",
    )
    .bind(CALIBRATION_SAMPLE as i64)
    .fetch_all(pool)
    .await?;
    let players: std::collections::BTreeSet<_> = rows
        .iter()
        .flat_map(|(_, _, players)| players.iter().copied())
        .collect();
    if rows.len() < CALIBRATION_MIN_MATCHES || players.len() < CALIBRATION_MIN_PLAYERS {
        return Ok(crate::pairing::QualityLimits::default());
    }
    let mut odds: Vec<_> = rows.iter().map(|row| row.0).collect();
    let mut gaps: Vec<_> = rows.iter().map(|row| row.1).collect();
    odds.sort_by(f64::total_cmp);
    gaps.sort_by(f64::total_cmp);
    // A generous 90th percentile avoids a feedback loop that steadily tightens
    // limits when the matcher starts filtering out worse candidates.
    let index = (rows.len() - 1) * 9 / 10;
    Ok(crate::pairing::QualityLimits {
        win_odds_gap: Some(odds[index].clamp(0.10, 0.40)),
        role_rating_gap: Some(gaps[index].clamp(5.0, 30.0)),
    })
}

#[derive(Debug, Default)]
pub struct RoleReplay {
    pub teammate_groups: usize,
    pub matches: u64,
    pub overall_squared_error: f64,
    pub role_squared_error: f64,
}

impl RoleReplay {
    fn record(
        &mut self,
        overall: &[WengLinRating; MATCH_SIZE],
        roles: &[WengLinRating; MATCH_SIZE],
        winner: i16,
    ) {
        let actual = if winner == 0 { 1.0 } else { 0.0 };
        let error = |inputs: &[WengLinRating; MATCH_SIZE]| {
            let (tide, _) = expected_score_two_teams(
                &inputs[..TEAM_SIZE],
                &inputs[TEAM_SIZE..],
                &WengLinConfig::default(),
            );
            (tide - actual).powi(2)
        };
        self.matches += 1;
        self.overall_squared_error += error(overall);
        self.role_squared_error += error(roles);
    }
}

/// Rebuild from the beginning whenever there are unprocessed results, including
/// results written by an older matchmaker during a rollback. The queue write lock
/// and single commit make the rebuild safe to retry after a failure.
pub async fn backfill_role_ratings(pool: &PgPool) -> sqlx::Result<RoleReplay> {
    let mut tx = edit(pool).await?;
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM match_results m JOIN reservations r ON r.id=m.match_id
           WHERE NOT r.arena AND NOT r.coop AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded))",
    )
    .fetch_one(&mut *tx)
    .await?;
    let mut report = RoleReplay::default();
    if pending {
        let results: Vec<(Uuid, i16, Vec<Uuid>)> = sqlx::query_as(
            "SELECT m.match_id,m.winning_team,m.seats FROM match_results m JOIN reservations r ON r.id=m.match_id
             WHERE NOT r.arena AND NOT r.coop ORDER BY m.recorded_at,m.match_id",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut overall = BTreeMap::new();
        let mut roles = BTreeMap::new();
        let mut teammates = History::default();
        for (match_id, winner, seats) in results {
            let baseline =
                std::array::from_fn(|i| overall.get(&seats[i]).copied().unwrap_or_default());
            let history = std::array::from_fn(|i| roles.get(&(seats[i], seat_role(i))).copied());
            let effective = std::array::from_fn(|i| ratings::effective(baseline[i], history[i]));
            let teams = match_teams(&seats);
            let effects = teams.map(|team| teammates.team(team));
            let adjusted = ratings::with_teammates(&effective, effects);
            save_calibration(
                &mut tx,
                match_id,
                calibration_sample(&seats, &effective, &adjusted, &history),
            )
            .await?;
            report.record(&baseline, &adjusted, winner);
            let next_overall = ratings::update_with_teammates(&baseline, winner, effects);
            let next_roles =
                ratings::update_roles_with_teammates(&baseline, &history, winner, effects);
            record_teammates(&mut teammates, teams, winner, tide_odds(&adjusted));
            for (i, id) in seats.into_iter().enumerate() {
                overall.insert(id, next_overall[i]);
                roles.insert((id, seat_role(i)), next_roles[i]);
            }
        }

        for chunk in roles.into_iter().collect::<Vec<_>>().chunks(1_000) {
            save_role_ratings(
                &mut tx,
                chunk.iter().map(|&((id, role), rating)| (id, role, rating)),
            )
            .await?;
        }
        save_teammates(&mut tx, &teammates).await?;
        report.teammate_groups = teammates.groups.len();
        sqlx::query(
            "UPDATE match_results m SET role_ratings_recorded=true, teammate_ratings_recorded=true, quality_sample_recorded=true
             FROM reservations r WHERE r.id=m.match_id AND NOT r.arena AND NOT r.coop
             AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded)",
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(report)
}

#[derive(sqlx::FromRow)]
struct ResultPlayer {
    id: Uuid,
    seat: i16,
    rating: f64,
    uncertainty: f64,
    preferences: Json<QueueEntry>,
    #[sqlx(flatten)]
    role: RoleColumns,
}

#[derive(sqlx::FromRow)]
struct RoleColumns {
    role_rating: Option<f64>,
    role_uncertainty: Option<f64>,
    role_games: Option<i64>,
}

impl RoleColumns {
    fn history(&self) -> Option<RoleRating> {
        Some(RoleRating {
            rating: self.role_rating?,
            uncertainty: self.role_uncertainty?,
            games: self.role_games?,
        })
    }
}

pub async fn result(pool: &PgPool, room: Uuid, winner: i16) -> sqlx::Result<bool> {
    result_with_story(pool, room, winner, None).await
}

pub async fn result_with_story(
    pool: &PgPool,
    room: Uuid,
    winner: i16,
    story: Option<&[crosswinds_protocol::campaign_result::BridgeOpening]>,
) -> sqlx::Result<bool> {
    result_with_details(pool, room, winner, story, None).await
}

pub async fn result_with_details(
    pool: &PgPool,
    room: Uuid,
    winner: i16,
    story: Option<&[crosswinds_protocol::campaign_result::BridgeOpening]>,
    combat: Option<&crosswinds_protocol::campaign_result::CampaignCombat>,
) -> sqlx::Result<bool> {
    if !matches!(winner, 0 | 1) {
        return Ok(false);
    }
    let mut tx = edit(pool).await?;
    let existing: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM match_results WHERE match_id=$1)")
            .bind(room)
            .fetch_one(&mut *tx)
            .await?;
    if existing {
        return Ok(false);
    }
    let Some(arena) = sqlx::query_scalar::<_, bool>(
        "SELECT arena FROM reservations WHERE id=$1 AND state='assigned' AND NOT coop",
    )
    .bind(room)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let players: Vec<ResultPlayer> = sqlx::query_as(
        "SELECT p.id,q.seat,p.rating,p.uncertainty,q.preferences,rr.rating AS role_rating,
            rr.uncertainty AS role_uncertainty,rr.games AS role_games
         FROM queue_players q JOIN players p ON q.player_id=p.id
         JOIN reservations r ON r.id=q.reservation_id
         LEFT JOIN player_role_ratings rr ON rr.player_id=p.id AND rr.role=q.seat % 5 + 1
         WHERE r.id=$1 AND r.state='assigned' AND q.seat IS NOT NULL
         ORDER BY q.seat",
    )
    .bind(room)
    .fetch_all(&mut *tx)
    .await?;
    if players.len() != MATCH_SIZE {
        return Ok(false);
    }
    let seats: Vec<_> = players.iter().map(|row| row.id).collect();
    sqlx::query(
        "INSERT INTO match_results (match_id,winning_team,seats,bridge_story,map_name,role_ratings_recorded,teammate_ratings_recorded,quality_sample_recorded) VALUES ($1,$2,$3,$4,$5,$6,$6,$6)",
    )
    .bind(room)
    .bind(winner)
    .bind(&seats)
    .bind(story.map(Json))
    .bind(combat.and_then(|combat| combat.map_name.as_deref()))
    .bind(!arena)
    .execute(&mut *tx)
    .await?;
    if let Some(combat) = combat {
        let kills = combat.seats.each_ref().map(|stats| i64::from(stats.kills));
        let deaths = combat.seats.each_ref().map(|stats| i64::from(stats.deaths));
        let assists = combat
            .seats
            .each_ref()
            .map(|stats| i64::from(stats.assists));
        let names = combat
            .seats
            .each_ref()
            .map(|stats| stats.hero_name.as_deref());
        sqlx::query(
            "INSERT INTO campaign_combat (match_id,player_id,kills,deaths,assists,playtime_seconds,hero_name)
             SELECT $1,player_id,kills,deaths,assists,$6,hero_name FROM
                 unnest($2::uuid[],$3::bigint[],$4::bigint[],$5::bigint[],$7::text[])
                 AS seat(player_id,kills,deaths,assists,hero_name)",
        )
        .bind(room)
        .bind(&seats)
        .bind(kills.as_slice())
        .bind(deaths.as_slice())
        .bind(assists.as_slice())
        .bind(i64::from(combat.duration_seconds))
        .bind(names.as_slice())
        .execute(&mut *tx)
        .await?;
        if !combat.pairs.is_empty() {
            sqlx::query(
                "INSERT INTO campaign_relationships
                 (match_id,first_player,second_player,shared_assists,first_kills,second_kills)
                 SELECT $1, ($2::uuid[])[pair.first+1], ($2::uuid[])[pair.second+1],
                     pair.shared_assists,pair.first_kills,pair.second_kills
                 FROM jsonb_to_recordset($3) AS pair(
                     first int,second int,shared_assists bigint,first_kills bigint,second_kills bigint)
                 WHERE pair.first >= 0 AND pair.first < pair.second AND pair.second < 10
                   AND ((pair.first/5 = pair.second/5 AND pair.first_kills=0 AND pair.second_kills=0)
                       OR (pair.first/5 <> pair.second/5 AND pair.shared_assists=0))
                 ON CONFLICT DO NOTHING",
            )
            .bind(room)
            .bind(&seats)
            .bind(Json(&combat.pairs))
            .execute(&mut *tx)
            .await?;
        }
    }
    if !arena {
        crate::ladder::record_scores(&mut tx, room, &seats, winner).await?;
        let overall = std::array::from_fn(|i| WengLinRating {
            rating: players[i].rating,
            uncertainty: players[i].uncertainty,
        });
        let history = std::array::from_fn(|i| players[i].role.history());
        let mut teammates = load_teammates(&mut *tx, &seats).await?;
        let teams = match_teams(&seats);
        let effects = teams.map(|team| teammates.team(team));
        let effective = std::array::from_fn(|i| ratings::effective(overall[i], history[i]));
        let adjusted = ratings::with_teammates(&effective, effects);
        let updated = ratings::update_with_teammates(&overall, winner, effects);
        let updated_roles =
            ratings::update_roles_with_teammates(&overall, &history, winner, effects);
        // The query can include former teammates now assigned to opposite sides.
        teammates.groups.retain(|members, _| {
            teams
                .iter()
                .any(|team| members.iter().all(|id| team.contains(id)))
        });
        record_teammates(&mut teammates, teams, winner, tide_odds(&adjusted));

        save_calibration(
            &mut tx,
            room,
            calibration_sample(&seats, &effective, &adjusted, &history),
        )
        .await?;
        save_teammates(&mut tx, &teammates).await?;
        save_role_ratings(
            &mut tx,
            players
                .iter()
                .zip(updated_roles)
                .map(|(player, role)| (player.id, seat_role(player.seat as usize), role)),
        )
        .await?;
        for (player, rating) in players.iter().zip(updated) {
            let pref = &player.preferences.0;
            let role = Some(seat_role(player.seat as usize) as u8);
            // Completing a preferred role clears protection. Flex preserves it.
            let protection = (pref.primary.is_some() || pref.secondary.is_some())
                .then_some(pref.primary != role && pref.secondary != role);
            sqlx::query(
                "UPDATE players SET rating=$2,uncertainty=$3,
                autofill_protected=COALESCE($4,autofill_protected) WHERE id=$1",
            )
            .bind(player.id)
            .bind(rating.rating)
            .bind(rating.uncertainty)
            .bind(protection)
            .execute(&mut *tx)
            .await?;
        }
    }
    sqlx::query(
        "DELETE FROM tickets WHERE id IN (SELECT ticket_id FROM queue_players WHERE reservation_id=$1)",
    )
    .bind(room).execute(&mut *tx).await?;
    sqlx::query("UPDATE reservations SET state='finished',expires_at=$2 WHERE id=$1")
        .bind(room)
        .bind(now() + RESULTS_PORT_LEASE_SECONDS)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
