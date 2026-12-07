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
        let p99 = self.samples[(count * 99).div_ceil(100) - 1];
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
            p99_ms = p99.as_secs_f64() * 1000.0,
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

use crate::input_validation::InputRejection;
use crosswinds_telemetry::{
    KeyValue, Operation, Samples, elapsed_millis,
    opentelemetry::metrics::{Counter, Gauge, Histogram},
};
use std::time::Instant;

pub(crate) struct RoomMetrics {
    tick: Histogram<f64>,
    scheduler: Histogram<f64>,
    rejected: Counter<u64>,
    missed: Counter<u64>,
    tick_p95: Gauge<f64>,
    overrun_ratio: Gauge<f64>,
    wire_bytes: Gauge<f64>,
    active_since: Option<Instant>,
    previous_start: Option<Instant>,
    rate: f64,
    overruns: usize,
    durations: Samples,
    outbound: [Samples; SEAT_COUNT],
    tags: Vec<KeyValue>,
}

impl RoomMetrics {
    pub fn new(managed: bool) -> Option<Self> {
        let meter = crosswinds_telemetry::meter()?;
        let region = std::env::var("CROSSWINDS_ROOM_REGION")
            .ok()
            .filter(|region| {
                (1..=48).contains(&region.len())
                    && region
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
            .unwrap_or_else(|| "local".into());
        Some(Self {
            tick: meter
                .f64_histogram("crosswinds.server.tick.duration")
                .with_unit("ms")
                .with_boundaries(vec![1.0, 2.0, 4.0, 8.0, 12.0, 16.667, 25.0, 50.0, 100.0])
                .build(),
            scheduler: meter
                .f64_histogram("crosswinds.server.tick.scheduler_delay")
                .with_unit("ms")
                .with_boundaries(vec![1.0, 2.0, 4.0, 8.0, 16.667, 33.333, 100.0])
                .build(),
            rejected: meter
                .u64_counter("crosswinds.server.input.rejected")
                .build(),
            missed: meter.u64_counter("crosswinds.server.tick.overruns").build(),
            tick_p95: meter
                .f64_gauge("crosswinds.server.tick.p95")
                .with_unit("ms")
                .build(),
            overrun_ratio: meter
                .f64_gauge("crosswinds.server.tick.overrun_ratio")
                .with_unit("1")
                .build(),
            wire_bytes: meter
                .f64_gauge("crosswinds.server.link.tx_bytes.p95")
                .with_unit("By")
                .build(),
            active_since: None,
            previous_start: None,
            rate: 1.0,
            overruns: 0,
            durations: Samples::default(),
            outbound: std::array::from_fn(|_| Samples::default()),
            tags: vec![
                KeyValue::new("crosswinds.region", region),
                KeyValue::new(
                    "crosswinds.room_mode",
                    if managed { "managed" } else { "standalone" },
                ),
                KeyValue::new("crosswinds.rate_mode", "normal"),
            ],
        })
    }

    pub fn reset(&mut self) {
        self.active_since = None;
        self.previous_start = None;
        self.overruns = 0;
        self.durations.clear();
        for outbound in &mut self.outbound {
            outbound.clear();
        }
    }

    pub fn record(&mut self, start: Instant, rate: f64, parent: &crosswinds_telemetry::Context) {
        if self.rate != rate {
            self.reset();
            self.rate = rate;
            self.tags[2] = KeyValue::new(
                "crosswinds.rate_mode",
                if rate == 1.0 {
                    "normal"
                } else if rate > 1.0 {
                    "accelerated"
                } else {
                    "slow"
                },
            );
        }
        let duration = elapsed_millis(start.elapsed());
        let limit = 1000.0 / (f64::from(MATCH_TICK_HZ) * rate);
        self.tick.record(duration, &self.tags);
        if let Some(previous) = self.previous_start.replace(start) {
            self.scheduler.record(
                (elapsed_millis(start.duration_since(previous)) - limit).max(0.0),
                &self.tags,
            );
        }
        self.durations.push(duration);
        if duration > limit {
            self.overruns += 1;
            self.missed.add(1, &self.tags);
        }
        let since = *self.active_since.get_or_insert(start);
        if start.duration_since(since) < Duration::from_secs(10) {
            return;
        }
        let samples = self.durations.len();
        let p95 = self.durations.p95_and_clear();
        let max_wire_p95 = self
            .outbound
            .iter_mut()
            .filter_map(Samples::p95_and_clear)
            .reduce(f64::max);
        if samples >= 300 {
            self.tick_p95
                .record(p95.expect("at least 300 samples"), &self.tags);
            let ratio = self.overruns as f64 / samples as f64;
            self.overrun_ratio.record(ratio, &self.tags);
            if ratio > 0.05 {
                let anomaly = Operation::at(
                    "server.tick_anomaly",
                    crosswinds_telemetry::SpanKind::Internal,
                    parent,
                    std::time::SystemTime::now(),
                );
                anomaly.attribute("crosswinds.reason", "tick_overrun");
                anomaly.attribute("crosswinds.overrun_ratio", ratio);
                anomaly.finish("degraded", None);
            }
        }
        if let Some(bytes) = max_wire_p95 {
            self.wire_bytes.record(bytes, &self.tags);
        }
        self.overruns = 0;
        self.active_since = Some(start);
    }

    pub fn sent(&mut self, bytes: [usize; SEAT_COUNT]) {
        for (samples, bytes) in self.outbound.iter_mut().zip(bytes) {
            if bytes != 0 {
                samples.push(bytes as f64);
            }
        }
    }

    pub fn reject(&self, error: InputRejection) {
        let reason = match error {
            InputRejection::WrongMatch => "wrong_match",
            InputRejection::TickOutsideWindow => "tick_outside_window",
            InputRejection::DuplicateOrOldSequence => "duplicate_or_old_sequence",
            InputRejection::TickOccupied => "tick_occupied",
            InputRejection::InvalidVector => "invalid_vector",
        };
        self.rejected
            .add(1, &[KeyValue::new("crosswinds.reason", reason)]);
    }
}
