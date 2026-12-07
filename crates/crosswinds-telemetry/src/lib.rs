//! Process-owned telemetry. App code supplies names and bounded attributes.
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::{Duration, SystemTime},
};

pub use gotel::opentelemetry;
pub use gotel::tracers::{axum, tracing, ureq};
#[cfg(feature = "postgres")]
pub use gotel::{sequel, tracers::sqlx09};
pub use opentelemetry::{Context, KeyValue, trace::SpanKind};
use opentelemetry::{
    logs::{LogRecord, Logger, LoggerProvider, Severity},
    metrics::{Meter, MeterProvider},
    propagation::{Extractor, Injector, TextMapPropagator},
    trace::{Link, Status, TraceContextExt, Tracer, TracerProvider},
};
use opentelemetry_sdk::propagation::TraceContextPropagator;

static APPLICATION: OnceLock<gotel::Application> = OnceLock::new();
static WINDOW_EXPORT: OnceLock<mpsc::SyncSender<()>> = OnceLock::new();

/// Starts a process-specific provider only when an OTLP endpoint is configured.
/// Own this guard at the synchronous process entry point, outside a Tokio runtime.
pub struct Runtime(bool);

impl Runtime {
    pub fn start(service: &str) -> Self {
        let disabled = std::env::var("OTEL_SDK_DISABLED")
            .is_ok_and(|value| value.eq_ignore_ascii_case("true"));
        let configured = std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT")
            .is_ok_and(|value| !value.trim().is_empty());
        if disabled || !configured {
            return Self(false);
        }

        let mut config = gotel::ApplicationConfig::new(service);
        let version = option_env!("CROSSWINDS_BUILD_REVISION").unwrap_or(env!("CARGO_PKG_VERSION"));
        config.resources.extend([
            KeyValue::new("service.version", version),
            KeyValue::new("service.instance.id", uuid::Uuid::new_v4().to_string()),
            KeyValue::new(
                "deployment.environment.name",
                std::env::var("CROSSWINDS_TELEMETRY_ENVIRONMENT")
                    .unwrap_or_else(|_| "development".into()),
            ),
        ]);
        match gotel::Application::otlp(config) {
            Ok(app) => {
                let installed = APPLICATION.set(app).is_ok();
                if installed && let Some(app) = application() {
                    start_window_exporter(app);
                }
                Self(installed)
            }
            Err(_) => {
                eprintln!(
                    "Crosswinds telemetry could not initialize. Check the OTLP configuration."
                );
                Self(false)
            }
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if !self.0 {
            return;
        }
        let Some(app) = application() else { return };
        let (tx, rx) = mpsc::channel();
        let shutdown = std::thread::Builder::new()
            .name("otel-shutdown".into())
            .spawn(move || {
                let _ = tx.send(app.shutdown());
            });
        if shutdown.is_err() || !matches!(rx.recv_timeout(Duration::from_secs(3)), Ok(Ok(()))) {
            eprintln!("Crosswinds telemetry did not flush completely.");
        }
    }
}

pub fn application() -> Option<&'static gotel::Application> {
    APPLICATION.get()
}

pub fn meter() -> Option<Meter> {
    Some(application()?.meter_provider().meter("crosswinds"))
}

fn start_window_exporter(app: &'static gotel::Application) {
    let (sender, receiver) = mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name("otel-windows".into())
        .spawn(move || {
            while receiver.recv().is_ok() {
                let _ = app.meter_provider().force_flush();
            }
        });
    if worker.is_ok() {
        let _ = WINDOW_EXPORT.set(sender);
    }
}

/// Request collection after all gauges for a completed gameplay window have
/// been recorded. Export stays off the simulation and rendering threads.
/// One pending notification coalesces requests while the collector is busy.
pub fn export_completed_windows() {
    if let Some(sender) = WINDOW_EXPORT.get() {
        let _ = sender.try_send(());
    }
}

/// A source-named operation with explicit parentage. Dropping an unfinished
/// operation records cancellation, including dropped futures and room attempts.
#[derive(Debug, Default)]
pub struct Operation(Option<Context>, Option<&'static str>);

impl Operation {
    pub fn start(name: &'static str) -> Self {
        Self::at(
            name,
            SpanKind::Internal,
            &Context::current(),
            SystemTime::now(),
        )
    }

    pub fn at(name: &'static str, kind: SpanKind, parent: &Context, start: SystemTime) -> Self {
        Self::build(name, kind, parent, start, Vec::new())
    }

    pub fn linked(name: &'static str, contexts: impl IntoIterator<Item = Context>) -> Self {
        let links = contexts
            .into_iter()
            .filter_map(|context| {
                let reference = context.span();
                let span = reference.span_context();
                span.is_valid()
                    .then(|| Link::new(span.clone(), Vec::new(), 0))
            })
            .take(10)
            .collect();
        Self::build(
            name,
            SpanKind::Internal,
            &Context::current(),
            SystemTime::now(),
            links,
        )
    }

    fn build(
        name: &'static str,
        kind: SpanKind,
        parent: &Context,
        start: SystemTime,
        links: Vec<Link>,
    ) -> Self {
        Self(
            application().map(|app| {
                let tracer = app.tracer_provider().tracer("crosswinds");
                let span = tracer
                    .span_builder(name)
                    .with_kind(kind)
                    .with_start_time(start)
                    .with_links(links)
                    .start_with_context(&tracer, parent);
                parent.with_span(span)
            }),
            Some(name),
        )
    }

    pub fn context(&self) -> Context {
        self.0.clone().unwrap_or_else(Context::current)
    }

    pub fn attribute(&self, key: &'static str, value: impl Into<opentelemetry::Value>) {
        if let Some(context) = &self.0 {
            context.span().set_attribute(KeyValue::new(key, value));
        }
    }

    pub fn finish(mut self, outcome: &'static str, error: Option<&'static str>) {
        if let Some(context) = self.0.take() {
            let span = context.span();
            span.set_attribute(KeyValue::new("crosswinds.outcome", outcome));
            if let Some(error) = error {
                span.set_attribute(KeyValue::new("error.type", error));
                span.set_status(Status::error(error));
                if let Some(app) = application()
                    && let Some(event) = self.1
                {
                    let logger = app.logger_provider().logger("crosswinds");
                    let mut record = logger.create_log_record();
                    record.set_event_name(event);
                    record.set_body(error.into());
                    record.set_severity_number(Severity::Error);
                    record.add_attribute("error.type", error);
                    let sc = span.span_context();
                    record.set_trace_context(sc.trace_id(), sc.span_id(), Some(sc.trace_flags()));
                    logger.emit(record);
                }
            }
            span.end();
        }
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if let Some(context) = self.0.take() {
            let span = context.span();
            span.set_attribute(KeyValue::new("crosswinds.outcome", "cancelled"));
            span.end();
        }
    }
}

/// Only W3C trace context is propagated. Baggage and application headers stay local.
#[derive(Default)]
pub struct TraceHeaders(BTreeMap<String, String>);

impl TraceHeaders {
    pub fn from_context(context: &Context) -> Self {
        let mut headers = Self::default();
        TraceContextPropagator::new().inject_context(context, &mut headers);
        headers
    }

    pub fn insert(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }

    pub fn traceparent(&self) -> Option<&str> {
        self.0.get("traceparent").map(String::as_str)
    }

    pub fn context(&self) -> Context {
        TraceContextPropagator::new().extract_with_context(&Context::new(), self)
    }
}

impl IntoIterator for TraceHeaders {
    type Item = (String, String);
    type IntoIter = std::collections::btree_map::IntoIter<String, String>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl Injector for TraceHeaders {
    fn set(&mut self, key: &str, value: String) {
        self.insert(key, value);
    }
}

impl Extractor for TraceHeaders {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(String::as_str).collect()
    }
}

/// A window result is consumed by the metrics reader at most once. An
/// observable gauge omits the point completely when there is no new window.
pub struct WindowGauge {
    pending: Arc<Mutex<Option<WindowPoint>>>,
}

struct WindowPoint {
    value: f64,
    labels: Vec<KeyValue>,
}

impl WindowGauge {
    pub fn new(meter: &Meter, name: &'static str, unit: &'static str) -> Self {
        let pending = Arc::new(Mutex::new(None::<WindowPoint>));
        let observation = pending.clone();
        meter
            .f64_observable_gauge(name)
            .with_unit(unit)
            .with_callback(move |gauge| {
                if let Some(point) = observation
                    .lock()
                    .ok()
                    .and_then(|mut pending| pending.take())
                {
                    gauge.observe(point.value, &point.labels);
                }
            })
            .build();
        Self { pending }
    }

    pub fn record(&self, value: f64, labels: &[KeyValue]) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = Some(WindowPoint {
                value,
                labels: labels.to_vec(),
            });
        }
    }

    pub fn clear(&self) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = None;
        }
    }
}

/// Bounded samples for a single reporting window. Sorting happens once per
/// window, never for each observation.
#[derive(Default)]
pub struct Samples(Vec<f64>);

impl Samples {
    pub fn push(&mut self, value: f64) {
        if self.0.len() < 8192 && value.is_finite() {
            self.0.push(value);
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn p95_and_clear(&mut self) -> Option<f64> {
        if self.is_empty() {
            return None;
        }
        let index = (self.len() * 95).div_ceil(100) - 1;
        let (_, p95, _) = self.0.select_nth_unstable_by(index, f64::total_cmp);
        let p95 = *p95;
        self.clear();
        Some(p95)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

pub fn elapsed_millis(duration: std::time::Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_carrier_round_trips_context_and_rejects_invalid_ids() {
        let mut headers = TraceHeaders::default();
        headers.insert(
            "traceparent",
            "00-0123456789abcdef0123456789abcdef-1234567890abcdef-01".into(),
        );
        headers.insert("tracestate", "acme=opaque".into());
        let context = headers.context();
        assert!(context.span().span_context().is_remote());
        let output = TraceHeaders::from_context(&context);
        assert_eq!(output.traceparent(), headers.traceparent());
        assert_eq!(output.get("tracestate"), Some("acme=opaque"));
        headers.insert(
            "traceparent",
            "00-00000000000000000000000000000000-1234567890abcdef-01".into(),
        );
        assert!(
            TraceHeaders::from_context(&headers.context())
                .traceparent()
                .is_none()
        );
    }

    #[test]
    fn observable_windows_are_not_reexported_under_cumulative_temporality() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use opentelemetry_sdk::{
            error::OTelSdkResult,
            metrics::{
                SdkMeterProvider, Temporality, data::ResourceMetrics, exporter::PushMetricExporter,
            },
        };

        struct Capture(Arc<AtomicUsize>);

        impl PushMetricExporter for Capture {
            async fn export(&self, metrics: &ResourceMetrics) -> OTelSdkResult {
                let points = metrics
                    .scope_metrics()
                    .flat_map(|scope| scope.metrics())
                    .filter(|metric| metric.name() == "test.window")
                    .count();
                self.0.fetch_add(points, Ordering::Relaxed);
                Ok(())
            }

            fn force_flush(&self) -> OTelSdkResult {
                Ok(())
            }

            fn shutdown_with_timeout(&self, _: Duration) -> OTelSdkResult {
                Ok(())
            }

            fn temporality(&self) -> Temporality {
                Temporality::Cumulative
            }
        }

        let captured = Arc::new(AtomicUsize::new(0));
        let provider = SdkMeterProvider::builder()
            .with_periodic_exporter(Capture(captured.clone()))
            .build();
        let meter = provider.meter("test");
        let gauge = WindowGauge::new(&meter, "test.window", "1");
        let snapshots = || captured.load(Ordering::Relaxed);

        gauge.record(0.12, &[]);
        provider.force_flush().unwrap();
        assert_eq!(snapshots(), 1);
        provider.force_flush().unwrap();
        provider.force_flush().unwrap();
        assert_eq!(snapshots(), 1);

        gauge.record(2.0, &[]);
        gauge.clear();
        provider.force_flush().unwrap();
        assert_eq!(snapshots(), 1);
    }

    #[test]
    fn percentile_window_is_bounded_and_clears_when_read() {
        let mut samples = Samples::default();
        for value in (1..=100).rev() {
            samples.push(f64::from(value));
        }
        samples.push(f64::NAN);
        assert_eq!(samples.p95_and_clear(), Some(95.0));
        assert_eq!(samples.p95_and_clear(), None);
        for value in 0..12000 {
            samples.push(f64::from(value));
        }
        assert_eq!(samples.len(), 8192);
    }
}
