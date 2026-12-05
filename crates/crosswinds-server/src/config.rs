use clap::Parser;
use std::{net::SocketAddr, path::PathBuf};

#[derive(Debug, Parser)]
#[command(about = "Host a private Crosswinds Campaign room")]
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
}
