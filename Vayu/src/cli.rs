//! Command-line options and protected profile setup.

mod link;
mod session;

use std::{
    env, fmt,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    thread,
};

use vayu::{
    profile::Profile,
    relay::{LocalRelay, RelayConnection},
};
use zeroize::Zeroizing;

/// ### Default port for local relay connections
const DEFAULT_PORT: u16 = 7000;

/// ### Command-line usage shown on request
const HELP: &str = "Vayu local encrypted messenger

Usage:
  vayu [--profile DIRECTORY] [--port PORT]
  vayu relay [--port PORT]

The client creates or opens its default profile and prompts for a hidden passphrase.
Use --profile DIRECTORY for a separate identity. Both commands default to port 7000.
The relay listens on IPv4 loopback and runs until Ctrl-C.

Unlocking a profile resumes its saved chat when the contact has a verified mailbox.
Reconnecting collects waiting messages automatically. Both clients must be online to start a chat.
Once connected, type /help for commands.
";

type Result<T> = std::result::Result<T, CliError>;

/// ### Safe errors for terminal and startup operations
pub(super) enum CliError {
    Usage,
    Terminal,
    PassphrasesDiffer,
    StartRelay(vayu::Error),
    ConnectRelay(vayu::Error),
    RelayLost(vayu::Error),
    Profile(vayu::Error),
    Io(io::Error),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => f.write_str("Invalid arguments. Run vayu --help for usage."),
            Self::Terminal => f.write_str("A terminal is required for the hidden passphrase prompt."),
            Self::PassphrasesDiffer => f.write_str("The passphrases do not match."),
            Self::StartRelay(error) => write!(f, "Could not start the local relay. {error}"),
            Self::ConnectRelay(error @ vayu::Error::RelayIo(_)) => {
                write!(f, "Could not connect. Check the local relay and port. {error}")
            }
            Self::ConnectRelay(error) => write!(f, "Could not connect. {error}"),
            Self::RelayLost(error) => write!(f, "Relay connection lost. Restart the client to reconnect. {error}"),
            Self::Profile(error) => error.fmt(f),
            Self::Io(error) => write!(f, "Terminal I/O failed ({})", error.kind()),
        }
    }
}

impl From<vayu::Error> for CliError {
    fn from(error: vayu::Error) -> Self {
        Self::Profile(error)
    }
}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// ### Select the client, relay or help entry point
///
/// #### Errors
///
/// * `CliError::Usage` for invalid command-line arguments
/// * Profile, relay or terminal errors prevent startup
pub(super) fn run() -> Result<()> {
    let mut arguments = env::args_os().skip(1).peekable();
    let relay = arguments.next_if(|argument| argument == "relay").is_some();
    let mut profile = None;
    let mut port = None;
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("-h" | "--help") => {
                print!("{HELP}");
                return Ok(());
            }
            Some("--profile") if !relay && profile.is_none() => {
                let directory = arguments.next().ok_or(CliError::Usage)?;
                if directory.is_empty() {
                    return Err(CliError::Usage);
                }
                profile = Some(PathBuf::from(directory));
            }
            Some("--port") if port.is_none() => {
                port = Some(
                    arguments
                        .next()
                        .and_then(|value| value.to_str()?.parse::<u16>().ok())
                        .filter(|value| relay || *value != 0)
                        .ok_or(CliError::Usage)?,
                );
            }
            _ => return Err(CliError::Usage),
        }
    }
    let port = port.unwrap_or(DEFAULT_PORT);
    if relay {
        let relay = LocalRelay::bind(port).map_err(CliError::StartRelay)?;
        println!("Relay listening on 127.0.0.1:{}", relay.port());
        io::stdout().flush()?;
        loop {
            thread::park();
        }
    }

    let directory = match profile {
        Some(directory) => directory,
        None => Profile::default_directory()?,
    };
    let Some(profile) = open_profile(&directory)? else { return Ok(()) };
    let connection = RelayConnection::connect(port, &profile).map_err(CliError::ConnectRelay)?;
    session::run(profile, connection)
}

/// ### Offer to create a profile or unlock the existing database
///
/// #### Arguments
///
/// * `directory` - Profile directory selected by the caller
///
/// #### Errors
///
/// * `CliError::Terminal` if a terminal or hidden prompt is unavailable
/// * `CliError::PassphrasesDiffer` if confirmation does not match
/// * Profile and terminal I/O errors are returned to the caller
fn open_profile(directory: &Path) -> Result<Option<Profile>> {
    if !io::stdin().is_terminal() {
        return Err(CliError::Terminal);
    }
    if Profile::exists(directory)? {
        let passphrase = passphrase("Profile passphrase: ")?;
        return Ok(Some(Profile::open(directory, &passphrase)?));
    }

    print!("Create a new protected profile? [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        return Ok(None);
    }

    let chosen = passphrase("Choose a passphrase: ")?;
    let confirmation = passphrase("Repeat the passphrase: ")?;
    if *chosen != *confirmation {
        return Err(CliError::PassphrasesDiffer);
    }
    Ok(Some(Profile::create(directory, &chosen)?))
}

/// ### Read a passphrase with terminal echo disabled and clear the owned buffer on drop
///
/// #### Arguments
///
/// * `prompt` - Text displayed before reading the passphrase
///
/// #### Errors
///
/// * `CliError::Terminal` if the hidden prompt fails
fn passphrase(prompt: &str) -> Result<Zeroizing<String>> {
    rpassword::prompt_password(prompt)
        .map(Zeroizing::new)
        .map_err(|_| CliError::Terminal)
}
