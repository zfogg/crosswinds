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
    db_exec::{self, DbClient, DbError, DbPool, DbResult, DbTx},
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
    db_exec::traced("acquire_queue_write_lock", 0, || async {
        let stmt = q::acquire_queue_write_lock();
        stmt.bind(&tx).one().await
    })
    .await?;
    Ok(tx)
}

pub async fn identify(pool: &DbPool, bearer: Uuid) -> DbResult<Uuid> {
    let digest = blake3::hash(bearer.as_bytes());
    let credential = Some(digest.as_bytes().as_slice());
    let client = db_exec::get_client(pool).await?;
    if let Some(id) = db_exec::traced_opt("find_player_by_credential", 1, || async {
        let stmt = q::find_player_by_credential();
        stmt.bind(&client, &credential).opt().await
    })
    .await?
    {
        return Ok(id);
    }
    let id = Uuid::new_v4();
    Ok(db_exec::traced("upsert_player_by_credential", 2, || async {
        let stmt = q::upsert_player_by_credential();
        stmt.bind(&client, &id, &credential).one().await
    })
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
    let result = db_exec::traced("record_party_occasions", 6, || async {
        let stmt = q::record_party_occasions();
        stmt.bind(tx, &party, &player, &joined_at, &arena, &shared, &peers)
            .await
    })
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
    let existing = db_exec::traced("player_exists_in_queue", 1, || async {
        let stmt = q::player_exists_in_queue();
        stmt.bind(&tx, &player).one().await
    })
    .await?;
    if existing {
        return Ok(true);
    }
    let party = entry.party.as_deref().and_then(party_code);
    let (expected, code) = party.map_or((1, None), |(size, id)| (size, Some(id)));
    let time = now();
    let new_ticket_id = Uuid::new_v4();
    let ticket_row = db_exec::traced("upsert_ticket_for_party", 4, || async {
        let stmt = q::upsert_ticket_for_party();
        stmt.bind(&tx, &new_ticket_id, &code, &expected, &time)
            .one()
            .await
    })
    .await?;
    let (ticket, expected_size) = (ticket_row.id, ticket_row.expected_size);
    let mode_name = entry.mode.name();
    let stats = db_exec::traced("get_ticket_membership_stats", 2, || async {
        let stmt = q::get_ticket_membership_stats();
        stmt.bind(&tx, &mode_name, &ticket).one().await
    })
    .await?;
    if expected != expected_size || stats.count >= i64::from(expected) || stats.incompatible {
        return Ok(false);
    }
    if let Some(code) = code {
        let peers = db_exec::traced("list_ticket_player_ids", 1, || async {
            let stmt = q::list_ticket_player_ids();
            stmt.bind(&tx, &ticket).all().await
        })
        .await?;
        record_party_join(&tx, code, player, &peers, Some(entry.mode)).await?;
    }
    let entry_json = serde_json::to_value(entry)
        .map_err(|err| DbError::InvalidData(format!("QueueEntry serialize failed: {err}")))?;
    db_exec::traced("insert_queue_player", 5, || async {
        let stmt = q::insert_queue_player();
        let json_arg = Json(&entry_json);
        stmt.bind(
            &tx,
            &player,
            &ticket,
            &json_arg,
            &time,
            &admission_traceparent,
        )
        .await
    })
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn status(pool: &DbPool, player: Uuid) -> DbResult<QueueStatus> {
    let time = now();
    let client = db_exec::get_client(pool).await?;
    db_exec::traced("touch_queue_player_flushed_at", 2, || async {
        let stmt = q::touch_queue_player_flushed_at();
        stmt.bind(&client, &time, &player).await
    })
    .await?;
    let Some(row) = db_exec::traced_opt("get_queue_entry_status", 1, || async {
        let stmt = q::get_queue_entry_status();
        stmt.bind(&client, &player).opt().await
    })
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
        let affected = db_exec::traced("delete_declined_reservation_players", 2, || async {
            let stmt = q::delete_declined_reservation_players();
            stmt.bind(tx, &reservation, &remove).all().await
        })
        .await?;
        db_exec::traced("delete_empty_tickets", 1, || async {
            let stmt = q::delete_empty_tickets();
            stmt.bind(tx, &affected).await
        })
        .await?;
        db_exec::traced("shrink_partial_tickets", 1, || async {
            let stmt = q::shrink_partial_tickets();
            stmt.bind(tx, &affected).await
        })
        .await?;
    }
    let flushed_at = now();
    let res_opt = Some(reservation);
    db_exec::traced("release_reservation_queue_players", 2, || async {
        let stmt = q::release_reservation_queue_players();
        stmt.bind(tx, &flushed_at, &res_opt).await
    })
    .await?;
    db_exec::traced("cancel_reservation", 1, || async {
        let stmt = q::cancel_reservation();
        stmt.bind(tx, &reservation).await
    })
    .await?;
    Ok(())
}

pub(crate) async fn cancel_social_ticket(tx: &DbTx<'_>, ticket: Uuid) -> DbResult<()> {
    let assignment = db_exec::traced_opt("get_ticket_reservation_state", 1, || async {
        let stmt = q::get_ticket_reservation_state();
        stmt.bind(tx, &ticket).opt().await
    })
    .await?;
    if matches!(&assignment, Some(row) if row.reservation_id.is_some() && row.state.as_deref() == Some("assigned"))
    {
        return Ok(());
    }
    if let Some(row) = assignment
        && let Some(reservation) = row.reservation_id
    {
        let players = db_exec::traced("list_ticket_player_ids", 1, || async {
            let stmt = q::list_ticket_player_ids();
            stmt.bind(tx, &ticket).all().await
        })
        .await?;
        release(tx, reservation, &players).await?;
    }
    db_exec::traced("delete_ticket_by_id", 1, || async {
        let stmt = q::delete_ticket_by_id();
        stmt.bind(tx, &ticket).await
    })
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
    let row = db_exec::traced_opt("get_queue_cancellation_info", 1, || async {
        let stmt = q::get_queue_cancellation_info();
        stmt.bind(&tx, &player).opt().await
    })
    .await?;
    let queued_at = match row {
        Some(row) if row.reservation_id.is_some() && row.state.as_deref() == Some("ready") => {
            release(&tx, row.reservation_id.unwrap(), &[player]).await?;
            row.queued_at
        }
        Some(row) if row.reservation_id.is_none() => {
            db_exec::traced("delete_queue_player", 1, || async {
                let stmt = q::delete_queue_player();
                stmt.bind(&tx, &player).await
            })
            .await?;
            db_exec::traced("delete_ticket_if_empty", 1, || async {
                let stmt = q::delete_ticket_if_empty();
                stmt.bind(&tx, &row.ticket_id).await
            })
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
    let ready = db_exec::traced_opt("find_active_ready_player", 3, || async {
        let stmt = q::find_active_ready_player();
        stmt.bind(&tx, &player, &reservation, &time).opt().await
    })
    .await?;
    if ready.is_none() {
        return Ok(false);
    }
    if !accept {
        release(&tx, reservation, &[player]).await?;
    } else {
        db_exec::traced("accept_ready_check_player", 1, || async {
            let stmt = q::accept_ready_check_player();
            stmt.bind(&tx, &player).await
        })
        .await?;
        let expires_at = Some(time + STARTUP_LEASE_SECONDS);
        db_exec::traced("start_reservation_if_all_accepted", 2, || async {
            let stmt = q::start_reservation_if_all_accepted();
            stmt.bind(&tx, &expires_at, &reservation).await
        })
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
    let expired = db_exec::traced("list_expired_ready_reservations", 1, || async {
        let stmt = q::list_expired_ready_reservations();
        stmt.bind(&tx, &time).all().await
    })
    .await?;
    for &reservation in &expired {
        let res_opt = Some(reservation);
        let unready = db_exec::traced("list_unready_reservation_players", 1, || async {
            let stmt = q::list_unready_reservation_players();
            stmt.bind(&tx, &res_opt).all().await
        })
        .await?;
        release(&tx, reservation, &unready).await?;
    }
    let stale_before = time - QUEUE_LEASE_SECONDS;
    let queued = if observe {
        db_exec::traced("expire_stale_tickets_with_wait", 1, || async {
            let stmt = q::expire_stale_tickets_with_wait();
            stmt.bind(&tx, &stale_before).all().await
        })
        .await?
    } else {
        db_exec::traced("expire_stale_tickets", 1, || async {
            let stmt = q::expire_stale_tickets();
            stmt.bind(&tx, &stale_before).await
        })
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
    let rows = db_exec::traced("list_waiting_queue_rows", 0, || async {
        let stmt = q::list_waiting_queue_rows();
        stmt.bind(&client).all().await
    })
    .await?;
    let mut tickets = BTreeMap::new();
    for row in rows {
        let entry: QueueEntry = serde_json::from_value(row.preferences)
            .map_err(|err| DbError::InvalidData(format!("invalid QueueEntry JSON in DB: {err}")))?;
        let role_ratings: BTreeMap<usize, RoleRating> = serde_json::from_value(row.role_ratings)
            .map_err(|err| DbError::InvalidData(format!("invalid RoleRating JSON in DB: {err}")))?;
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
    let eligible = db_exec::traced("list_eligible_players_for_reservation", 4, || async {
        let stmt = q::list_eligible_players_for_reservation();
        stmt.bind(&tx, &seats, &pair.tickets, &fresh_after, &mode_name)
            .all()
            .await
    })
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
    db_exec::traced("create_ready_reservation", 5, || async {
        let stmt = q::create_ready_reservation();
        stmt.bind(&tx, &reservation, &pair.region, &deadline, &season, &arena)
            .await
    })
    .await?;
    let res_opt = Some(reservation);
    db_exec::traced("assign_seats_to_reservation", 2, || async {
        let stmt = q::assign_seats_to_reservation();
        stmt.bind(&tx, &res_opt, &seats).await
    })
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
    let rows = db_exec::traced("list_active_rooms", 0, || async {
        let stmt = q::list_active_rooms();
        stmt.bind(&client).all().await
    })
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
    Ok(db_exec::traced("list_admission_traceparents", 1, || async {
        let stmt = q::list_admission_traceparents();
        stmt.bind(&client, &res_opt).all().await
    })
    .await?)
}

pub async fn assign_port(pool: &DbPool, room: &Room, ports: &[u16]) -> DbResult<Option<u16>> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let now_opt = Some(now());
    let occupied = db_exec::traced("list_occupied_ports_in_region", 2, || async {
        let stmt = q::list_occupied_ports_in_region();
        stmt.bind(&tx, &room.region, &now_opt).all().await
    })
    .await?;
    let Some(port) = ports
        .iter()
        .copied()
        .find(|&port| !occupied.contains(&i32::from(port)))
    else {
        return Ok(None);
    };
    let port_opt = Some(i32::from(port));
    let leased = db_exec::traced("assign_port_to_reservation", 2, || async {
        let stmt = q::assign_port_to_reservation();
        stmt.bind(&tx, &port_opt, &room.id).await
    })
    .await?;
    tx.commit().await?;
    Ok((leased != 0).then_some(port))
}

/// Release the port of a canceled reservation after its room process has stopped.
pub async fn clear_canceled_port(pool: &DbPool, room: Uuid) -> DbResult<()> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    db_exec::traced("clear_canceled_reservation_port", 1, || async {
        let stmt = q::clear_canceled_reservation_port();
        stmt.bind(&tx, &room).await
    })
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
        db_exec::traced("set_player_invitation", 3, || async {
            let stmt = q::set_player_invitation();
            stmt.bind(&tx, &inv_opt, &res_opt, &seat_opt).await
        })
        .await?;
    }
    let expires_at = Some(now() + ROOM_LEASE_SECONDS);
    let assigned = db_exec::traced("mark_reservation_assigned", 2, || async {
        let stmt = q::mark_reservation_assigned();
        stmt.bind(&tx, &expires_at, &room).await
    })
    .await?;
    tx.commit().await?;
    Ok(assigned != 0)
}

pub async fn published_ticket_times(pool: &DbPool, room: Uuid) -> DbResult<Vec<i64>> {
    let client = db_exec::get_client(pool).await?;
    let res_opt = Some(room);
    Ok(db_exec::traced("list_published_ticket_times", 1, || async {
        let stmt = q::list_published_ticket_times();
        stmt.bind(&client, &res_opt).all().await
    })
    .await?)
}

pub async fn failed_room(pool: &DbPool, room: Uuid, requeue: bool) -> DbResult<()> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let coop = db_exec::traced_opt("get_reservation_coop_flag", 1, || async {
        let stmt = q::get_reservation_coop_flag();
        stmt.bind(&tx, &room).opt().await
    })
    .await?
    .unwrap_or(false);
    let requeue = requeue && !coop;
    let res_opt = Some(room);
    let remove = if requeue {
        Vec::new()
    } else {
        db_exec::traced("list_reservation_player_ids", 1, || async {
            let stmt = q::list_reservation_player_ids();
            stmt.bind(&tx, &res_opt).all().await
        })
        .await?
    };
    if requeue {
        let flushed_at = now();
        db_exec::traced("touch_reservation_players_flushed_at", 2, || async {
            let stmt = q::touch_reservation_players_flushed_at();
            stmt.bind(&tx, &flushed_at, &res_opt).await
        })
        .await?;
    }
    release(&tx, room, &remove).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn assigned_seat(pool: &DbPool, room: Uuid, player: Uuid) -> DbResult<Option<i16>> {
    let client = db_exec::get_client(pool).await?;
    Ok(
        db_exec::traced_opt("get_assigned_player_seat", 2, || async {
            let stmt = q::get_assigned_player_seat();
            stmt.bind(&client, &room, &player).opt().await
        })
        .await?,
    )
}

pub async fn abandon_room(pool: &DbPool, room: Uuid, seats: &[i16]) -> DbResult<()> {
    let mut client = db_exec::get_client(pool).await?;
    let tx = edit(&mut client).await?;
    let players = db_exec::traced("list_assigned_players_by_seats", 2, || async {
        let stmt = q::list_assigned_players_by_seats();
        stmt.bind(&tx, &room, &seats).all().await
    })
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
    let changed = db_exec::traced("finish_coop_reservation", 2, || async {
        let stmt = q::finish_coop_reservation();
        stmt.bind(&tx, &expires_at, &room).await
    })
    .await?
        != 0;
    if changed {
        let res_opt = Some(room);
        db_exec::traced("delete_tickets_for_reservation", 1, || async {
            let stmt = q::delete_tickets_for_reservation();
            stmt.bind(&tx, &res_opt).await
        })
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
    let json = serde_json::to_value(payload)
        .map_err(|err| DbError::InvalidData(format!("RoleRatingRow serialize failed: {err}")))?;
    db_exec::traced("upsert_player_role_ratings", 1, || async {
        let stmt = q::upsert_player_role_ratings();
        let json_arg = Json(&json);
        stmt.bind(tx, &json_arg).await
    })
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
    let rows = db_exec::traced("list_teammate_ratings_for_players", 1, || async {
        let stmt = q::list_teammate_ratings_for_players();
        stmt.bind(db, &ids).all().await
    })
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
        let json = serde_json::to_value(rows)
            .map_err(|err| DbError::InvalidData(format!("GroupRow serialize failed: {err}")))?;
        db_exec::traced("upsert_teammate_ratings", 1, || async {
            let stmt = q::upsert_teammate_ratings();
            let json_arg = Json(&json);
            stmt.bind(tx, &json_arg).await
        })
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
        db_exec::traced("upsert_quality_sample", 4, || async {
            let stmt = q::upsert_quality_sample();
            stmt.bind(tx, &room, &odds, &gap, &seats).await
        })
        .await?;
    }
    Ok(())
}

/// Calibrate conservatively from a recent, diverse sample of completed games.
/// An insufficient or non-diverse sample leaves the limits disabled.
pub async fn automatic_quality_limits(pool: &DbPool) -> DbResult<crate::pairing::QualityLimits> {
    let client = db_exec::get_client(pool).await?;
    let limit = CALIBRATION_SAMPLE as i64;
    let rows = db_exec::traced("list_recent_quality_samples", 1, || async {
        let stmt = q::list_recent_quality_samples();
        stmt.bind(&client, &limit).all().await
    })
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
    let pending = db_exec::traced("has_pending_role_backfill", 0, || async {
        let stmt = q::has_pending_role_backfill();
        stmt.bind(&tx).one().await
    })
    .await?;
    let mut report = RoleReplay::default();
    if pending {
        let results = db_exec::traced("list_campaign_results_for_backfill", 0, || async {
            let stmt = q::list_campaign_results_for_backfill();
            stmt.bind(&tx).all().await
        })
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
        db_exec::traced("mark_results_ratings_recorded", 0, || async {
            let stmt = q::mark_results_ratings_recorded();
            stmt.bind(&tx).await
        })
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
    let existing = db_exec::traced("match_result_exists", 1, || async {
        let stmt = ladder_q::match_result_exists();
        stmt.bind(&tx, &room).one().await
    })
    .await?;
    if existing {
        return Ok(false);
    }
    let Some(arena) = db_exec::traced_opt("get_assigned_non_coop_reservation_arena", 1, || async {
        let stmt = q::get_assigned_non_coop_reservation_arena();
        stmt.bind(&tx, &room).opt().await
    })
    .await?
    else {
        return Ok(false);
    };
    let players = db_exec::traced("list_result_players_for_reservation", 1, || async {
        let stmt = q::list_result_players_for_reservation();
        stmt.bind(&tx, &room).all().await
    })
    .await?;
    if players.len() != MATCH_SIZE {
        return Ok(false);
    }
    let seats: Vec<_> = players.iter().map(|row| row.id).collect();
    let seats_slice = seats.as_slice();
    let story_value = story
        .map(serde_json::to_value)
        .transpose()
        .map_err(|err| DbError::InvalidData(format!("BridgeOpening serialize failed: {err}")))?;
    let story_opt = story_value.as_ref().map(Json);
    let map_name = combat.and_then(|combat| combat.map_name.as_deref());
    let recorded = !arena;
    db_exec::traced("insert_match_result", 6, || async {
        let stmt = q::insert_match_result();
        stmt.bind(
            &tx,
            &room,
            &winner,
            &seats_slice,
            &story_opt,
            &map_name,
            &recorded,
        )
        .await
    })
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
        let combat_json = serde_json::to_value(combat_rows).map_err(|err| {
            DbError::InvalidData(format!("CombatSeatRow serialize failed: {err}"))
        })?;
        let playtime = i64::from(combat.duration_seconds);
        db_exec::traced("insert_campaign_combat_rows", 3, || async {
            let stmt = q::insert_campaign_combat_rows();
            let json_arg = Json(&combat_json);
            stmt.bind(&tx, &room, &playtime, &json_arg).await
        })
        .await?;
        if !combat.pairs.is_empty() {
            let pairs_json = serde_json::to_value(&combat.pairs).map_err(|err| {
                DbError::InvalidData(format!("combat pairs serialize failed: {err}"))
            })?;
            db_exec::traced("insert_campaign_relationships", 3, || async {
                let stmt = q::insert_campaign_relationships();
                let json_arg = Json(&pairs_json);
                stmt.bind(&tx, &room, &seats_slice, &json_arg).await
            })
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
            let pref: QueueEntry = serde_json::from_value(player.preferences.clone())
                .map_err(|err| DbError::InvalidData(format!("invalid QueueEntry JSON: {err}")))?;
            let role = Some(seat_role(player.seat as usize) as u8);
            // Completing a preferred role clears protection. Flex preserves it.
            let protection = (pref.primary.is_some() || pref.secondary.is_some())
                .then_some(pref.primary != role && pref.secondary != role);
            db_exec::traced("update_player_rating_and_protection", 4, || async {
                let stmt = q::update_player_rating_and_protection();
                stmt.bind(
                    &tx,
                    &rating.rating,
                    &rating.uncertainty,
                    &protection,
                    &player.id,
                )
                .await
            })
            .await?;
        }
    }
    let res_opt = Some(room);
    db_exec::traced("delete_tickets_for_reservation", 1, || async {
        let stmt = q::delete_tickets_for_reservation();
        stmt.bind(&tx, &res_opt).await
    })
    .await?;
    let expires_at = Some(now() + RESULTS_PORT_LEASE_SECONDS);
    db_exec::traced("mark_reservation_finished", 2, || async {
        let stmt = q::mark_reservation_finished();
        stmt.bind(&tx, &expires_at, &room).await
    })
    .await?;
    tx.commit().await?;
    Ok(true)
}
