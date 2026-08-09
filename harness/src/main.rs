use std::process::ExitCode;

use clap::Parser;
use cli::Cli;

mod cli;

fn main() -> ExitCode {
    match cli::run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        // A run that failed is not a harness that failed, so nothing more is
        // said here; the table above has already said all of it.
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("cold: {e:#}");
            ExitCode::FAILURE
        }
    }
}
