//! Command-line options and protected profile setup.

mod link;
mod session;

use std::{
    env, fmt,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

use vayu::{
    profile::Profile,
    relay::{DEFAULT_PORT, OnionAddress, RelayConnection},
};
use zeroize::Zeroizing;

/// ### SOCKS5 listener of the separately installed Tor service
const TOR_PORT: u16 = 9050;

/// ### Command-line usage shown on request
const HELP: &str = "Vayu encrypted messenger

Usage:
  vayu [--profile DIRECTORY] [--tor | --port PORT]

The client creates or opens its default profile and prompts for a hidden passphrase.
Use --profile DIRECTORY for a separate identity.
Use --tor to enter a trusted onion address for this session. Tor must listen on 127.0.0.1:9050.
Without --tor the client uses a local vayud on 127.0.0.1, port 7000 unless --port is given.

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
    RelayMoved,
    ConnectRelay(vayu::Error),
    RelayLost(vayu::Error),
    Profile(vayu::Error),
    Io(io::Error),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => f.write_str("Invalid arguments. Run vayu --help for usage."),
            Self::Terminal => f.write_str("A terminal is required for hidden input."),
            Self::PassphrasesDiffer => f.write_str("The passphrases do not match."),
            Self::RelayMoved => f.write_str("Start the relay with vayud [--port PORT]."),
            Self::ConnectRelay(vayu::Error::RelayIo(_)) => {
                f.write_str("Could not connect. Check that the relay is running and try again.")
            }
            Self::ConnectRelay(error) => write!(f, "Could not connect. {error}"),
            Self::RelayLost(error) => {
                write!(f, "Relay connection lost. Reconnect using the same relay option. {error}")
            }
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

/// ### Choose one route, open the profile and log in to the relay
///
/// #### Errors
///
/// * `CliError::Usage` for invalid command-line arguments
/// * `CliError::RelayMoved` for the old relay command
/// * Profile, relay or terminal errors prevent startup
pub(super) fn run() -> Result<()> {
    let mut arguments = env::args_os().skip(1);
    let mut tor = false;
    let mut profile = None;
    let mut port = None;
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("-h" | "--help") => {
                print!("{HELP}");
                return Ok(());
            }
            Some("relay") => return Err(CliError::RelayMoved),
            Some("--profile") if profile.is_none() => {
                let directory = arguments.next().ok_or(CliError::Usage)?;
                if directory.is_empty() {
                    return Err(CliError::Usage);
                }
                profile = Some(PathBuf::from(directory));
            }
            Some("--tor") if !tor && port.is_none() => tor = true,
            Some("--port") if !tor && port.is_none() => {
                port = Some(
                    arguments
                        .next()
                        .and_then(|value| value.to_str()?.parse::<u16>().ok())
                        .filter(|value| *value != 0)
                        .ok_or(CliError::Usage)?,
                );
            }
            _ => return Err(CliError::Usage),
        }
    }
    // Ask before opening a profile. Neither a missing address nor a typo
    // should cause a remote session to connect to the local test relay.
    let onion = if tor { Some(prompt_onion()?) } else { None };

    let directory = match profile {
        Some(directory) => directory,
        None => Profile::default_directory()?,
    };
    let Some(profile) = open_profile(&directory)? else { return Ok(()) };
    let connection = match onion {
        Some(address) => {
            println!("Connecting through Tor...");
            RelayConnection::connect_onion(&address, TOR_PORT, &profile)
        }
        None => RelayConnection::connect(port.unwrap_or(DEFAULT_PORT), &profile),
    }
    .map_err(CliError::ConnectRelay)?;
    let route = if tor { "relay through Tor" } else { "local relay" };
    println!("Connected to {route}. Type /help for commands.");
    session::run(profile, connection)
}

/// ### Read the full onion hostname without echoing it or putting it in shell history
///
/// #### Errors
///
/// * `CliError::Terminal` if the hidden prompt is unavailable
/// * `CliError::ConnectRelay` with [`vayu::Error::InvalidOnionAddress`] if validation fails
fn prompt_onion() -> Result<OnionAddress> {
    if !io::stdin().is_terminal() {
        return Err(CliError::Terminal);
    }
    let address = rpassword::prompt_password("Paste the relay's .onion address from a trusted channel: ")
        .map_err(|_| CliError::Terminal)?;
    address.parse().map_err(CliError::ConnectRelay)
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
