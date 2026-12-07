use clap::Parser;
use crosswinds_server::{config::Config, transport::serve};

fn main() -> std::io::Result<()> {
    let config = Config::parse();
    let _telemetry = crosswinds_telemetry::Runtime::start("crosswinds-server");
    serve(config)
}
