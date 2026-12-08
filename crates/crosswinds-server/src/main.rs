use clap::Parser;
use crosswinds_server::{config::Config, transport::serve};

#[path = "../../telemetry_config.rs"]
mod telemetry_config;

fn main() -> std::io::Result<()> {
    let config = Config::parse();
    let _telemetry = telemetry_config::Telemetry::start("crosswinds-server");
    serve(config)
}
