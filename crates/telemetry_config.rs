use std::time::Duration;

use gotel::{ApplicationConfig, opentelemetry::KeyValue, process::Runtime};

#[cfg(not(debug_assertions))]
const RELEASE_OTLP_ENDPOINT: &str = "https://telemtry.crosswinds.game";

pub(crate) struct Telemetry(Option<Runtime>);

impl Telemetry {
    pub(crate) fn start(service: &str) -> Self {
        let mut config = ApplicationConfig::new(service);
        let version = option_env!("CROSSWINDS_BUILD_REVISION").unwrap_or(env!("CARGO_PKG_VERSION"));
        let build_environment = if cfg!(debug_assertions) {
            "development"
        } else {
            "production"
        };
        config.resources.extend([
            KeyValue::new("service.version", version),
            KeyValue::new("service.instance.id", uuid::Uuid::new_v4().to_string()),
            KeyValue::new(
                "deployment.environment.name",
                std::env::var("CROSSWINDS_TELEMETRY_ENVIRONMENT")
                    .unwrap_or_else(|_| build_environment.into()),
            ),
        ]);
        #[cfg(debug_assertions)]
        let runtime = Runtime::start(config);
        #[cfg(not(debug_assertions))]
        let runtime = Runtime::start_with_default_endpoint(config, RELEASE_OTLP_ENDPOINT);

        match runtime {
            Ok(runtime) => Self(runtime),
            Err(_) => {
                eprintln!(
                    "Crosswinds telemetry could not initialize. Check the OTLP configuration."
                );
                Self(None)
            }
        }
    }
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take()
            && !runtime.shutdown(Duration::from_secs(3))
        {
            eprintln!("Crosswinds telemetry did not flush completely.");
        }
    }
}
