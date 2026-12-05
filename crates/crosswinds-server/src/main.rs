//! Authoritative offline/server harness. Networking can be added around this loop without
//! moving gameplay rules out of `crosswinds-sim`.

use crosswinds_sim::{HeroId, MATCH_TICK_HZ, MatchState};
use std::time::{Duration, Instant};

fn main() {
    let mut state = MatchState::new(HeroId::Sable);
    let tick = Duration::from_secs_f64(1.0 / f64::from(MATCH_TICK_HZ));
    let mut next = Instant::now();
    println!("crosswinds-server authoritative match started");
    for _ in 0..MATCH_TICK_HZ {
        state.step([]);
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
