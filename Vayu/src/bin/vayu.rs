//! Starts the interactive Vayu client.

// Keep the terminal interface private to the client executable.
#[path = "../cli/mod.rs"]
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
