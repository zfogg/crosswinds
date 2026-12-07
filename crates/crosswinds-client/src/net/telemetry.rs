use std::time::Duration;

use gotel::{
    metrics::{Samples, WindowGauge, elapsed_millis},
    opentelemetry::{
        KeyValue,
        metrics::{Counter, Histogram},
    },
    process::Span as Operation,
};

pub(super) struct ClientMetrics {
    duration: Histogram<f64>,
    accepted: Counter<u64>,
    frame: WindowGauge,
    gap: WindowGauge,
    age: WindowGauge,
    since: Option<Duration>,
    stale: bool,
    frames: Samples,
    gaps: Samples,
    ages: Samples,
}

impl ClientMetrics {
    pub fn new() -> Option<Self> {
        let meter = gotel::process::meter("crosswinds")?;
        Some(Self {
            duration: meter
                .f64_histogram("client.frame.duration")
                .with_unit("ms")
                .with_boundaries(vec![4.0, 8.0, 12.0, 16.667, 25.0, 33.333, 50.0, 100.0])
                .build(),
            accepted: meter.u64_counter("client.snapshots").build(),
            frame: WindowGauge::new(&meter, "client.frame.p95", "ms"),
            gap: WindowGauge::new(&meter, "client.snapshot_gap.p95", "ms"),
            age: WindowGauge::new(&meter, "client.snapshot_age.p95", "ms"),
            since: None,
            stale: false,
            frames: Samples::default(),
            gaps: Samples::default(),
            ages: Samples::default(),
        })
    }

    pub fn reset(&mut self) {
        self.since = None;
        self.stale = false;
        self.frames.clear();
        self.gaps.clear();
        self.ages.clear();
    }

    pub fn snapshot(&mut self, gap: Option<f64>) {
        self.accepted.add(
            1,
            &[KeyValue::new(
                "outcome",
                if gap.is_some() {
                    "accepted"
                } else {
                    "rejected"
                },
            )],
        );
        if let Some(gap) = gap {
            self.gaps.push(gap);
        }
    }

    pub fn frame(
        &mut self,
        time: Duration,
        delta: Duration,
        snapshot_age: f64,
        room: Option<&str>,
    ) {
        let frame = elapsed_millis(delta);
        self.duration.record(frame, &[]);
        self.frames.push(frame);
        self.ages.push(snapshot_age);

        let stale = snapshot_age >= 250.0;
        if stale && !self.stale {
            let anomaly = Operation::start("client.network_anomaly");
            anomaly.attribute("reason", "snapshot_starvation");
            if let Some(room) = room {
                anomaly.attribute("room.id", room.to_owned());
            }
            anomaly.finish("degraded", None);
        }
        self.stale = stale;
        let since = *self.since.get_or_insert(time);
        if time.saturating_sub(since) < Duration::from_secs(10) {
            return;
        }
        for (samples, gauge) in [
            (&mut self.frames, &self.frame),
            (&mut self.gaps, &self.gap),
            (&mut self.ages, &self.age),
        ] {
            if let Some(p95) = samples.p95_and_clear() {
                gauge.record(p95, &[]);
            }
        }
        gotel::process::export_completed_windows();
        self.since = Some(time);
    }
}
