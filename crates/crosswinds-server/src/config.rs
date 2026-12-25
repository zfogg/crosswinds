use clap::{Args, Parser};
use crosswinds_protocol::{RoomMap, RoomMode, RoomRules};
use std::{io, net::SocketAddr, num::NonZeroU16, path::PathBuf};

#[derive(Debug, Parser)]
#[command(about = "Host a private Crosswinds Campaign or Arena room")]
pub struct Config {
    /// Local UDP address.
    #[arg(long, default_value = "127.0.0.1:5000")]
    pub bind: SocketAddr,
    /// Address reachable by players when it differs from the bind address.
    #[arg(long)]
    pub public_address: Option<SocketAddr>,
    /// Directory where a new set of seat invitation files should be written.
    #[arg(long)]
    pub invites: PathBuf,
    /// Time given to the slowest client to finish loading.
    #[arg(long, default_value_t = 45, value_parser = clap::value_parser!(u32).range(1..=300))]
    pub load_timeout: u32,
    /// Seconds before a bot takes over a disconnected seat.
    #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(u32).range(1..=600))]
    pub reconnect_grace: u32,
    /// Maximum frequency of authoritative updates sent to each client.
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=60))]
    pub snapshot_hz: u32,
    /// Report Campaign tick durations, budget overruns, and UDP bandwidth by seat.
    #[arg(long)]
    pub profile: bool,
    /// Dedicated matchmaker directory for ready, heartbeat and result files.
    #[arg(long)]
    pub managed_room: Option<PathBuf>,
    #[command(flatten)]
    pub room: RoomOptions,
}

#[derive(Args, Debug, Default)]
pub struct RoomOptions {
    /// Ruleset for this room: campaign, arena, or managed co-op.
    #[arg(long, default_value = "campaign", value_parser = parse_mode)]
    mode: RoomMode,
    /// Override the default map with gale-reach, the-bellring, or bellring-push-event.
    #[arg(long, value_parser = parse_map)]
    map: Option<RoomMap>,
    /// Starting tickets per team in a private Arena room.
    #[arg(long)]
    pub arena_tickets: Option<NonZeroU16>,
}

impl Config {
    pub fn room_rules(&self) -> io::Result<RoomRules> {
        let mut rules = RoomRules::for_mode(self.room.mode);
        if let Some(map) = self.room.map {
            rules.map = map;
        }
        if self.room.arena_tickets.is_some() && rules.mode != RoomMode::Arena {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--arena-tickets requires Arena",
            ));
        }
        if !rules.is_valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Campaign requires Gale Reach; Arena requires a Bellring map",
            ));
        }
        if rules.mode == RoomMode::Coop && self.managed_room.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Co-op requires a matchmaker room",
            ));
        }
        Ok(rules)
    }
}

fn parse_mode(value: &str) -> Result<RoomMode, &'static str> {
    match value {
        "campaign" => Ok(RoomMode::Campaign),
        "arena" => Ok(RoomMode::Arena),
        "coop" => Ok(RoomMode::Coop),
        _ => Err("expected campaign, arena, or coop"),
    }
}

fn parse_map(value: &str) -> Result<RoomMap, &'static str> {
    match value {
        "gale-reach" => Ok(RoomMap::GaleReach),
        "the-bellring" => Ok(RoomMap::TheBellring),
        "bellring-push-event" => Ok(RoomMap::BellringPushEvent),
        _ => Err("expected gale-reach, the-bellring, or bellring-push-event"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(args: &[&str]) -> io::Result<RoomRules> {
        Config::try_parse_from(
            ["crosswinds-server", "--invites", "invites"]
                .into_iter()
                .chain(args.iter().copied()),
        )
        .unwrap()
        .room_rules()
    }

    #[test]
    fn room_creation_selects_a_supported_map_and_validates_its_mode() {
        assert_eq!(
            rules(&["--mode", "arena", "--map", "bellring-push-event"])
                .unwrap()
                .map,
            RoomMap::BellringPushEvent
        );
        assert!(rules(&["--mode", "campaign", "--map", "bellring-push-event"]).is_err());
        assert_eq!(rules(&[]).unwrap(), RoomRules::default());
        assert_eq!(
            rules(&["--mode", "arena"]).unwrap(),
            RoomRules::for_mode(RoomMode::Arena)
        );
        assert!(rules(&["--mode", "arena", "--map", "gale-reach"]).is_err());
        assert!(rules(&["--map", "the-bellring"]).is_err());
        assert!(rules(&["--arena-tickets", "18"]).is_err());
        assert_eq!(
            rules(&["--mode", "arena", "--managed-room", "arena-room"]).unwrap(),
            RoomRules::for_mode(RoomMode::Arena)
        );
    }
}
