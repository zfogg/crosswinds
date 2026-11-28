//! Authoritative offline/server harness. Networking can be added around this loop without
//! moving gameplay rules out of `crosswinds-sim`.

use crosswinds_sim::{HeroId, MatchState};
use std::time::{Duration, Instant};

fn main() {
    let mut state = MatchState::new(HeroId::Sable);
    let tick = Duration::from_secs_f32(1.0 / 60.0);
    let mut next = Instant::now();
    println!("crosswinds-server authoritative match started");
    for _ in 0..60 {
        state.tick(1.0 / 60.0);
        next += tick;
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    println!(
        "match time {:.2}s; cores {:.0}/{:.0}",
        state.time, state.tide_core, state.gale_core
    );
}
