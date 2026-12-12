//! Starts an interactive Vayu client or a standalone loopback relay.

mod cli;

use std::process::ExitCode;

/// ### Run the command-line entry point and report startup errors
fn main() -> ExitCode {
    match cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}
