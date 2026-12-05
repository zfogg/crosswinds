use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use crosswinds_protocol::matchmaking::{QueueEntry, QueueStatus};
use skillratings::{
    Outcomes,
    weng_lin::{WengLinConfig, WengLinRating, weng_lin_two_teams},
};
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::pairing::{Pairing, Player, Ticket};

pub const READY_SECONDS: i64 = 30;
const QUEUE_LEASE_SECONDS: i64 = 35;
const STARTUP_LEASE_SECONDS: i64 = 120;
const ROOM_LEASE_SECONDS: i64 = 4 * 3600;
// Leave time for the server to deliver the result and exit on its own.
const RESULTS_PORT_LEASE_SECONDS: i64 = 40;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!().run(pool).await
}

// A transaction holds this lock only while it updates queue membership, never
// while Rust scores matches or while a room process starts.
async fn edit(pool: &PgPool) -> sqlx::Result<Transaction<'_, Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(43524401760411)")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

pub async fn identify(pool: &PgPool, bearer: Uuid) -> sqlx::Result<Uuid> {
    let digest = blake3::hash(bearer.as_bytes());
    if let Some(id) = sqlx::query_scalar("SELECT id FROM players WHERE credential = $1")
        .bind(digest.as_bytes().as_slice())
        .fetch_optional(pool)
        .await?
    {
        return Ok(id);
    }
    sqlx::query_scalar(
        "INSERT INTO players (id, credential) VALUES ($1, $2)
         ON CONFLICT (credential) DO UPDATE SET credential = excluded.credential RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(digest.as_bytes().as_slice())
    .fetch_one(pool)
    .await
}

pub fn party_code(code: &str) -> Option<(i16, Uuid)> {
    let (size, code) = code.split_once('-')?;
    let size = size.parse().ok()?;
    (2..=5)
        .contains(&size)
        .then_some((size, Uuid::parse_str(code).ok()?))
}

pub async fn join(pool: &PgPool, player: Uuid, entry: QueueEntry) -> sqlx::Result<bool> {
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
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM queue_players WHERE ticket_id = $1")
        .bind(ticket)
        .fetch_one(&mut *tx)
        .await?;
    if expected != expected_size || count >= i64::from(expected) {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO queue_players (player_id,ticket_id,preferences,flushed_at) VALUES ($1,$2,$3,$4)",
    )
    .bind(player)
    .bind(ticket)
    .bind(Json(entry))
    .bind(time)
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
           q.reservation_id,r.state,r.deadline,q.seat,q.accepted,q.invitation,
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
    Ok(
        match (row.state.as_deref(), row.reservation_id, row.invitation) {
            (Some("ready"), Some(id), _) => QueueStatus::Ready {
                match_id: id.to_string(),
                age_secs,
                remaining_secs: row.deadline.unwrap_or(time).saturating_sub(time).max(0) as u64,
                accepted: row.accepted_count as u8,
                you_accepted: row.accepted,
            },
            (Some("assigned"), Some(id), Some(invitation)) => {
                let seat = row.seat.expect("reservation has a seat") as u8;
                QueueStatus::Assigned {
                    match_id: id.to_string(),
                    role: seat % 5 + 1,
                    seat,
                    invitation,
                }
            }
            (Some(_), _, _) => QueueStatus::Starting,
            (None, _, _) if row.joined < i64::from(row.expected_size) => QueueStatus::Party {
                joined: row.joined as u8,
            },
            _ => QueueStatus::Searching { age_secs },
        },
    )
}

async fn release(
    tx: &mut Transaction<'_, Postgres>,
    reservation: Uuid,
    remove: &[Uuid],
) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM tickets WHERE id = ANY($1)")
        .bind(remove)
        .execute(&mut **tx)
        .await?;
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

pub async fn cancel(pool: &PgPool, player: Uuid) -> sqlx::Result<bool> {
    let mut tx = edit(pool).await?;
    let row: Option<(Uuid, Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT q.ticket_id,q.reservation_id,r.state FROM queue_players q
         LEFT JOIN reservations r ON r.id=q.reservation_id WHERE q.player_id=$1",
    )
    .bind(player)
    .fetch_optional(&mut *tx)
    .await?;
    match row {
        Some((ticket, Some(reservation), Some(state))) if state == "ready" => {
            release(&mut tx, reservation, &[ticket]).await?;
        }
        Some((ticket, None, _)) => {
            sqlx::query("DELETE FROM tickets WHERE id=$1")
                .bind(ticket)
                .execute(&mut *tx)
                .await?;
        }
        Some(_) => return Ok(false),
        None => return Ok(true),
    }
    tx.commit().await?;
    Ok(true)
}

pub async fn answer(
    pool: &PgPool,
    player: Uuid,
    reservation: Uuid,
    accept: bool,
) -> sqlx::Result<bool> {
    let mut tx = edit(pool).await?;
    let time = now();
    let ticket: Option<Uuid> = sqlx::query_scalar(
        "SELECT q.ticket_id FROM queue_players q JOIN reservations r ON r.id=q.reservation_id
         WHERE q.player_id=$1 AND r.id=$2 AND r.state='ready' AND r.deadline>$3",
    )
    .bind(player)
    .bind(reservation)
    .bind(time)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(ticket) = ticket else {
        return Ok(false);
    };
    if !accept {
        release(&mut tx, reservation, &[ticket]).await?;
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
    let mut tx = edit(pool).await?;
    let time = now();
    let expired: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM reservations WHERE state='ready' AND deadline <= $1")
            .bind(time)
            .fetch_all(&mut *tx)
            .await?;
    for reservation in expired {
        let unready: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT ticket_id FROM queue_players WHERE reservation_id=$1 AND NOT accepted",
        )
        .bind(reservation)
        .fetch_all(&mut *tx)
        .await?;
        release(&mut tx, reservation, &unready).await?;
    }
    sqlx::query(
        "DELETE FROM tickets WHERE id IN (
            SELECT ticket_id FROM queue_players WHERE reservation_id IS NULL AND flushed_at < $1
         )",
    )
    .bind(time - QUEUE_LEASE_SECONDS)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

#[derive(sqlx::FromRow)]
struct QueueRow {
    ticket_id: Uuid,
    queued_at: i64,
    player_id: Uuid,
    rating: f64,
    uncertainty: f64,
    preferences: Json<QueueEntry>,
}

pub async fn waiting(pool: &PgPool) -> sqlx::Result<Vec<Ticket>> {
    let rows: Vec<QueueRow> = sqlx::query_as(
        "WITH eligible AS (
            SELECT t.id,t.queued_at FROM tickets t JOIN queue_players q ON q.ticket_id=t.id
            GROUP BY t.id HAVING count(*)=t.expected_size AND bool_and(q.reservation_id IS NULL)
            ORDER BY t.queued_at,t.id LIMIT 96
         )
         SELECT q.ticket_id,e.queued_at,q.player_id,p.rating,p.uncertainty,q.preferences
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
        });
    }
    Ok(tickets.into_values().collect())
}

pub async fn reserve(pool: &PgPool, pair: &Pairing) -> sqlx::Result<Option<Uuid>> {
    let mut tx = edit(pool).await?;
    let eligible: Vec<Uuid> = sqlx::query_scalar(
        "SELECT player_id FROM queue_players WHERE player_id=ANY($1)
         AND ticket_id=ANY($2) AND reservation_id IS NULL AND flushed_at >= $3",
    )
    .bind(&pair.seats[..])
    .bind(&pair.tickets)
    .bind(now() - QUEUE_LEASE_SECONDS)
    .fetch_all(&mut *tx)
    .await?;
    if eligible.len() != pair.seats.len() {
        return Ok(None);
    }
    let reservation = Uuid::new_v4();
    sqlx::query("INSERT INTO reservations (id,region,deadline,state) VALUES ($1,$2,$3,'ready')")
        .bind(reservation)
        .bind(&pair.region)
        .bind(now() + READY_SECONDS)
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
}

pub async fn rooms(pool: &PgPool) -> sqlx::Result<Vec<Room>> {
    sqlx::query_as(
        "SELECT id,region,state,port,expires_at FROM reservations
         WHERE state IN ('starting','assigned') ORDER BY deadline,id",
    )
    .fetch_all(pool)
    .await
}

pub async fn assign_port(pool: &PgPool, room: &Room, ports: &[u16]) -> sqlx::Result<Option<u16>> {
    let mut tx = edit(pool).await?;
    let occupied: Vec<i32> = sqlx::query_scalar(
        "SELECT port FROM reservations WHERE region=$1 AND port IS NOT NULL
         AND (state IN ('starting','assigned') OR (state='finished' AND expires_at > $2))",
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
    sqlx::query("UPDATE reservations SET port=$2 WHERE id=$1 AND state='starting'")
        .bind(room.id)
        .bind(i32::from(port))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(port))
}

pub async fn publish(pool: &PgPool, room: Uuid, invitations: &[Vec<u8>]) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    for (seat, invitation) in invitations.iter().enumerate() {
        sqlx::query("UPDATE queue_players SET invitation=$3 WHERE reservation_id=$1 AND seat=$2")
            .bind(room)
            .bind(seat as i16)
            .bind(invitation)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "UPDATE reservations SET state='assigned',expires_at=$2 WHERE id=$1 AND state='starting'",
    )
    .bind(room)
    .bind(now() + ROOM_LEASE_SECONDS)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

pub async fn failed_room(pool: &PgPool, room: Uuid, requeue: bool) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    let remove = if requeue {
        Vec::new()
    } else {
        sqlx::query_scalar("SELECT DISTINCT ticket_id FROM queue_players WHERE reservation_id=$1")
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

pub async fn result(pool: &PgPool, room: Uuid, winner: i16) -> sqlx::Result<bool> {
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
    let players: Vec<(Uuid, f64, f64)> = sqlx::query_as(
        "SELECT p.id,p.rating,p.uncertainty FROM queue_players q JOIN players p ON q.player_id=p.id
         JOIN reservations r ON r.id=q.reservation_id WHERE r.id=$1 AND r.state='assigned'
         ORDER BY q.seat",
    )
    .bind(room)
    .fetch_all(&mut *tx)
    .await?;
    if players.len() != 10 {
        return Ok(false);
    }
    let ratings: Vec<_> = players
        .iter()
        .map(|&(_, rating, uncertainty)| WengLinRating {
            rating,
            uncertainty,
        })
        .collect();
    let (tide, gale) = weng_lin_two_teams(
        &ratings[..5],
        &ratings[5..],
        if winner == 0 {
            &Outcomes::WIN
        } else {
            &Outcomes::LOSS
        },
        &WengLinConfig::default(),
    );
    let seats: Vec<_> = players.iter().map(|row| row.0).collect();
    sqlx::query("INSERT INTO match_results (match_id,winning_team,seats) VALUES ($1,$2,$3)")
        .bind(room)
        .bind(winner)
        .bind(&seats)
        .execute(&mut *tx)
        .await?;
    for (id, rating) in seats.into_iter().zip(tide.into_iter().chain(gale)) {
        sqlx::query("UPDATE players SET rating=$2,uncertainty=$3 WHERE id=$1")
            .bind(id)
            .bind(rating.rating)
            .bind(rating.uncertainty)
            .execute(&mut *tx)
            .await?;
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
