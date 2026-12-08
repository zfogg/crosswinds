use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crosswinds_matchmaker::{
    accounts,
    storage::{self, Room},
};
use crosswinds_protocol::{ROOM_CANCEL_FILE, ROOM_PROFILES_FILE};
use gotel::opentelemetry::trace::FutureExt;
use gotel::{
    opentelemetry::{Context, trace::SpanKind},
    process::Span as Operation,
    propagation::TraceHeaders,
};
use tokio::{
    fs,
    process::{Child, Command},
};
use uuid::Uuid;

use crate::{Service, db};

type Error = Box<dyn std::error::Error + Send + Sync>;

struct Running {
    process: Child,
    launched: Instant,
}

#[derive(Default)]
pub(crate) struct Rooms {
    children: HashMap<Uuid, Running>,
    provisioning: HashMap<Uuid, Operation>,
    context: HashMap<Uuid, Context>,
}

impl Rooms {
    pub(crate) async fn update(&mut self, service: &Service) {
        let rooms = match db("rooms", storage::rooms(&service.pool)).await {
            Ok(rooms) => rooms,
            Err(error) => {
                crate::cycle_failure("room.list");
                eprintln!("Could not list managed Campaign rooms: {error}");
                return;
            }
        };
        self.children
            .retain(|_, child| matches!(child.process.try_wait(), Ok(None)));
        let active = rooms
            .iter()
            .map(|room| room.id)
            .collect::<std::collections::HashSet<_>>();
        self.context.retain(|id, _| active.contains(id));
        self.provisioning.retain(|id, _| active.contains(id));
        for room in &rooms {
            if room.state == "starting"
                && gotel::process::application().is_some()
                && !self.provisioning.contains_key(&room.id)
            {
                let admissions = match storage::admission_contexts(&service.pool, room.id).await {
                    Ok(admissions) => admissions,
                    Err(_) => {
                        Operation::start("room.admission_contexts")
                            .finish("failed", Some("db.admissions"));
                        Vec::new()
                    }
                };
                let operation = Operation::linked(
                    "room.provision",
                    admissions.into_iter().map(|value| {
                        let mut headers = TraceHeaders::default();
                        headers.insert("traceparent", value);
                        headers.context()
                    }),
                );
                operation.attribute("room.id", room.id.to_string());
                operation.attribute("region", room.region.clone());
                self.context.insert(room.id, operation.context());
                self.provisioning.insert(room.id, operation);
            }
            if let Err(error) = self.update_room(service, room).await {
                eprintln!("Could not update Campaign room {}: {error}", room.id);
            }
        }
    }

    async fn update_room(&mut self, service: &Service, room: &Room) -> Result<(), Error> {
        let directory = service.room_dir.join(room.id.to_string());
        if room.state == "canceled" {
            return self.reap_canceled_room(service, room, &directory).await;
        }
        let parent = self.context.get(&room.id).cloned().unwrap_or_default();
        if room.state == "assigned" {
            match fs::read_to_string(directory.join("result")).await {
                Ok(result) => {
                    let operation = Operation::at(
                        "result.persist",
                        SpanKind::Internal,
                        &parent,
                        std::time::SystemTime::now(),
                    );
                    let (winner, story, combat) =
                        if let Ok(winner @ (0 | 1)) = result.trim().parse::<i16>() {
                            (winner, None, None)
                        } else if let Ok(parsed) = serde_json::from_str::<
                            crosswinds_protocol::campaign_result::CampaignResult,
                        >(&result)
                            && parsed.version
                                == crosswinds_protocol::campaign_result::CampaignResult::VERSION
                        {
                            (
                                parsed.winner_index(),
                                Some(parsed.bridge_story),
                                parsed.combat,
                            )
                        } else {
                            operation.finish("failed", Some("result.invalid"));
                            return Err("invalid managed Campaign result".into());
                        };
                    if room.coop {
                        operation.attribute("room.mode", "coop");
                        let saved = storage::finish_coop(&service.pool, room.id).await;
                        match &saved {
                            Ok(true) => operation.finish("committed", None),
                            Ok(false) => operation.finish("already_applied", None),
                            Err(_) => operation.finish("failed", Some("db.result")),
                        }
                        saved?;
                        return Ok(());
                    }
                    operation.attribute(
                        "result.format",
                        if story.is_some() {
                            "versioned"
                        } else {
                            "legacy"
                        },
                    );
                    if let Some(story) = &story {
                        operation.attribute("bridge.openings", story.len() as i64);
                    }
                    operation.attribute("result.combat_recorded", combat.is_some());
                    operation.attribute("game.mode", room.mode().name());
                    let saved = db(
                        "persist_result",
                        storage::result_with_details(
                            &service.pool,
                            room.id,
                            winner,
                            story.as_deref(),
                            combat.as_ref(),
                        ),
                    )
                    .with_context(operation.context())
                    .await;
                    match &saved {
                        Ok(true) => operation.finish("committed", None),
                        Ok(false) => operation.finish("already_applied", None),
                        Err(_) => operation.finish("failed", Some("db.result")),
                    }
                    saved?;
                    return Ok(());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    let operation = Operation::at(
                        "result.persist",
                        SpanKind::Internal,
                        &parent,
                        std::time::SystemTime::now(),
                    );
                    operation.attribute("room.id", room.id.to_string());
                    operation.finish("failed", Some("result.read"));
                    return Err(error.into());
                }
            }
            match fs::read_to_string(directory.join("abandoned")).await {
                Ok(seats) => {
                    let seats = seats
                        .split_whitespace()
                        .map(str::parse::<i16>)
                        .collect::<Result<Vec<_>, _>>()?;
                    if seats.is_empty() || seats.iter().any(|seat| !(0..10).contains(seat)) {
                        return Err("invalid departing Campaign seats".into());
                    }
                    self.stop(room.id).await;
                    storage::abandon_room(&service.pool, room.id, &seats).await?;
                    return Ok(());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        let alive =
            self.children.contains_key(&room.id) || fresh(&directory.join("heartbeat")).await;
        if room.expires_at <= storage::now() || (room.state == "assigned" && !alive) {
            self.stop(room.id).await;
            storage::failed_room(&service.pool, room.id, room.state == "starting").await?;
            self.finish_provision(room.id, Some("room.lease_expired"));
            return Ok(());
        }
        if room.state == "assigned" {
            return Ok(());
        }
        if alive {
            if fresh(&directory.join("heartbeat")).await
                && fs::try_exists(directory.join("ready")).await?
            {
                let publish = Operation::at(
                    "room.publish",
                    SpanKind::Internal,
                    &parent,
                    std::time::SystemTime::now(),
                );
                let result = async {
                    let invitations = invitations(&directory).await?;
                    let assigned = db(
                        "publish_room",
                        storage::publish_room(&service.pool, room.id, &invitations),
                    )
                    .with_context(publish.context())
                    .await?;
                    Ok::<_, Error>(assigned)
                }
                .await;
                publish.finish(
                    if result.is_ok() {
                        "published"
                    } else {
                        "failed"
                    },
                    result.as_ref().err().map(|_| "room.publish"),
                );
                if result? && gotel::process::application().is_some() {
                    match storage::published_ticket_times(&service.pool, room.id).await {
                        Ok(tickets) => {
                            for queued_at in tickets {
                                crate::queue_wait(queued_at, "assigned", &parent);
                            }
                        }
                        Err(_) => Operation::start("queue.wait_observation")
                            .finish("failed", Some("db.queue_wait")),
                    }
                }
                self.finish_provision(room.id, None);
            } else if self
                .children
                .get(&room.id)
                .is_some_and(|child| child.launched.elapsed() > Duration::from_secs(30))
            {
                self.stop(room.id).await;
                storage::failed_room(&service.pool, room.id, true).await?;
                self.finish_provision(room.id, Some("room.ready_timeout"));
            }
            return Ok(());
        }
        if fs::try_exists(&directory).await? {
            // A previous worker may have stopped between spawning and publishing.
            // Give that process time to write its heartbeat before releasing the seats.
            if fresh(&directory).await {
                return Ok(());
            }
            storage::failed_room(&service.pool, room.id, true).await?;
            self.finish_provision(room.id, Some("room.heartbeat_stale"));
            return Ok(());
        }
        let Some(region) = service
            .regions
            .iter()
            .find(|region| region.name == room.region)
        else {
            storage::failed_room(&service.pool, room.id, false).await?;
            self.finish_provision(room.id, Some("room.unknown_region"));
            return Ok(());
        };
        let port = if let Some(port) = room.port {
            Some(u16::try_from(port)?)
        } else {
            let ports = (region.first_port..=region.last_port).collect::<Vec<_>>();
            let attempt = Operation::at(
                "room.port",
                SpanKind::Internal,
                &parent,
                std::time::SystemTime::now(),
            );
            let port = storage::assign_port(&service.pool, room, &ports).await;
            match &port {
                Ok(Some(_)) => attempt.finish("leased", None),
                Ok(None) => attempt.finish("exhausted", None),
                Err(_) => attempt.finish("failed", Some("db.port_lease")),
            }
            port?
        };
        let Some(port) = port else {
            return Ok(());
        };
        let profiles = accounts::room_profiles(&service.pool, room.id).await?;
        fs::create_dir(&directory).await?;
        fs::write(
            directory.join(ROOM_PROFILES_FILE),
            serde_json::to_vec(&profiles)?,
        )
        .await?;
        let bind = SocketAddr::new(region.bind_ip, port);
        let public = SocketAddr::new(region.public_ip, port);
        let mut child = Command::new(&service.server);
        for (key, value) in TraceHeaders::from_context(&parent) {
            child.env(
                format!("CROSSWINDS_ROOM_{}", key.to_ascii_uppercase()),
                value,
            );
        }
        child
            .env("CROSSWINDS_ROOM_ID", room.id.to_string())
            .env("CROSSWINDS_ROOM_REGION", &room.region);
        let spawn = Operation::at(
            "room.spawn",
            SpanKind::Internal,
            &parent,
            std::time::SystemTime::now(),
        );
        let spawned = child
            .env_remove("CROSSWINDS_PLAYFAB_SECRET_KEY")
            .arg("--bind")
            .arg(bind.to_string())
            .arg("--public-address")
            .arg(public.to_string())
            .arg("--invites")
            .arg(directory.join("invites"))
            .arg("--managed-room")
            .arg(&directory)
            .arg("--mode")
            .arg(if room.coop { "coop".into() } else { room.mode().name().to_ascii_lowercase() })
            .arg("--load-timeout")
            .arg("120")
            .spawn();
        spawn.finish(
            if spawned.is_ok() { "spawned" } else { "failed" },
            spawned.as_ref().err().map(|_| "room.spawn"),
        );
        match spawned {
            Ok(process) => {
                self.children.insert(
                    room.id,
                    Running {
                        process,
                        launched: Instant::now(),
                    },
                );
            }
            Err(error) => {
                storage::failed_room(&service.pool, room.id, false).await?;
                self.finish_provision(room.id, Some("room.spawn"));
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn finish_provision(&mut self, room: Uuid, error: Option<&'static str>) {
        if let Some(operation) = self.provisioning.remove(&room) {
            operation.finish(
                if error.is_some() {
                    "failed"
                } else {
                    "published"
                },
                error,
            );
        }
    }

    async fn reap_canceled_room(
        &mut self,
        service: &Service,
        room: &Room,
        directory: &Path,
    ) -> Result<(), Error> {
        // After a worker restart the room can still be alive without a Child handle.
        if fs::try_exists(directory).await? {
            fs::write(directory.join(ROOM_CANCEL_FILE), []).await?;
        }
        if let Some(child) = self.children.get_mut(&room.id) {
            child.process.kill().await?;
            self.children.remove(&room.id);
        }
        let Some(region) = service
            .regions
            .iter()
            .find(|region| region.name == room.region)
        else {
            return Ok(());
        };
        let port = u16::try_from(room.port.expect("canceled room holds a lease"))?;
        let socket = match tokio::net::UdpSocket::bind((region.bind_ip, port)).await {
            Ok(socket) => socket,
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        db(
            "release_canceled_room_port",
            storage::clear_canceled_port(&service.pool, room.id),
        )
        .await?;
        drop(socket);
        Ok(())
    }

    async fn stop(&mut self, id: Uuid) {
        if let Some(mut child) = self.children.remove(&id) {
            let _ = child.process.kill().await;
        }
    }
}

async fn invitations(directory: &Path) -> Result<Vec<Vec<u8>>, std::io::Error> {
    let mut tokens = Vec::with_capacity(10);
    for seat in 1..=10 {
        let path = directory
            .join("invites")
            .join(format!("seat-{seat:02}.token"));
        tokens.push(fs::read(path).await?);
    }
    Ok(tokens)
}

async fn fresh(path: &Path) -> bool {
    async fn age(path: PathBuf) -> std::io::Result<Duration> {
        Ok(fs::metadata(path)
            .await?
            .modified()?
            .elapsed()
            .unwrap_or_default())
    }
    age(path.to_owned())
        .await
        .is_ok_and(|elapsed| elapsed < Duration::from_secs(12))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Region;
    use tokio::net::UdpSocket;

    #[tokio::test]
    async fn postgres_canceled_room_holds_port_until_the_socket_closes() {
        crate::test_database::run(|pool| async move {
            let held = UdpSocket::bind(("127.0.0.1", 0)).await?;
            let bind = held.local_addr()?;
            let canceled = Uuid::new_v4();
            let replacement = Uuid::new_v4();
            let room_dir = std::env::temp_dir().join(format!("crosswinds-cancel-{canceled}"));
            let service = Service {
                pool: pool.clone(),
                regions: vec![Region {
                    name: "local".into(),
                    probe: String::new(),
                    bind_ip: bind.ip(),
                    public_ip: bind.ip(),
                    first_port: bind.port(),
                    last_port: bind.port(),
                }],
                server: PathBuf::new(),
                room_dir,
                allow_legacy_credentials: false,
            };
            sqlx::query(
                "INSERT INTO reservations (id,region,deadline,state,port,expires_at)
                         VALUES ($1,'local',0,'canceled',$2,0), ($3,'local',0,'starting',NULL,0)",
            )
            .bind(canceled)
            .bind(i32::from(bind.port()))
            .bind(replacement)
            .execute(&pool)
            .await?;
            let rows = storage::rooms(&pool).await?;
            let old = rows.iter().find(|row| row.id == canceled).unwrap();
            let next = rows.iter().find(|row| row.id == replacement).unwrap();
            let mut rooms = Rooms::default();
            rooms.update_room(&service, old).await.unwrap();
            assert_eq!(
                storage::assign_port(&pool, next, &[bind.port()]).await?,
                None
            );
            drop(held);
            rooms.update_room(&service, old).await.unwrap();
            assert_eq!(
                storage::assign_port(&pool, old, &[bind.port()]).await?,
                None
            );
            assert_eq!(
                storage::assign_port(&pool, next, &[bind.port()]).await?,
                Some(bind.port())
            );
            Ok(())
        })
        .await
        .unwrap();
    }
}
