//! Command-line options and protected profile setup.

mod link;
mod session;

use std::{
    env, fmt,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

use vayu::{
    profile::{Profile, RelayRoute},
    relay::{OnionAddress, RelayConnection},
};
use zeroize::Zeroizing;

/// ### SOCKS5 listener of the separately installed Tor service
const TOR_PORT: u16 = 9050;

/// ### Command-line usage shown on request
const HELP: &str = "Vayu encrypted messenger

Usage:
  vayu [--plain] [--profile DIRECTORY] [--tor] [--socks-port PORT | --port PORT]

The client creates or opens its default profile and prompts for a hidden passphrase.
Use --profile DIRECTORY for a separate identity.
Use --tor once to save the trusted onion address after login. Then run vayu to reconnect.
Tor listens on 127.0.0.1:9050 by default. Use --socks-port for another local Tor port.
For local tests use a separate profile and --port PORT without Tor options.

Unlocking a profile resumes its saved chat when the contact has a verified mailbox.
Reconnecting collects waiting messages automatically. Both clients must be online to start a chat.
Use Ctrl+K for actions, Ctrl+L for contacts, Ctrl+Q to quit, or --plain for a line-by-line session.
";

type Result<T> = std::result::Result<T, CliError>;

/// ### Safe errors for terminal and startup operations
pub(super) enum CliError {
    Usage,
    Terminal,
    PassphrasesDiffer,
    RelayMoved,
    RelayRequired,
    LocalPortRequired,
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
            Self::RelayRequired => {
                f.write_str("No relay saved. Use --tor to set up Tor or --port PORT for local tests.")
            }
            Self::LocalPortRequired => f.write_str("This is a local test profile. Specify --port PORT."),
            Self::ConnectRelay(vayu::Error::RelayIo(_)) => {
                f.write_str("Could not connect. Check that the relay is running and try again.")
            }
            Self::ConnectRelay(error) => write!(f, "Could not connect. {error}"),
            Self::RelayLost(error) => {
                write!(f, "Relay connection lost. Reopen the profile to reconnect. {error}")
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
/// * `CliError::RelayRequired` or `CliError::LocalPortRequired` if a route needs explicit setup
/// * Profile, relay or terminal errors prevent startup
pub(super) fn run() -> Result<()> {
    let mut arguments = env::args_os().skip(1);
    let mut plain = false;
    let mut tor = false;
    let mut profile = None;
    let mut port = None;
    let mut socks_port = None;
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("-h" | "--help") => {
                print!("{HELP}");
                return Ok(());
            }
            Some("--plain") if !plain => plain = true,
            Some("relay") => return Err(CliError::RelayMoved),
            Some("--profile") if profile.is_none() => {
                let directory = arguments.next().ok_or(CliError::Usage)?;
                if directory.is_empty() {
                    return Err(CliError::Usage);
                }
                profile = Some(PathBuf::from(directory));
            }
            Some("--tor") if !tor && port.is_none() => tor = true,
            Some(flag @ ("--port" | "--socks-port")) if port.is_none() && socks_port.is_none() => {
                let number = arguments
                    .next()
                    .and_then(|value| value.to_str()?.parse::<u16>().ok())
                    .filter(|value| *value != 0)
                    .ok_or(CliError::Usage)?;
                match flag {
                    "--socks-port" => socks_port = Some(number),
                    _ if !tor => port = Some(number),
                    _ => return Err(CliError::Usage),
                }
            }
            _ => return Err(CliError::Usage),
        }
    }
    let directory = match profile {
        Some(directory) => directory,
        None => Profile::default_directory()?,
    };
    let exists = Profile::exists(&directory)?;
    // Check a first address before creating a file. For existing profiles
    // unlock the database first so we can reuse a saved address.
    let first_address = if !exists && tor { Some(prompt_onion()?) } else { None };
    if !exists && !tor && port.is_none() {
        return Err(CliError::RelayRequired);
    }
    let Some(profile) = open_profile(&directory)? else { return Ok(()) };
    let plain = plain || !io::stdout().is_terminal() || env::var_os("TERM").is_some_and(|term| term == "dumb");
    let connection = if let Some(port) = port {
        RelayConnection::connect(port, &profile).map_err(CliError::ConnectRelay)?
    } else {
        connect_remote(&profile, tor, first_address, socks_port.unwrap_or(TOR_PORT))?
    };
    if plain {
        let route = if port.is_some() { "local relay" } else { "relay through Tor" };
        println!("Connected to {route}. Type /help for commands.");
    }
    session::run(profile, connection, plain, port.is_none())
}

/// ### Reuse the encrypted address or finish explicit Tor setup
///
/// #### Arguments
///
/// * `profile` - Unlocked profile for this session
/// * `setup` - Whether the user requested setup with `--tor`
/// * `first_address` - Address already checked before creating a new profile
/// * `socks_port` - Local proxy port for this run only
///
/// #### Errors
///
/// * `CliError::LocalPortRequired` if this profile belongs to a local test
/// * `CliError::RelayRequired` for an unconfigured profile without `--tor`
/// * Profile, prompt and connection errors stop the session before any retries
fn connect_remote(
    profile: &Profile,
    setup: bool,
    first_address: Option<OnionAddress>,
    socks_port: u16,
) -> Result<RelayConnection> {
    let address = match (profile.relay_route()?, first_address) {
        (Some(RelayRoute::Local), _) => return Err(CliError::LocalPortRequired),
        (_, Some(checked)) => checked,
        (Some(RelayRoute::Tor(saved)), _) => saved,
        (None, None) if setup => prompt_onion()?,
        (None, None) => return Err(CliError::RelayRequired),
    };
    println!("Connecting through Tor...");
    RelayConnection::connect_onion(&address, socks_port, profile).map_err(CliError::ConnectRelay)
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
