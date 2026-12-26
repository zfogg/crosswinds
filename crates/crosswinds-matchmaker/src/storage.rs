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
    db::storage as q,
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
    q::acquire_queue_write_lock(&mut *tx).await?;
    Ok(tx)
}

pub async fn identify(pool: &PgPool, bearer: Uuid) -> sqlx::Result<Uuid> {
    let digest = blake3::hash(bearer.as_bytes());
    if let Some(id) = q::find_player_by_credential(pool, Some(digest.as_bytes().as_slice())).await?
    {
        return Ok(id);
    }
    q::upsert_player_by_credential(pool, Uuid::new_v4(), Some(digest.as_bytes().as_slice())).await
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
    let result = q::record_party_occasions(
        &mut **tx,
        party,
        player,
        now(),
        mode == Some(RoomMode::Arena),
        mode.is_none(),
        peers,
    )
    .await;
    match result {
        Ok(rows_affected) => {
            event.attribute("party.pairs_added", rows_affected as i64);
            event.finish(
                if rows_affected > 0 {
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
    let existing = q::player_exists_in_queue(&mut *tx, player).await?;
    if existing {
        return Ok(true);
    }
    let party = entry.party.as_deref().and_then(party_code);
    let (expected, code) = party.map_or((1, None), |(size, id)| (size, Some(id)));
    let time = now();
    let ticket_row =
        q::upsert_ticket_for_party(&mut *tx, Uuid::new_v4(), code, expected, time).await?;
    let (ticket, expected_size) = (ticket_row.id, ticket_row.expected_size);
    let stats = q::get_ticket_membership_stats(&mut *tx, entry.mode.name(), ticket).await?;
    if expected != expected_size || stats.count >= i64::from(expected) || stats.incompatible {
        return Ok(false);
    }
    if let Some(code) = code {
        let peers = q::list_ticket_player_ids(&mut *tx, ticket).await?;
        record_party_join(&mut tx, code, player, &peers, Some(entry.mode)).await?;
    }
    let entry_json =
        serde_json::to_value(entry).map_err(|err| sqlx::Error::Encode(Box::new(err)))?;
    q::insert_queue_player(
        &mut *tx,
        player,
        ticket,
        Json(&entry_json),
        time,
        admission_traceparent,
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn status(pool: &PgPool, player: Uuid) -> sqlx::Result<QueueStatus> {
    let time = now();
    q::touch_queue_player_flushed_at(pool, time, player).await?;
    let Some(row) = q::get_queue_entry_status(pool, player).await? else {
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
        let affected =
            q::delete_declined_reservation_players(&mut **tx, reservation, remove).await?;
        q::delete_empty_tickets(&mut **tx, &affected).await?;
        q::shrink_partial_tickets(&mut **tx, &affected).await?;
    }
    q::release_reservation_queue_players(&mut **tx, now(), Some(reservation)).await?;
    q::cancel_reservation(&mut **tx, reservation).await?;
    Ok(())
}

pub(crate) async fn cancel_social_ticket(
    tx: &mut Transaction<'_, Postgres>,
    ticket: Uuid,
) -> sqlx::Result<()> {
    let assignment = q::get_ticket_reservation_state(&mut **tx, ticket).await?;
    if matches!(&assignment, Some(row) if row.reservation_id.is_some() && row.state.as_deref() == Some("assigned"))
    {
        return Ok(());
    }
    if let Some(row) = assignment
        && let Some(reservation) = row.reservation_id
    {
        let players = q::list_ticket_player_ids(&mut **tx, ticket).await?;
        release(tx, reservation, &players).await?;
    }
    q::delete_ticket_by_id(&mut **tx, ticket).await?;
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
    let row = q::get_queue_cancellation_info(&mut *tx, player).await?;
    let queued_at = match row {
        Some(row) if row.reservation_id.is_some() && row.state.as_deref() == Some("ready") => {
            release(&mut tx, row.reservation_id.unwrap(), &[player]).await?;
            row.queued_at
        }
        Some(row) if row.reservation_id.is_none() => {
            q::delete_queue_player(&mut *tx, player).await?;
            q::delete_ticket_if_empty(&mut *tx, row.ticket_id).await?;
            row.queued_at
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
    let ready = q::find_active_ready_player(&mut *tx, player, reservation, time).await?;
    if ready.is_none() {
        return Ok(false);
    }
    if !accept {
        release(&mut tx, reservation, &[player]).await?;
    } else {
        q::accept_ready_check_player(&mut *tx, player).await?;
        q::start_reservation_if_all_accepted(
            &mut *tx,
            Some(time + STARTUP_LEASE_SECONDS),
            reservation,
        )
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
    let expired = q::list_expired_ready_reservations(&mut *tx, time).await?;
    for &reservation in &expired {
        let unready = q::list_unready_reservation_players(&mut *tx, Some(reservation)).await?;
        release(&mut tx, reservation, &unready).await?;
    }
    let queued = if observe {
        q::expire_stale_tickets_with_wait(&mut *tx, time - QUEUE_LEASE_SECONDS).await?
    } else {
        q::expire_stale_tickets(&mut *tx, time - QUEUE_LEASE_SECONDS).await?;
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

pub async fn waiting(pool: &PgPool) -> sqlx::Result<Vec<Ticket>> {
    let rows = q::list_waiting_queue_rows(pool).await?;
    let mut tickets = BTreeMap::new();
    for row in rows {
        let entry: QueueEntry = serde_json::from_value(row.preferences.0)
            .map_err(|err| sqlx::Error::Decode(Box::new(err)))?;
        let role_ratings: BTreeMap<usize, RoleRating> = serde_json::from_value(row.role_ratings.0)
            .map_err(|err| sqlx::Error::Decode(Box::new(err)))?;
        let ticket = tickets.entry(row.ticket_id).or_insert_with(|| Ticket {
            id: row.ticket_id,
            queued_at: row.queued_at,
            players: Vec::new(),
        });
        ticket.players.push(Player {
            id: row.player_id,
            rating: row.rating,
            uncertainty: row.uncertainty,
            entry,
            locked_role: row.locked_role.map(|role| role as u8),
            autofill_protected: row.autofill_protected,
            role_ratings: std::array::from_fn(|i| role_ratings.get(&(i + 1)).copied()),
        });
    }
    Ok(tickets.into_values().collect())
}

pub async fn reserve(pool: &PgPool, pair: &Pairing) -> sqlx::Result<Option<Uuid>> {
    let mut tx = edit(pool).await?;
    let eligible = q::list_eligible_players_for_reservation(
        &mut *tx,
        &pair.seats[..],
        &pair.tickets,
        now() - QUEUE_LEASE_SECONDS,
        pair.mode.name(),
    )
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
    q::create_ready_reservation(
        &mut *tx,
        reservation,
        &pair.region,
        now() + READY_SECONDS,
        season,
        arena,
    )
    .await?;
    q::assign_seats_to_reservation(&mut *tx, Some(reservation), &pair.seats[..]).await?;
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
    q::list_active_rooms(pool).await.map(|rows| {
        rows.into_iter()
            .map(|row| Room {
                id: row.id,
                region: row.region,
                state: row.state,
                port: row.port,
                expires_at: row.expires_at.unwrap_or(0),
                arena: row.arena,
                coop: row.coop,
            })
            .collect()
    })
}

pub async fn admission_contexts(pool: &PgPool, room: Uuid) -> sqlx::Result<Vec<String>> {
    q::list_admission_traceparents(pool, Some(room))
        .await
        .map(|rows| rows.into_iter().flatten().collect())
}

pub async fn assign_port(pool: &PgPool, room: &Room, ports: &[u16]) -> sqlx::Result<Option<u16>> {
    let mut tx = edit(pool).await?;
    let occupied: Vec<i32> = q::list_occupied_ports_in_region(&mut *tx, &room.region, Some(now()))
        .await?
        .into_iter()
        .flatten()
        .collect();
    let Some(port) = ports
        .iter()
        .copied()
        .find(|&port| !occupied.contains(&i32::from(port)))
    else {
        return Ok(None);
    };
    let leased = q::assign_port_to_reservation(&mut *tx, Some(i32::from(port)), room.id).await?;
    tx.commit().await?;
    Ok((leased != 0).then_some(port))
}

/// Release the port of a canceled reservation after its room process has stopped.
pub async fn clear_canceled_port(pool: &PgPool, room: Uuid) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    q::clear_canceled_reservation_port(&mut *tx, room).await?;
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
        q::set_player_invitation(
            &mut *tx,
            Some(invitation.as_slice()),
            Some(room),
            Some(seat as i16),
        )
        .await?;
    }
    let assigned =
        q::mark_reservation_assigned(&mut *tx, Some(now() + ROOM_LEASE_SECONDS), room).await?;
    tx.commit().await?;
    Ok(assigned != 0)
}

pub async fn published_ticket_times(pool: &PgPool, room: Uuid) -> sqlx::Result<Vec<i64>> {
    q::list_published_ticket_times(pool, Some(room)).await
}

pub async fn failed_room(pool: &PgPool, room: Uuid, requeue: bool) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    let coop = q::get_reservation_coop_flag(&mut *tx, room)
        .await?
        .unwrap_or(false);
    let requeue = requeue && !coop;
    let remove = if requeue {
        Vec::new()
    } else {
        q::list_reservation_player_ids(&mut *tx, Some(room)).await?
    };
    if requeue {
        q::touch_reservation_players_flushed_at(&mut *tx, now(), Some(room)).await?;
    }
    release(&mut tx, room, &remove).await?;
    tx.commit().await
}

pub async fn assigned_seat(pool: &PgPool, room: Uuid, player: Uuid) -> sqlx::Result<Option<i16>> {
    q::get_assigned_player_seat(pool, room, player)
        .await
        .map(Option::flatten)
}

pub async fn abandon_room(pool: &PgPool, room: Uuid, seats: &[i16]) -> sqlx::Result<()> {
    let mut tx = edit(pool).await?;
    let players = q::list_assigned_players_by_seats(&mut *tx, room, seats).await?;
    if !players.is_empty() {
        release(&mut tx, room, &players).await?;
    }
    tx.commit().await
}

pub async fn finish_coop(pool: &PgPool, room: Uuid) -> sqlx::Result<bool> {
    let mut tx = edit(pool).await?;
    let changed =
        q::finish_coop_reservation(&mut *tx, Some(now() + RESULTS_PORT_LEASE_SECONDS), room)
            .await?
            != 0;
    if changed {
        q::delete_tickets_for_reservation(&mut *tx, Some(room)).await?;
    }
    tx.commit().await?;
    Ok(changed)
}

fn seat_role(seat: usize) -> i16 {
    (seat % TEAM_SIZE + 1) as i16
}

#[derive(serde::Serialize)]
struct RoleRatingRow {
    player_id: Uuid,
    role: i16,
    rating: f64,
    uncertainty: f64,
    games: i64,
}

async fn save_role_ratings(
    tx: &mut Transaction<'_, Postgres>,
    rows: impl IntoIterator<Item = (Uuid, i16, RoleRating)>,
) -> sqlx::Result<()> {
    let payload: Vec<_> = rows
        .into_iter()
        .map(|(player_id, role, rating)| RoleRatingRow {
            player_id,
            role,
            rating: rating.rating,
            uncertainty: rating.uncertainty,
            games: rating.games,
        })
        .collect();
    if payload.is_empty() {
        return Ok(());
    }
    let json = serde_json::to_value(payload).map_err(|err| sqlx::Error::Encode(Box::new(err)))?;
    q::upsert_player_role_ratings(&mut **tx, Json(&json)).await?;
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
    let rows = q::list_teammate_ratings_for_players(db, ids).await?;
    Ok(History {
        groups: rows
            .into_iter()
            .map(|row| {
                (
                    row.members,
                    GroupRating {
                        effect: row.effect,
                        games: row.games,
                    },
                )
            })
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
        let json = serde_json::to_value(rows).map_err(|err| sqlx::Error::Encode(Box::new(err)))?;
        q::upsert_teammate_ratings(&mut **tx, Json(&json)).await?;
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
        q::upsert_quality_sample(&mut **tx, room, odds, gap, &seats).await?;
    }
    Ok(())
}

/// Calibrate conservatively from a recent, diverse sample of completed games.
/// An insufficient or non-diverse sample leaves the limits disabled.
pub async fn automatic_quality_limits(
    pool: &PgPool,
) -> sqlx::Result<crate::pairing::QualityLimits> {
    let rows = q::list_recent_quality_samples(pool, CALIBRATION_SAMPLE as i64).await?;
    let players: std::collections::BTreeSet<_> = rows
        .iter()
        .flat_map(|row| row.players.iter().copied())
        .collect();
    if rows.len() < CALIBRATION_MIN_MATCHES || players.len() < CALIBRATION_MIN_PLAYERS {
        return Ok(crate::pairing::QualityLimits::default());
    }
    let mut odds: Vec<_> = rows.iter().map(|row| row.win_odds_gap).collect();
    let mut gaps: Vec<_> = rows.iter().map(|row| row.role_gap).collect();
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
    let pending = q::has_pending_role_backfill(&mut *tx).await?;
    let mut report = RoleReplay::default();
    if pending {
        let results = q::list_campaign_results_for_backfill(&mut *tx).await?;
        let mut overall = BTreeMap::new();
        let mut roles = BTreeMap::new();
        let mut teammates = History::default();
        for row in results {
            let (match_id, winner, seats) = (row.match_id, row.winning_team, row.seats);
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
        q::mark_results_ratings_recorded(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(report)
}

#[derive(serde::Serialize)]
struct CombatSeatRow<'a> {
    player_id: Uuid,
    kills: i64,
    deaths: i64,
    assists: i64,
    hero_name: Option<&'a str>,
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
    let existing = crate::db::ladder::match_result_exists(&mut *tx, room).await?;
    if existing {
        return Ok(false);
    }
    let Some(arena) = q::get_assigned_non_coop_reservation_arena(&mut *tx, room).await? else {
        return Ok(false);
    };
    let players = q::list_result_players_for_reservation(&mut *tx, room).await?;
    if players.len() != MATCH_SIZE {
        return Ok(false);
    }
    let seats: Vec<_> = players.iter().map(|row| row.id).collect();
    let story_value = story
        .map(serde_json::to_value)
        .transpose()
        .map_err(|err| sqlx::Error::Encode(Box::new(err)))?;
    q::insert_match_result(
        &mut *tx,
        room,
        winner,
        &seats,
        story_value.as_ref().map(Json),
        combat.and_then(|combat| combat.map_name.as_deref()),
        !arena,
    )
    .await?;
    if let Some(combat) = combat {
        let combat_rows: Vec<_> = seats
            .iter()
            .zip(combat.seats.iter())
            .map(|(&player_id, stats)| CombatSeatRow {
                player_id,
                kills: i64::from(stats.kills),
                deaths: i64::from(stats.deaths),
                assists: i64::from(stats.assists),
                hero_name: stats.hero_name.as_deref(),
            })
            .collect();
        let combat_json =
            serde_json::to_value(combat_rows).map_err(|err| sqlx::Error::Encode(Box::new(err)))?;
        q::insert_campaign_combat_rows(
            &mut *tx,
            room,
            i64::from(combat.duration_seconds),
            Json(&combat_json),
        )
        .await?;
        if !combat.pairs.is_empty() {
            let pairs_json = serde_json::to_value(&combat.pairs)
                .map_err(|err| sqlx::Error::Encode(Box::new(err)))?;
            q::insert_campaign_relationships(&mut *tx, room, &seats, Json(&pairs_json)).await?;
        }
    }
    if !arena {
        crate::ladder::record_scores(&mut tx, room, &seats, winner).await?;
        let overall = std::array::from_fn(|i| WengLinRating {
            rating: players[i].rating,
            uncertainty: players[i].uncertainty,
        });
        let history = std::array::from_fn(|i| {
            Some(RoleRating {
                rating: players[i].role_rating?,
                uncertainty: players[i].role_uncertainty?,
                games: players[i].role_games?,
            })
        });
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
            players.iter().zip(updated_roles).map(|(player, role)| {
                (
                    player.id,
                    seat_role(player.seat.unwrap_or(0) as usize),
                    role,
                )
            }),
        )
        .await?;
        for (player, rating) in players.iter().zip(updated) {
            let pref: QueueEntry = serde_json::from_value(player.preferences.0.clone())
                .map_err(|err| sqlx::Error::Decode(Box::new(err)))?;
            let role = Some(seat_role(player.seat.unwrap_or(0) as usize) as u8);
            // Completing a preferred role clears protection. Flex preserves it.
            let protection = (pref.primary.is_some() || pref.secondary.is_some())
                .then_some(pref.primary != role && pref.secondary != role);
            q::update_player_rating_and_protection(
                &mut *tx,
                rating.rating,
                rating.uncertainty,
                protection,
                player.id,
            )
            .await?;
        }
    }
    q::delete_tickets_for_reservation(&mut *tx, Some(room)).await?;
    q::mark_reservation_finished(&mut *tx, Some(now() + RESULTS_PORT_LEASE_SECONDS), room).await?;
    tx.commit().await?;
    Ok(true)
}
