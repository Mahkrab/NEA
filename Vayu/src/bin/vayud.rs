//! Run the Vayu relay in the foreground so systemd can supervise it directly.

use std::{
    env, thread,
    process::ExitCode,
    io::{self, Write},
};

use vayu::relay::{LocalRelay, DEFAULT_PORT};

/// ### Relay options for the service manager
const HELP: &str = "Vayu relay daemon

Usage:
  vayud [--port PORT]

Listen on 127.0.0.1, using port 7000 by default. Port 0 selects a free port.
Stopping the relay clears all queued messages and receipts.
";

/// ### Start the relay without opening a client profile
///
/// #### Errors
///
/// * Invalid options or a failed bind return a failing exit status
/// * A failed startup announcement also stops the relay
fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let port = match args.as_slice() {
        [] => Some(DEFAULT_PORT),
        [flag] if flag == "-h" || flag == "--help" => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        [flag, value] if flag == "--port" => value.to_str().and_then(|port| port.parse().ok()),
        _ => None,
    };
    let Some(port) = port else {
        eprintln!("Error: Invalid arguments. Run vayud --help for usage.");
        return ExitCode::FAILURE;
    };

    let relay = match LocalRelay::bind(port) {
        Ok(relay) => relay,
        Err(error) => {
            eprintln!("Error: Could not start the local relay. {error}");
            return ExitCode::FAILURE;
        }
    };
    // Tests and service managers can read the assigned port even through a pipe.
    let mut output = io::stdout();
    if writeln!(output, "Relay listening on 127.0.0.1:{}", relay.port())
        .and_then(|()| output.flush())
        .is_err()
    {
        eprintln!("Error: Could not report the relay port.");
        return ExitCode::FAILURE;
    }

    // Dropping the handle shuts down the listener and its workers.
    loop {
        thread::park();
    }
}
