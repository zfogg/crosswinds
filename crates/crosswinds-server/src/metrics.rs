use std::time::Duration;

use crosswinds_protocol::MatchId;
use crosswinds_sim::MATCH_TICK_HZ;

use crate::lobby::SEAT_COUNT;

#[derive(Default)]
pub(crate) struct CampaignMetrics {
    samples: Vec<Duration>,
    pub inbound: [usize; SEAT_COUNT],
    pub outbound: [usize; SEAT_COUNT],
}

impl CampaignMetrics {
    pub fn record(&mut self, time: Duration, id: MatchId, minions: usize, finished: bool) {
        self.samples.push(time);
        let count = self.samples.len();
        if count < 600 && !finished {
            return;
        }
        self.samples.sort_unstable();
        let p95 = self.samples[(count * 95).div_ceil(100) - 1];
        let limit = Duration::from_secs_f64(1.0 / f64::from(MATCH_TICK_HZ));
        let over_budget = self.samples.iter().filter(|&&time| time > limit).count();
        let seconds = count as f64 / f64::from(MATCH_TICK_HZ);
        let rx = self
            .inbound
            .map(|bytes| (bytes as f64 / seconds).round() as u64);
        let tx = self
            .outbound
            .map(|bytes| (bytes as f64 / seconds).round() as u64);
        bevy_log::info!(
            match_id = id.0, ticks = count, minions, p95_ms = p95.as_secs_f64() * 1000.0,
            max_ms = self.samples[count - 1].as_secs_f64() * 1000.0,
            missed_tick_deadlines = over_budget,
            rx_udp_bytes_per_second_by_seat = ?rx, tx_udp_bytes_per_second_by_seat = ?tx,
            "Campaign profile"
        );
        self.samples.clear();
        self.inbound.fill(0);
        self.outbound.fill(0);
    }
}
