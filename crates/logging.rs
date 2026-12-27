use bevy_log::LogPlugin;

pub fn init() {
    bevy_app::App::new().add_plugins(LogPlugin {
        custom_layer: |_| {
            let app = gotel::process::application()?;
            Some(Box::new(gotel::tracers::tracing::logs(app, |metadata| {
                // Named Crosswinds events are reviewed for export. Unnamed diagnostics may
                // include file paths, identifiers, or error text.
                metadata.is_event()
                    && (metadata.target() == "crosswinds_client"
                        || metadata.target().starts_with("crosswinds_client::")
                        || metadata.target() == "crosswinds_matchmaker"
                        || metadata.target().starts_with("crosswinds_matchmaker::")
                        || metadata.target() == "crosswinds_matchmaking_sim"
                        || metadata
                            .target()
                            .starts_with("crosswinds_matchmaking_sim::")
                        || metadata.target() == "crosswinds_server"
                        || metadata.target().starts_with("crosswinds_server::"))
                    && !metadata.name().starts_with("event ")
            })))
        },
        ..Default::default()
    });
}

/// Finish a span, routing its bounded failure reason through the application logger.
#[macro_export]
macro_rules! finish_span {
    ($span:expr, $name:literal, $outcome:expr, $error:expr $(,)?) => {{
        let span = $span;
        let outcome = $outcome;
        let error: Option<&'static str> = $error;
        if let Some(reason) = error {
            span.attribute("error.type", reason);
            let context = span.context();
            use gotel::opentelemetry::trace::TraceContextExt as _;
            if gotel::process::application().is_some() {
                context.span().set_status(gotel::opentelemetry::trace::Status::error(reason));
            }
            let _guard = context.attach();
            bevy_log::error!(name: $name, { error.type = reason, outcome }, "{reason}");
        }
        span.finish(outcome, None);
    }};
}
