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
use crosswinds_protocol::ROOM_PROFILES_FILE;
use tokio::{
    fs,
    process::{Child, Command},
};
use uuid::Uuid;

use crate::Service;

type Error = Box<dyn std::error::Error + Send + Sync>;

struct Running {
    process: Child,
    launched: Instant,
}

#[derive(Default)]
pub(crate) struct Rooms {
    children: HashMap<Uuid, Running>,
}

impl Rooms {
    pub(crate) async fn update(&mut self, service: &Service) {
        let rooms = match storage::rooms(&service.pool).await {
            Ok(rooms) => rooms,
            Err(error) => {
                eprintln!("Could not list managed Campaign rooms: {error}");
                return;
            }
        };
        self.children
            .retain(|_, child| matches!(child.process.try_wait(), Ok(None)));
        for room in &rooms {
            if let Err(error) = self.update_room(service, room).await {
                eprintln!("Could not update Campaign room {}: {error}", room.id);
            }
        }
    }

    async fn update_room(&mut self, service: &Service, room: &Room) -> Result<(), Error> {
        let directory = service.room_dir.join(room.id.to_string());
        if room.state == "assigned" {
            match fs::read_to_string(directory.join("result")).await {
                Ok(result) => {
                    let winner = result.trim().parse::<i16>()?;
                    if !matches!(winner, 0 | 1) {
                        return Err("invalid managed Campaign result".into());
                    }
                    storage::result(&service.pool, room.id, winner).await?;
                    return Ok(());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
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
            return Ok(());
        }
        if room.state == "assigned" {
            return Ok(());
        }
        if alive {
            if fresh(&directory.join("heartbeat")).await
                && fs::try_exists(directory.join("ready")).await?
            {
                storage::publish(&service.pool, room.id, &invitations(&directory).await?).await?;
            } else if self
                .children
                .get(&room.id)
                .is_some_and(|child| child.launched.elapsed() > Duration::from_secs(30))
            {
                self.stop(room.id).await;
                storage::failed_room(&service.pool, room.id, true).await?;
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
            return Ok(());
        }
        let Some(region) = service
            .regions
            .iter()
            .find(|region| region.name == room.region)
        else {
            storage::failed_room(&service.pool, room.id, false).await?;
            return Ok(());
        };
        let port = if let Some(port) = room.port {
            Some(u16::try_from(port)?)
        } else {
            let ports = (region.first_port..=region.last_port).collect::<Vec<_>>();
            storage::assign_port(&service.pool, room, &ports).await?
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
        let spawned = Command::new(&service.server)
            .env_remove("CROSSWINDS_PLAYFAB_SECRET_KEY")
            .arg("--bind")
            .arg(bind.to_string())
            .arg("--public-address")
            .arg(public.to_string())
            .arg("--invites")
            .arg(directory.join("invites"))
            .arg("--managed-room")
            .arg(&directory)
            .arg("--load-timeout")
            .arg("120")
            .spawn();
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
                return Err(error.into());
            }
        }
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
