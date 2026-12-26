use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use crosswinds_db::{
    client::GenericClient,
    queries::{ladder as ladder_q, storage as q},
    tokio_postgres::types::Json,
};
use crosswinds_protocol::{
    RoomMode, TEAM_SIZE,
    matchmaking::{QueueEntry, QueueStatus},
};
use skillratings::weng_lin::{WengLinConfig, WengLinRating, expected_score_two_teams};
use uuid::Uuid;

use crate::{
    db_exec::{self, DbClient, DbPool, DbResult, DbTx},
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

pub async fn migrate(pool: &DbPool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    db_exec::migrate(pool).await
}

// A transaction holds this lock only while it updates queue membership, never
// while Rust scores matches or while a room process starts.
pub(crate) async fn edit(client: &mut DbClient) -> DbResult<DbTx<'_>> {
    let acquire = gotel::process::Span::start("db.begin");
    let begun = client.transaction().await;
    crate::finish_span!(
        acquire,
        "db.begin",
        if begun.is_ok() { "begun" } else { "failed" },
        begun.as_ref().err().map(|_| "db.begin"),
    );
    let tx = begun?;
    db_exec::traced(
        "AcquireQueueWriteLock",
        "WITH lock AS (SELECT pg_advisory_xact_lock(43524401760411)) SELECT true AS locked FROM lock",
        0,
        || async { let stmt = q::acquire_queue_write_lock(); stmt.bind(&tx).one().await },
    )
    .await?;
    Ok(tx)
}

pub async fn identify(pool: &DbPool, bearer: Uuid) -> DbResult<Uuid> {
    let digest = blake3::hash(bearer.as_bytes());
    let credential = Some(digest.as_bytes().as_slice());
    let client = db_exec::get_client(pool).await?;
    if let Some(id) = db_exec::traced_opt(
        "FindPlayerByCredential",
        "SELECT id FROM players WHERE credential = $1",
        1,
        || async {
            let stmt = q::find_player_by_credential();
            stmt.bind(&client, &credential).opt().await
        },
    )
    .await?
    {
        return Ok(id);
    }
    let id = Uuid::new_v4();
    Ok(db_exec::traced(
        "UpsertPlayerByCredential",
        "INSERT INTO players (id, credential) VALUES ($1, $2) ON CONFLICT (credential) DO UPDATE SET credential = excluded.credential RETURNING id",
        2,
        || async { let stmt = q::upsert_player_by_credential(); stmt.bind(&client, &id, &credential)
                .one().await },
    )
    .await?)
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
    tx: &DbTx<'_>,
    party: Uuid,
    player: Uuid,
    peers: &[Uuid],
    mode: Option<RoomMode>,
) -> DbResult<()> {
    if peers.is_empty() {
        return Ok(());
    }
    let event = gotel::process::Span::start("party.membership_recorded");
    event.attribute("game.mode", mode.map_or("shared", RoomMode::name));
    let joined_at = now();
    let arena = mode == Some(RoomMode::Arena);
    let shared = mode.is_none();
    let result = db_exec::traced(
        "RecordPartyOccasions",
        "INSERT INTO party_occasions (party_id, low_player, high_player, joined_at, arena, shared) SELECT $1, least($2::uuid, members.peer), greatest($2::uuid, members.peer), $3, $4, $5 FROM unnest($6::uuid[]) AS members(peer) WHERE members.peer <> $2::uuid ON CONFLICT DO NOTHING",
        6,
        || async { let stmt = q::record_party_occasions(); stmt.bind(tx, &party, &player, &joined_at, &arena, &shared, &peers).await },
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
            Err(error.into())
        }
    }
}

pub async fn join(pool: &DbPool, player: Uuid, entry: QueueEntry) -> DbResult<bool> {
    join_with_trace(pool, player, entry, None).await
}

/// Save the server's admission span context with the same transaction as the queue entry.
pub async fn join_with_trace(
    pool: &DbPool,
    player: Uuid,
    entry: QueueEntry,
    admission_traceparent: Option<&str>,
) -> DbResult<bool> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let existing = db_exec::traced(
        "PlayerExistsInQueue",
        "SELECT EXISTS (SELECT 1 FROM queue_players WHERE player_id = $1)::bool AS exists",
        1,
        || async {
            let stmt = q::player_exists_in_queue();
            stmt.bind(&tx, &player).one().await
        },
    )
    .await?;
    if existing {
        return Ok(true);
    }
    let party = entry.party.as_deref().and_then(party_code);
    let (expected, code) = party.map_or((1, None), |(size, id)| (size, Some(id)));
    let time = now();
    let new_ticket_id = Uuid::new_v4();
    let ticket_row = db_exec::traced(
        "UpsertTicketForParty",
        "INSERT INTO tickets (id, party_code, expected_size, queued_at) VALUES ($1, $2, $3, $4) ON CONFLICT (party_code) DO UPDATE SET party_code = excluded.party_code RETURNING id, expected_size",
        4,
        || async { let stmt = q::upsert_ticket_for_party(); stmt.bind(&tx, &new_ticket_id, &code, &expected, &time)
                .one().await },
    )
    .await?;
    let (ticket, expected_size) = (ticket_row.id, ticket_row.expected_size);
    let mode_name = entry.mode.name();
    let stats = db_exec::traced(
        "GetTicketMembershipStats",
        "SELECT count(*)::bigint AS count, coalesce(bool_or(coalesce(preferences ->> 'mode', 'Campaign') <> $1::text), false)::bool AS incompatible FROM queue_players WHERE ticket_id = $2",
        2,
        || async { let stmt = q::get_ticket_membership_stats(); stmt.bind(&tx, &mode_name, &ticket)
                .one().await },
    )
    .await?;
    if expected != expected_size || stats.count >= i64::from(expected) || stats.incompatible {
        return Ok(false);
    }
    if let Some(code) = code {
        let peers = db_exec::traced(
            "ListTicketPlayerIds",
            "SELECT player_id FROM queue_players WHERE ticket_id = $1",
            1,
            || async {
                let stmt = q::list_ticket_player_ids();
                stmt.bind(&tx, &ticket).all().await
            },
        )
        .await?;
        record_party_join(&tx, code, player, &peers, Some(entry.mode)).await?;
    }
    let entry_json = serde_json::to_value(entry).expect("QueueEntry serializes to JSON");
    db_exec::traced(
        "InsertQueuePlayer",
        "INSERT INTO queue_players (player_id, ticket_id, preferences, flushed_at, admission_traceparent) VALUES ($1, $2, $3, $4, $5)",
        5,
        || async { let stmt = q::insert_queue_player(); let json_arg = Json(&entry_json); stmt.bind(
                &tx,
                &player,
                &ticket,
                &json_arg,
                &time,
                &admission_traceparent,
            ).await },
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn status(pool: &DbPool, player: Uuid) -> DbResult<QueueStatus> {
    let time = now();
    let client = db_exec::get_client(pool).await?;
    db_exec::traced(
        "TouchQueuePlayerFlushedAt",
        "UPDATE queue_players SET flushed_at = $1 WHERE player_id = $2",
        2,
        || async {
            let stmt = q::touch_queue_player_flushed_at();
            stmt.bind(&client, &time, &player).await
        },
    )
    .await?;
    let Some(row) = db_exec::traced_opt(
        "GetQueueEntryStatus",
        "SELECT t.queued_at, t.expected_size, (SELECT count(*) FROM queue_players q2 WHERE q2.ticket_id = q.ticket_id)::bigint AS joined, q.reservation_id, r.state, r.deadline, q.seat, q.accepted, q.invitation, coalesce(r.arena, (q.preferences ->> 'mode') = 'Arena', false)::bool AS arena, (SELECT count(*) FROM queue_players q3 WHERE q3.reservation_id = q.reservation_id AND q3.accepted)::bigint AS accepted_count FROM queue_players q JOIN tickets t ON t.id = q.ticket_id LEFT JOIN reservations r ON r.id = q.reservation_id WHERE q.player_id = $1",
        1,
        || async { let stmt = q::get_queue_entry_status(); stmt.bind(&client, &player).opt().await },
    )
    .await?
    else {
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

async fn release(tx: &DbTx<'_>, reservation: Uuid, remove: &[Uuid]) -> DbResult<()> {
    if !remove.is_empty() {
        let affected = db_exec::traced(
            "DeleteDeclinedReservationPlayers",
            "DELETE FROM queue_players qp WHERE qp.reservation_id = $1::uuid AND (qp.player_id = ANY($2::uuid[]) OR qp.ticket_id IN (SELECT party.queue_ticket FROM social_parties party JOIN queue_players declined ON declined.ticket_id = party.queue_ticket WHERE declined.reservation_id = $1::uuid AND declined.player_id = ANY($2::uuid[]))) RETURNING qp.ticket_id",
            2,
            || async { let stmt = q::delete_declined_reservation_players(); stmt.bind(tx, &reservation, &remove)
                    .all().await },
    )
        .await?;
        db_exec::traced(
            "DeleteEmptyTickets",
            "DELETE FROM tickets t WHERE t.id = ANY($1::uuid[]) AND NOT EXISTS (SELECT 1 FROM queue_players q WHERE q.ticket_id = t.id)",
            1,
            || async { let stmt = q::delete_empty_tickets(); stmt.bind(tx, &affected).await },
    )
        .await?;
        db_exec::traced(
            "ShrinkPartialTickets",
            "UPDATE tickets t SET expected_size = remaining.size, party_code = NULL FROM (SELECT ticket_id, count(*)::smallint AS size FROM queue_players WHERE ticket_id = ANY($1::uuid[]) GROUP BY ticket_id) remaining WHERE t.id = remaining.ticket_id",
            1,
            || async { let stmt = q::shrink_partial_tickets(); stmt.bind(tx, &affected).await },
    )
        .await?;
    }
    let flushed_at = now();
    let res_opt = Some(reservation);
    db_exec::traced(
        "ReleaseReservationQueuePlayers",
        "UPDATE queue_players SET reservation_id = NULL, seat = NULL, accepted = false, invitation = NULL, flushed_at = $1 WHERE reservation_id = $2",
        2,
        || async { let stmt = q::release_reservation_queue_players(); stmt.bind(tx, &flushed_at, &res_opt).await },
    )
    .await?;
    db_exec::traced(
        "CancelReservation",
        "UPDATE reservations SET state = 'canceled' WHERE id = $1",
        1,
        || async {
            let stmt = q::cancel_reservation();
            stmt.bind(tx, &reservation).await
        },
    )
    .await?;
    Ok(())
}

pub(crate) async fn cancel_social_ticket(tx: &DbTx<'_>, ticket: Uuid) -> DbResult<()> {
    let assignment = db_exec::traced_opt(
        "GetTicketReservationState",
        "SELECT q.reservation_id, r.state FROM queue_players q LEFT JOIN reservations r ON r.id = q.reservation_id WHERE q.ticket_id = $1 LIMIT 1",
        1,
        || async { let stmt = q::get_ticket_reservation_state(); stmt.bind(tx, &ticket).opt().await },
    )
    .await?;
    if matches!(&assignment, Some(row) if row.reservation_id.is_some() && row.state.as_deref() == Some("assigned"))
    {
        return Ok(());
    }
    if let Some(row) = assignment
        && let Some(reservation) = row.reservation_id
    {
        let players = db_exec::traced(
            "ListTicketPlayerIds",
            "SELECT player_id FROM queue_players WHERE ticket_id = $1",
            1,
            || async {
                let stmt = q::list_ticket_player_ids();
                stmt.bind(tx, &ticket).all().await
            },
        )
        .await?;
        release(tx, reservation, &players).await?;
    }
    db_exec::traced(
        "DeleteTicketById",
        "DELETE FROM tickets WHERE id = $1",
        1,
        || async {
            let stmt = q::delete_ticket_by_id();
            stmt.bind(tx, &ticket).await
        },
    )
    .await?;
    Ok(())
}

pub async fn cancel(pool: &DbPool, player: Uuid) -> DbResult<bool> {
    cancel_with_wait(pool, player)
        .await
        .map(|(accepted, _)| accepted)
}

/// Return the enqueue timestamp when this cancellation actually removes an entry.
pub async fn cancel_with_wait(pool: &DbPool, player: Uuid) -> DbResult<(bool, Option<i64>)> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let row = db_exec::traced_opt(
        "GetQueueCancellationInfo",
        "SELECT q.ticket_id, q.reservation_id, r.state, t.queued_at FROM queue_players q JOIN tickets t ON t.id = q.ticket_id LEFT JOIN reservations r ON r.id = q.reservation_id WHERE q.player_id = $1",
        1,
        || async { let stmt = q::get_queue_cancellation_info(); stmt.bind(&tx, &player).opt().await },
    )
    .await?;
    let queued_at = match row {
        Some(row) if row.reservation_id.is_some() && row.state.as_deref() == Some("ready") => {
            release(&tx, row.reservation_id.unwrap(), &[player]).await?;
            row.queued_at
        }
        Some(row) if row.reservation_id.is_none() => {
            db_exec::traced(
                "DeleteQueuePlayer",
                "DELETE FROM queue_players WHERE player_id = $1",
                1,
                || async {
                    let stmt = q::delete_queue_player();
                    stmt.bind(&tx, &player).await
                },
            )
            .await?;
            db_exec::traced(
                "DeleteTicketIfEmpty",
                "DELETE FROM tickets t WHERE t.id = $1 AND NOT EXISTS (SELECT 1 FROM queue_players q WHERE q.ticket_id = t.id)",
                1,
                || async { let stmt = q::delete_ticket_if_empty(); stmt.bind(&tx, &row.ticket_id).await },
    )
            .await?;
            row.queued_at
        }
        Some(_) => return Ok((false, None)),
        None => return Ok((true, None)),
    };
    tx.commit().await?;
    Ok((true, Some(queued_at)))
}

pub async fn answer(
    pool: &DbPool,
    player: Uuid,
    reservation: Uuid,
    accept: bool,
) -> DbResult<bool> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let time = now();
    let ready = db_exec::traced_opt(
        "FindActiveReadyPlayer",
        "SELECT q.player_id FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE q.player_id = $1 AND r.id = $2 AND r.state = 'ready' AND r.deadline > $3",
        3,
        || async { let stmt = q::find_active_ready_player(); stmt.bind(&tx, &player, &reservation, &time)
                .opt().await },
    )
    .await?;
    if ready.is_none() {
        return Ok(false);
    }
    if !accept {
        release(&tx, reservation, &[player]).await?;
    } else {
        db_exec::traced(
            "AcceptReadyCheckPlayer",
            "UPDATE queue_players SET accepted = true WHERE player_id = $1",
            1,
            || async {
                let stmt = q::accept_ready_check_player();
                stmt.bind(&tx, &player).await
            },
        )
        .await?;
        let expires_at = Some(time + STARTUP_LEASE_SECONDS);
        db_exec::traced(
            "StartReservationIfAllAccepted",
            "UPDATE reservations SET state = 'starting', expires_at = $1 WHERE id = $2 AND (SELECT count(*) FROM queue_players WHERE reservation_id = $2 AND accepted) = 10",
            2,
            || async { let stmt = q::start_reservation_if_all_accepted(); stmt.bind(&tx, &expires_at, &reservation).await },
    )
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

pub async fn expire(pool: &DbPool) -> DbResult<()> {
    expire_with_wait(pool, false).await.map(drop)
}

/// Remove stale entries and report a bounded number of enqueue timestamps when observed.
pub async fn expire_with_wait(pool: &DbPool, observe: bool) -> DbResult<Vec<i64>> {
    let mut client = db_exec::get_client(pool).await?;
    let mut tx = edit(&mut client).await?;
    let time = now();
    let expired = db_exec::traced(
        "ListExpiredReadyReservations",
        "SELECT id FROM reservations WHERE state = 'ready' AND deadline <= $1",
        1,
        || async {
            let stmt = q::list_expired_ready_reservations();
            stmt.bind(&tx, &time).all().await
        },
    )
    .await?;
    for &reservation in &expired {
        let res_opt = Some(reservation);
        let unready = db_exec::traced(
            "ListUnreadyReservationPlayers",
            "SELECT player_id FROM queue_players WHERE reservation_id = $1 AND NOT accepted",
            1,
            || async {
                let stmt = q::list_unready_reservation_players();
                stmt.bind(&tx, &res_opt).all().await
            },
        )
        .await?;
        release(&tx, reservation, &unready).await?;
    }
    let stale_before = time - QUEUE_LEASE_SECONDS;
    let queued = if observe {
        db_exec::traced(
            "ExpireStaleTicketsWithWait",
            "WITH expired AS (DELETE FROM tickets WHERE id IN (SELECT ticket_id FROM queue_players WHERE reservation_id IS NULL AND flushed_at < $1) RETURNING queued_at) SELECT queued_at FROM expired ORDER BY queued_at LIMIT 100",
            1,
            || async { let stmt = q::expire_stale_tickets_with_wait(); stmt.bind(&tx, &stale_before)
                    .all().await },
    )
        .await?
    } else {
        db_exec::traced(
            "ExpireStaleTickets",
            "DELETE FROM tickets WHERE id IN (SELECT ticket_id FROM queue_players WHERE reservation_id IS NULL AND flushed_at < $1)",
            1,
            || async { let stmt = q::expire_stale_tickets(); stmt.bind(&tx, &stale_before).await },
    )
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

pub async fn waiting(pool: &DbPool) -> DbResult<Vec<Ticket>> {
    let client = db_exec::get_client(pool).await?;
    let rows = db_exec::traced(
        "ListWaitingQueueRows",
        "WITH eligible AS (SELECT t.id, t.queued_at FROM tickets t JOIN queue_players q ON q.ticket_id = t.id GROUP BY t.id HAVING count(*) = t.expected_size AND bool_and(q.reservation_id IS NULL)) SELECT q.ticket_id, e.queued_at, q.player_id, CASE WHEN q.preferences ->> 'mode' = 'Arena' THEN 25.0 ELSE p.rating END::float8 AS rating, CASE WHEN q.preferences ->> 'mode' = 'Arena' THEN 25.0 / 3 ELSE p.uncertainty END::float8 AS uncertainty, q.preferences, q.locked_role, p.autofill_protected, coalesce((SELECT jsonb_object_agg(rr.role, jsonb_build_object('rating', rr.rating, 'uncertainty', rr.uncertainty, 'games', rr.games)) FROM player_role_ratings rr WHERE rr.player_id = p.id), '{}'::jsonb)::jsonb AS role_ratings FROM eligible e JOIN queue_players q ON q.ticket_id = e.id JOIN players p ON p.id = q.player_id ORDER BY q.player_id",
        0,
        || async { let stmt = q::list_waiting_queue_rows(); stmt.bind(&client).all().await },
    )
    .await?;
    let mut tickets = BTreeMap::new();
    for row in rows {
        let entry: QueueEntry =
            serde_json::from_value(row.preferences).expect("valid QueueEntry JSON in DB");
        let role_ratings: BTreeMap<usize, RoleRating> =
            serde_json::from_value(row.role_ratings).expect("valid RoleRating JSON in DB");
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

pub async fn reserve(pool: &DbPool, pair: &Pairing) -> DbResult<Option<Uuid>> {
    let mut client = db_exec::get_client(pool).await?;
    let mut tx = edit(&mut client).await?;
    let seats = &pair.seats[..];
    let fresh_after = now() - QUEUE_LEASE_SECONDS;
    let mode_name = pair.mode.name();
    let eligible = db_exec::traced(
        "ListEligiblePlayersForReservation",
        "SELECT player_id FROM queue_players WHERE player_id = ANY($1::uuid[]) AND ticket_id = ANY($2::uuid[]) AND reservation_id IS NULL AND flushed_at >= $3 AND coalesce(preferences ->> 'mode', 'Campaign') = $4::text",
        4,
        || async { let stmt = q::list_eligible_players_for_reservation(); stmt.bind(&tx, &seats, &pair.tickets, &fresh_after, &mode_name)
                .all().await },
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
    let deadline = now() + READY_SECONDS;
    db_exec::traced(
        "CreateReadyReservation",
        "INSERT INTO reservations (id, region, deadline, state, season_id, arena) VALUES ($1, $2, $3, 'ready', $4, $5)",
        5,
        || async { let stmt = q::create_ready_reservation(); stmt.bind(
                &tx,
                &reservation,
                &pair.region,
                &deadline,
                &season,
                &arena,
            ).await },
    )
    .await?;
    let res_opt = Some(reservation);
    db_exec::traced(
        "AssignSeatsToReservation",
        "UPDATE queue_players AS q SET reservation_id = $1, seat = (assignment.seat - 1)::smallint FROM unnest($2::uuid[]) WITH ORDINALITY AS assignment(player, seat) WHERE q.player_id = assignment.player",
        2,
        || async { let stmt = q::assign_seats_to_reservation(); stmt.bind(&tx, &res_opt, &seats).await },
    )
    .await?;
    tx.commit().await?;
    Ok(Some(reservation))
}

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

pub async fn rooms(pool: &DbPool) -> DbResult<Vec<Room>> {
    let client = db_exec::get_client(pool).await?;
    let rows = db_exec::traced(
        "ListActiveRooms",
        "SELECT id, region, state, port, expires_at, arena, coop FROM reservations WHERE state IN ('starting', 'assigned') OR (state = 'canceled' AND port IS NOT NULL) ORDER BY deadline, id",
        0,
        || async { let stmt = q::list_active_rooms(); stmt.bind(&client).all().await },
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Room {
            id: row.id,
            region: row.region,
            state: row.state,
            port: row.port,
            expires_at: row.expires_at.unwrap_or(0),
            arena: row.arena,
            coop: row.coop,
        })
        .collect())
}

pub async fn admission_contexts(pool: &DbPool, room: Uuid) -> DbResult<Vec<String>> {
    let client = db_exec::get_client(pool).await?;
    let res_opt = Some(room);
    Ok(db_exec::traced(
        "ListAdmissionTraceparents",
        "SELECT admission_traceparent FROM queue_players WHERE reservation_id = $1 AND admission_traceparent IS NOT NULL ORDER BY seat LIMIT 10",
        1,
        || async { let stmt = q::list_admission_traceparents(); stmt.bind(&client, &res_opt).all().await },
    )
    .await?)
}

pub async fn assign_port(pool: &DbPool, room: &Room, ports: &[u16]) -> DbResult<Option<u16>> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let now_opt = Some(now());
    let occupied = db_exec::traced(
        "ListOccupiedPortsInRegion",
        "SELECT port FROM reservations WHERE region = $1 AND port IS NOT NULL AND (state IN ('starting', 'assigned', 'canceled') OR (state = 'finished' AND expires_at > $2))",
        2,
        || async { let stmt = q::list_occupied_ports_in_region(); stmt.bind(&tx, &room.region, &now_opt)
                .all().await },
    )
    .await?;
    let Some(port) = ports
        .iter()
        .copied()
        .find(|&port| !occupied.contains(&i32::from(port)))
    else {
        return Ok(None);
    };
    let port_opt = Some(i32::from(port));
    let leased = db_exec::traced(
        "AssignPortToReservation",
        "UPDATE reservations SET port = $1 WHERE id = $2 AND state = 'starting'",
        2,
        || async {
            let stmt = q::assign_port_to_reservation();
            stmt.bind(&tx, &port_opt, &room.id).await
        },
    )
    .await?;
    tx.commit().await?;
    Ok((leased != 0).then_some(port))
}

/// Release the port of a canceled reservation after its room process has stopped.
pub async fn clear_canceled_port(pool: &DbPool, room: Uuid) -> DbResult<()> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    db_exec::traced(
        "ClearCanceledReservationPort",
        "UPDATE reservations SET port = NULL WHERE id = $1 AND state = 'canceled'",
        1,
        || async {
            let stmt = q::clear_canceled_reservation_port();
            stmt.bind(&tx, &room).await
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn publish(pool: &DbPool, room: Uuid, invitations: &[Vec<u8>]) -> DbResult<()> {
    publish_room(pool, room, invitations).await.map(drop)
}

/// Return whether this call made the durable transition to assigned.
pub async fn publish_room(pool: &DbPool, room: Uuid, invitations: &[Vec<u8>]) -> DbResult<bool> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let res_opt = Some(room);
    for (seat, invitation) in invitations.iter().enumerate() {
        let inv_opt = Some(invitation.as_slice());
        let seat_opt = Some(seat as i16);
        db_exec::traced(
            "SetPlayerInvitation",
            "UPDATE queue_players SET invitation = $1 WHERE reservation_id = $2 AND seat = $3",
            3,
            || async {
                let stmt = q::set_player_invitation();
                stmt.bind(&tx, &inv_opt, &res_opt, &seat_opt).await
            },
        )
        .await?;
    }
    let expires_at = Some(now() + ROOM_LEASE_SECONDS);
    let assigned = db_exec::traced(
        "MarkReservationAssigned",
        "UPDATE reservations SET state = 'assigned', expires_at = $1 WHERE id = $2 AND state = 'starting'",
        2,
        || async { let stmt = q::mark_reservation_assigned(); stmt.bind(&tx, &expires_at, &room).await },
    )
    .await?;
    tx.commit().await?;
    Ok(assigned != 0)
}

pub async fn published_ticket_times(pool: &DbPool, room: Uuid) -> DbResult<Vec<i64>> {
    let client = db_exec::get_client(pool).await?;
    let res_opt = Some(room);
    Ok(db_exec::traced(
        "ListPublishedTicketTimes",
        "SELECT t.queued_at FROM tickets t WHERE EXISTS (SELECT 1 FROM queue_players q WHERE q.ticket_id = t.id AND q.reservation_id = $1)",
        1,
        || async { let stmt = q::list_published_ticket_times(); stmt.bind(&client, &res_opt).all().await },
    )
    .await?)
}

pub async fn failed_room(pool: &DbPool, room: Uuid, requeue: bool) -> DbResult<()> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let coop = db_exec::traced_opt(
        "GetReservationCoopFlag",
        "SELECT coop FROM reservations WHERE id = $1",
        1,
        || async {
            let stmt = q::get_reservation_coop_flag();
            stmt.bind(&tx, &room).opt().await
        },
    )
    .await?
    .unwrap_or(false);
    let requeue = requeue && !coop;
    let res_opt = Some(room);
    let remove = if requeue {
        Vec::new()
    } else {
        db_exec::traced(
            "ListReservationPlayerIds",
            "SELECT player_id FROM queue_players WHERE reservation_id = $1",
            1,
            || async {
                let stmt = q::list_reservation_player_ids();
                stmt.bind(&tx, &res_opt).all().await
            },
        )
        .await?
    };
    if requeue {
        let flushed_at = now();
        db_exec::traced(
            "TouchReservationPlayersFlushedAt",
            "UPDATE queue_players SET flushed_at = $1 WHERE reservation_id = $2",
            2,
            || async {
                let stmt = q::touch_reservation_players_flushed_at();
                stmt.bind(&tx, &flushed_at, &res_opt).await
            },
        )
        .await?;
    }
    release(&tx, room, &remove).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn assigned_seat(pool: &DbPool, room: Uuid, player: Uuid) -> DbResult<Option<i16>> {
    let client = db_exec::get_client(pool).await?;
    Ok(db_exec::traced_opt(
        "GetAssignedPlayerSeat",
        "SELECT q.seat FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE r.id = $1 AND q.player_id = $2 AND r.state = 'assigned'",
        2,
        || async { let stmt = q::get_assigned_player_seat(); stmt.bind(&client, &room, &player)
                .opt().await },
    )
    .await?)
}

pub async fn abandon_room(pool: &DbPool, room: Uuid, seats: &[i16]) -> DbResult<()> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let players = db_exec::traced(
        "ListAssignedPlayersBySeats",
        "SELECT q.player_id FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE r.id = $1 AND q.seat = ANY($2::smallint[]) AND r.state = 'assigned'",
        2,
        || async { let stmt = q::list_assigned_players_by_seats(); stmt.bind(&tx, &room, &seats).all().await },
    )
    .await?;
    if !players.is_empty() {
        release(&tx, room, &players).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn finish_coop(pool: &DbPool, room: Uuid) -> DbResult<bool> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let expires_at = Some(now() + RESULTS_PORT_LEASE_SECONDS);
    let changed = db_exec::traced(
        "FinishCoopReservation",
        "UPDATE reservations SET state = 'finished', expires_at = $1 WHERE id = $2 AND coop AND state = 'assigned'",
        2,
        || async { let stmt = q::finish_coop_reservation(); stmt.bind(&tx, &expires_at, &room).await },
    )
    .await?
        != 0;
    if changed {
        let res_opt = Some(room);
        db_exec::traced(
            "DeleteTicketsForReservation",
            "DELETE FROM tickets WHERE id IN (SELECT ticket_id FROM queue_players WHERE reservation_id = $1)",
            1,
            || async { let stmt = q::delete_tickets_for_reservation(); stmt.bind(&tx, &res_opt).await },
    )
        .await?;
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
    tx: &DbTx<'_>,
    rows: impl IntoIterator<Item = (Uuid, i16, RoleRating)>,
) -> DbResult<()> {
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
    let json = serde_json::to_value(payload).expect("RoleRatingRow serializes to JSON");
    db_exec::traced(
        "UpsertPlayerRoleRatings",
        "INSERT INTO player_role_ratings (player_id, role, rating, uncertainty, games) SELECT rows.player_id, rows.role, rows.rating, rows.uncertainty, rows.games FROM jsonb_to_recordset($1::jsonb) AS rows(player_id uuid, role smallint, rating float8, uncertainty float8, games bigint) ON CONFLICT (player_id, role) DO UPDATE SET rating = EXCLUDED.rating, uncertainty = EXCLUDED.uncertainty, games = EXCLUDED.games",
        1,
        || async { let stmt = q::upsert_player_role_ratings(); let json_arg = Json(&json); stmt.bind(tx, &json_arg).await },
    )
    .await?;
    Ok(())
}

pub async fn teammate_history(pool: &DbPool, tickets: &[Ticket]) -> DbResult<History> {
    let ids: Vec<_> = tickets
        .iter()
        .flat_map(|ticket| &ticket.players)
        .map(|player| player.id)
        .collect();
    if ids.len() < MATCH_SIZE {
        return Ok(History::default());
    }
    let client = db_exec::get_client(pool).await?;
    load_teammates(&client, &ids).await
}

async fn load_teammates<C: GenericClient>(db: &C, ids: &[Uuid]) -> DbResult<History> {
    let rows = db_exec::traced(
        "ListTeammateRatingsForPlayers",
        "SELECT members, effect, games FROM teammate_ratings WHERE members <@ $1::uuid[]",
        1,
        || async {
            let stmt = q::list_teammate_ratings_for_players();
            stmt.bind(db, &ids).all().await
        },
    )
    .await?;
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

async fn save_teammates(tx: &DbTx<'_>, history: &History) -> DbResult<()> {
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
        let json = serde_json::to_value(rows).expect("GroupRow serializes to JSON");
        db_exec::traced(
            "UpsertTeammateRatings",
            "INSERT INTO teammate_ratings (members, effect, games) SELECT members, effect, games FROM jsonb_to_recordset($1::jsonb) AS ratings(members uuid[], effect float8, games bigint) ON CONFLICT (members) DO UPDATE SET effect = EXCLUDED.effect, games = EXCLUDED.games",
            1,
            || async { let stmt = q::upsert_teammate_ratings(); let json_arg = Json(&json); stmt.bind(tx, &json_arg).await },
    )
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
    tx: &DbTx<'_>,
    room: Uuid,
    sample: Option<(f64, f64, Vec<Uuid>)>,
) -> DbResult<()> {
    if let Some((odds, gap, seats)) = sample {
        db_exec::traced(
            "UpsertQualitySample",
            "INSERT INTO matchmaking_quality_samples (match_id, win_odds_gap, role_gap, players) VALUES ($1, $2, $3, $4) ON CONFLICT (match_id) DO UPDATE SET win_odds_gap = EXCLUDED.win_odds_gap, role_gap = EXCLUDED.role_gap, players = EXCLUDED.players",
            4,
            || async { let stmt = q::upsert_quality_sample(); stmt.bind(tx, &room, &odds, &gap, &seats).await },
    )
        .await?;
    }
    Ok(())
}

/// Calibrate conservatively from a recent, diverse sample of completed games.
/// An insufficient or non-diverse sample leaves the limits disabled.
pub async fn automatic_quality_limits(pool: &DbPool) -> DbResult<crate::pairing::QualityLimits> {
    let client = db_exec::get_client(pool).await?;
    let limit = CALIBRATION_SAMPLE as i64;
    let rows = db_exec::traced(
        "ListRecentQualitySamples",
        "SELECT s.win_odds_gap, s.role_gap, s.players FROM matchmaking_quality_samples s JOIN match_results r ON r.match_id = s.match_id ORDER BY r.recorded_at DESC, r.match_id DESC LIMIT $1::bigint",
        1,
        || async { let stmt = q::list_recent_quality_samples(); stmt.bind(&client, &limit).all().await },
    )
    .await?;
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
pub async fn backfill_role_ratings(pool: &DbPool) -> DbResult<RoleReplay> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let pending = db_exec::traced(
        "HasPendingRoleBackfill",
        "SELECT EXISTS (SELECT 1 FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE NOT r.arena AND NOT r.coop AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded))::bool AS pending",
        0,
        || async { let stmt = q::has_pending_role_backfill(); stmt.bind(&tx).one().await },
    )
    .await?;
    let mut report = RoleReplay::default();
    if pending {
        let results = db_exec::traced(
            "ListCampaignResultsForBackfill",
            "SELECT m.match_id, m.winning_team, m.seats FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE NOT r.arena AND NOT r.coop ORDER BY m.recorded_at, m.match_id",
            0,
            || async { let stmt = q::list_campaign_results_for_backfill(); stmt.bind(&tx).all().await },
    )
        .await?;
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
                &tx,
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
                &tx,
                chunk.iter().map(|&((id, role), rating)| (id, role, rating)),
            )
            .await?;
        }
        save_teammates(&tx, &teammates).await?;
        report.teammate_groups = teammates.groups.len();
        db_exec::traced(
            "MarkResultsRatingsRecorded",
            "UPDATE match_results m SET role_ratings_recorded = true, teammate_ratings_recorded = true, quality_sample_recorded = true FROM reservations r WHERE r.id = m.match_id AND NOT r.arena AND NOT r.coop AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded)",
            0,
            || async { let stmt = q::mark_results_ratings_recorded(); stmt.bind(&tx).await },
    )
        .await?;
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

pub async fn result(pool: &DbPool, room: Uuid, winner: i16) -> DbResult<bool> {
    result_with_story(pool, room, winner, None).await
}

pub async fn result_with_story(
    pool: &DbPool,
    room: Uuid,
    winner: i16,
    story: Option<&[crosswinds_protocol::campaign_result::BridgeOpening]>,
) -> DbResult<bool> {
    result_with_details(pool, room, winner, story, None).await
}

pub async fn result_with_details(
    pool: &DbPool,
    room: Uuid,
    winner: i16,
    story: Option<&[crosswinds_protocol::campaign_result::BridgeOpening]>,
    combat: Option<&crosswinds_protocol::campaign_result::CampaignCombat>,
) -> DbResult<bool> {
    if !matches!(winner, 0 | 1) {
        return Ok(false);
    }
    let mut client = db_exec::get_client(pool).await?;
    let mut tx = edit(&mut client).await?;
    let existing = db_exec::traced(
        "MatchResultExists",
        "SELECT EXISTS (SELECT 1 FROM match_results WHERE match_id = $1)::bool AS exists",
        1,
        || async {
            let stmt = ladder_q::match_result_exists();
            stmt.bind(&tx, &room).one().await
        },
    )
    .await?;
    if existing {
        return Ok(false);
    }
    let Some(arena) = db_exec::traced_opt(
        "GetAssignedNonCoopReservationArena",
        "SELECT arena FROM reservations WHERE id = $1 AND state = 'assigned' AND NOT coop",
        1,
        || async {
            let stmt = q::get_assigned_non_coop_reservation_arena();
            stmt.bind(&tx, &room).opt().await
        },
    )
    .await?
    else {
        return Ok(false);
    };
    let players = db_exec::traced(
        "ListResultPlayersForReservation",
        "SELECT p.id, q.seat, p.rating, p.uncertainty, q.preferences, rr.rating AS role_rating, rr.uncertainty AS role_uncertainty, rr.games AS role_games FROM queue_players q JOIN players p ON q.player_id = p.id JOIN reservations r ON r.id = q.reservation_id LEFT JOIN player_role_ratings rr ON rr.player_id = p.id AND rr.role = q.seat % 5 + 1 WHERE r.id = $1 AND r.state = 'assigned' AND q.seat IS NOT NULL ORDER BY q.seat",
        1,
        || async { let stmt = q::list_result_players_for_reservation(); stmt.bind(&tx, &room)
                .all().await },
    )
    .await?;
    if players.len() != MATCH_SIZE {
        return Ok(false);
    }
    let seats: Vec<_> = players.iter().map(|row| row.id).collect();
    let seats_slice = seats.as_slice();
    let story_value =
        story.map(|s| serde_json::to_value(s).expect("BridgeOpening serializes to JSON"));
    let story_opt = story_value.as_ref().map(Json);
    let map_name = combat.and_then(|combat| combat.map_name.as_deref());
    let recorded = !arena;
    db_exec::traced(
        "InsertMatchResult",
        "INSERT INTO match_results (match_id, winning_team, seats, bridge_story, map_name, role_ratings_recorded, teammate_ratings_recorded, quality_sample_recorded) VALUES ($1, $2, $3, $4, $5, $6::boolean, $6::boolean, $6::boolean)",
        6,
        || async { let stmt = q::insert_match_result(); stmt.bind(
                &tx,
                &room,
                &winner,
                &seats_slice,
                &story_opt,
                &map_name,
                &recorded,
            ).await },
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
            serde_json::to_value(combat_rows).expect("CombatSeatRow serializes to JSON");
        let playtime = i64::from(combat.duration_seconds);
        db_exec::traced(
            "InsertCampaignCombatRows",
            "INSERT INTO campaign_combat (match_id, player_id, kills, deaths, assists, playtime_seconds, hero_name) SELECT $1::uuid, seat.player_id, seat.kills, seat.deaths, seat.assists, $2::bigint, seat.hero_name FROM jsonb_to_recordset($3::jsonb) AS seat(player_id uuid, kills bigint, deaths bigint, assists bigint, hero_name text)",
            3,
            || async { let stmt = q::insert_campaign_combat_rows(); let json_arg = Json(&combat_json); stmt.bind(&tx, &room, &playtime, &json_arg).await },
    )
        .await?;
        if !combat.pairs.is_empty() {
            let pairs_json =
                serde_json::to_value(&combat.pairs).expect("combat pairs serialize to JSON");
            db_exec::traced(
                "InsertCampaignRelationships",
                "INSERT INTO campaign_relationships (match_id, first_player, second_player, shared_assists, first_kills, second_kills) SELECT $1, ($2::uuid[])[pair.first + 1], ($2::uuid[])[pair.second + 1], pair.shared_assists, pair.first_kills, pair.second_kills FROM jsonb_to_recordset($3::jsonb) AS pair(first int, second int, shared_assists bigint, first_kills bigint, second_kills bigint) WHERE pair.first >= 0 AND pair.first < pair.second AND pair.second < 10 AND ((pair.first / 5 = pair.second / 5 AND pair.first_kills = 0 AND pair.second_kills = 0) OR (pair.first / 5 <> pair.second / 5 AND pair.shared_assists = 0)) ON CONFLICT DO NOTHING",
                3,
                || async { let stmt = q::insert_campaign_relationships(); let json_arg = Json(&pairs_json); stmt.bind(&tx, &room, &seats_slice, &json_arg).await },
    )
            .await?;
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
        let mut teammates = load_teammates(&tx, &seats).await?;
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
            &tx,
            room,
            calibration_sample(&seats, &effective, &adjusted, &history),
        )
        .await?;
        save_teammates(&tx, &teammates).await?;
        save_role_ratings(
            &tx,
            players
                .iter()
                .zip(updated_roles)
                .map(|(player, role)| (player.id, seat_role(player.seat as usize), role)),
        )
        .await?;
        for (player, rating) in players.iter().zip(updated) {
            let pref: QueueEntry =
                serde_json::from_value(player.preferences.clone()).expect("valid QueueEntry JSON");
            let role = Some(seat_role(player.seat as usize) as u8);
            // Completing a preferred role clears protection. Flex preserves it.
            let protection = (pref.primary.is_some() || pref.secondary.is_some())
                .then_some(pref.primary != role && pref.secondary != role);
            db_exec::traced(
                "UpdatePlayerRatingAndProtection",
                "UPDATE players SET rating = $1, uncertainty = $2, autofill_protected = coalesce($3::boolean, autofill_protected) WHERE id = $4",
                4,
                || async { let stmt = q::update_player_rating_and_protection(); stmt.bind(
                        &tx,
                        &rating.rating,
                        &rating.uncertainty,
                        &protection,
                        &player.id,
                    ).await },
    )
            .await?;
        }
    }
    let res_opt = Some(room);
    db_exec::traced(
        "DeleteTicketsForReservation",
        "DELETE FROM tickets WHERE id IN (SELECT ticket_id FROM queue_players WHERE reservation_id = $1)",
        1,
        || async { let stmt = q::delete_tickets_for_reservation(); stmt.bind(&tx, &res_opt).await },
    )
    .await?;
    let expires_at = Some(now() + RESULTS_PORT_LEASE_SECONDS);
    db_exec::traced(
        "MarkReservationFinished",
        "UPDATE reservations SET state = 'finished', expires_at = $1 WHERE id = $2",
        2,
        || async {
            let stmt = q::mark_reservation_finished();
            stmt.bind(&tx, &expires_at, &room).await
        },
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}
