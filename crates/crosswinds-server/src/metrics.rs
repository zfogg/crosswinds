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

use crate::{
    input_validation::InputRejection,
    lobby::{DraftError, DraftSummary},
};
use crosswinds_protocol::RoomMode;
use gotel::{
    metrics::{Samples, WindowGauge, elapsed_millis},
    opentelemetry::{
        KeyValue,
        metrics::{Counter, Histogram},
    },
    process::Span as Operation,
};
use std::time::Instant;

pub(crate) struct RoomMetrics {
    tick: Histogram<f64>,
    scheduler: Histogram<f64>,
    rejected: Counter<u64>,
    missed: Counter<u64>,
    draft_duration: Histogram<f64>,
    draft_auto_picks: Counter<u64>,
    draft_lock_rejections: Counter<u64>,
    draft_swaps: Counter<u64>,
    tick_p95: WindowGauge,
    overrun_ratio: WindowGauge,
    wire_bytes: WindowGauge,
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
        let meter = gotel::process::meter("crosswinds")?;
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
                .f64_histogram("server.tick.duration")
                .with_unit("ms")
                .with_boundaries(vec![1.0, 2.0, 4.0, 8.0, 12.0, 16.667, 25.0, 50.0, 100.0])
                .build(),
            scheduler: meter
                .f64_histogram("server.tick.scheduler_delay")
                .with_unit("ms")
                .with_boundaries(vec![1.0, 2.0, 4.0, 8.0, 16.667, 33.333, 100.0])
                .build(),
            rejected: meter.u64_counter("server.input.rejected").build(),
            missed: meter.u64_counter("server.tick.overruns").build(),
            draft_duration: meter
                .f64_histogram("draft.duration")
                .with_unit("s")
                .with_boundaries(vec![5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0])
                .build(),
            draft_auto_picks: meter.u64_counter("draft.auto_picks").build(),
            draft_lock_rejections: meter.u64_counter("draft.lock_rejections").build(),
            draft_swaps: meter.u64_counter("draft.swaps").build(),
            tick_p95: WindowGauge::new(&meter, "server.tick.p95", "ms"),
            overrun_ratio: WindowGauge::new(&meter, "server.tick.overrun_ratio", "1"),
            wire_bytes: WindowGauge::new(&meter, "server.link.tx_bytes.p95", "By"),
            active_since: None,
            previous_start: None,
            rate: 1.0,
            overruns: 0,
            durations: Samples::default(),
            outbound: std::array::from_fn(|_| Samples::default()),
            tags: vec![
                KeyValue::new("region", region),
                KeyValue::new("room_mode", if managed { "managed" } else { "standalone" }),
                KeyValue::new("rate_mode", "normal"),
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

    pub fn record(&mut self, start: Instant, rate: f64, parent: &gotel::opentelemetry::Context) {
        if self.rate != rate {
            self.reset();
            self.rate = rate;
            self.tags[2] = KeyValue::new(
                "rate_mode",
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
                    gotel::opentelemetry::trace::SpanKind::Internal,
                    parent,
                    std::time::SystemTime::now(),
                );
                anomaly.attribute("reason", "tick_overrun");
                anomaly.attribute("overrun_ratio", ratio);
                anomaly.finish("degraded", None);
            }
        }
        if let Some(bytes) = max_wire_p95 {
            self.wire_bytes.record(bytes, &self.tags);
        }
        if samples >= 300 || max_wire_p95.is_some() {
            gotel::process::export_completed_windows();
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
        self.rejected.add(1, &[KeyValue::new("reason", reason)]);
    }

    pub fn draft_completed(&self, mode: RoomMode, summary: DraftSummary) {
        let mode_label = draft_mode_label(mode);
        let outcome = if summary.timed_out {
            "timeout"
        } else {
            "completed"
        };
        let seconds = summary.duration_ticks as f64 / f64::from(MATCH_TICK_HZ);
        self.draft_duration.record(
            seconds,
            &[
                KeyValue::new("game.mode", mode_label),
                KeyValue::new("outcome", outcome),
            ],
        );
        if summary.hover_auto_picks > 0 {
            self.draft_auto_picks.add(
                u64::from(summary.hover_auto_picks),
                &[
                    KeyValue::new("game.mode", mode_label),
                    KeyValue::new("source", "hover"),
                ],
            );
        }
        if summary.fallback_auto_picks > 0 {
            self.draft_auto_picks.add(
                u64::from(summary.fallback_auto_picks),
                &[
                    KeyValue::new("game.mode", mode_label),
                    KeyValue::new("source", "fallback"),
                ],
            );
        }
    }

    pub fn draft_lock_rejected(&self, mode: RoomMode, error: DraftError) {
        self.draft_lock_rejections.add(
            1,
            &[
                KeyValue::new("game.mode", draft_mode_label(mode)),
                KeyValue::new("reason", draft_error_reason(error)),
            ],
        );
    }

    pub fn draft_swap(&self, mode: RoomMode, accepted: bool) {
        self.draft_swaps.add(
            1,
            &[
                KeyValue::new("game.mode", draft_mode_label(mode)),
                KeyValue::new("outcome", if accepted { "accepted" } else { "rejected" }),
            ],
        );
    }
}

pub(crate) const fn draft_mode_label(mode: RoomMode) -> &'static str {
    match mode {
        RoomMode::Campaign => "campaign",
        RoomMode::Arena => "arena",
        RoomMode::Coop => "coop",
    }
}

pub(crate) const fn draft_error_reason(error: DraftError) -> &'static str {
    match error {
        DraftError::WrongPhase => "wrong_phase",
        DraftError::AlreadyLocked => "already_locked",
        DraftError::DuplicateOnTeam(_) => "duplicate_on_team",
        DraftError::HeroBanned(_) => "hero_banned",
        DraftError::SeatNotConnected => "seat_not_connected",
    }
}
