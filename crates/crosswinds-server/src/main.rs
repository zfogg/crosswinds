use clap::Parser;
use crosswinds_server::{config::Config, transport::serve};

fn main() -> std::io::Result<()> {
    serve(Config::parse())
}
