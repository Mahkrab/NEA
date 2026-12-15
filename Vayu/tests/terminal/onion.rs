//! Test the remote CLI separately from the local relay and offline proxy tests.

use std::{io, path::Path, time::Duration};

use super::{VAYU, Terminal, PASSPHRASE, CommandBuilder};

/// ### Exercise plain `vayu` without touching the user's default profile
///
/// #### Arguments
///
/// * `path` - Temporary data directory, private to this test client
/// * `arguments` - Additional options for this launch
fn isolated(path: &Path, arguments: &[&str]) -> Terminal {
    let mut command = CommandBuilder::new(VAYU);
    command.arg("--plain");
    #[cfg(target_os = "linux")]
    command.env("XDG_DATA_HOME", path);
    #[cfg(not(target_os = "linux"))]
    command.args(["--profile", path.to_str().unwrap()]);
    command.args(arguments);
    Terminal::spawn(command)
}

/// ### Supply the trusted address privately before creating a disposable profile
///
/// #### Arguments
///
/// * `path` - Empty profile directory for one participant
/// * `address` - Full onion hostname obtained over authenticated SSH
fn remote(path: &Path, address: &str) -> Terminal {
    let mut client = isolated(path, &["--tor"]);
    client.hidden("address from a trusted channel: ", address);
    client
}

/// ### Stop on a bad address without creating a profile or echoing the input
#[test]
fn invalid_onion_stops_before_profile_setup() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("bell");
    let mut client = remote(&path, "sensitive-invalid-host");
    let output = client.until("Invalid v3 onion address");
    assert!(!output.contains("sensitive-invalid-host"));
    assert!(!path.exists());
    client.exit(false);
}

/// ### Never infer a local test relay when the profile or its route is missing
#[test]
fn missing_route_requires_setup() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("new");
    let mut client = isolated(&path, &[]);
    client.until("No relay saved.");
    client.exit(false);
    assert!(!path.exists());

    let path = root.path().join("existing");
    drop(vayu::profile::Profile::create(&path, PASSPHRASE).unwrap());
    let mut client = Terminal::start(VAYU, &["--profile", path.to_str().unwrap()]);
    client.hidden("Profile passphrase: ", PASSPHRASE);
    client.until("No relay saved.");
    client.exit(false);
}

/// ### A local test profile needs its port even when a Tor service is available
#[test]
fn local_profile_requires_explicit_port() {
    let directory = tempfile::tempdir().unwrap();
    let (_relay, port) = super::relay();
    let mut client = Terminal::create(directory.path(), &port);
    client.line("/quit");
    client.exit(true);
    for flags in [&[][..], &["--tor"]] {
        let mut args = vec!["--profile", directory.path().to_str().unwrap()];
        args.extend_from_slice(flags);
        let mut client = Terminal::start(VAYU, &args);
        client.hidden("Profile passphrase: ", PASSPHRASE);
        client.until("Specify --port PORT.");
        client.exit(false);
    }
}

/// ### Open a fresh mailbox through the real Tor client
///
/// #### Arguments
///
/// * `path` - New profile for this test
/// * `address` - Trusted hostname read by the test runner
fn create(path: &Path, address: &str) -> Terminal {
    let mut client = remote(path, address);
    let prompt = client.until("Create a new protected profile? [y/N] ");
    assert!(!prompt.contains(address));
    client.line("y");
    client.hidden("Choose a passphrase: ", PASSPHRASE);
    client.hidden("Repeat the passphrase: ", PASSPHRASE);
    client.until_with_timeout("Connected to relay through Tor.", Duration::from_secs(110));
    client
}

/// ### Unlock a saved remote chat without supplying any relay options
///
/// #### Arguments
///
/// * `path` - Data directory used for the first login
/// * `name` - Verified peer in the saved conversation
fn reopen(path: &Path, name: &str) -> Terminal {
    let mut client = isolated(path, &[]);
    client.hidden("Profile passphrase: ", PASSPHRASE);
    client.until_with_timeout("Connected to relay through Tor.", Duration::from_secs(110));
    client.until(&format!("Resumed conversation with {name}."));
    client
}

/// ### Set up a verified chat with two disposable profiles
///
/// Read the hostname from stdin so it never appairs in the test command.
/// The relay may retain signed receipts for these temporary mailboxes.
///
/// #### Arguments
///
/// * `root` - Temporary directory kept alive across client restarts
fn start_chat(root: &Path) -> (Terminal, Terminal) {
    let mut address = String::new();
    io::stdin().read_line(&mut address).unwrap();
    let address = address.trim_end();
    assert!(address.parse::<vayu::relay::OnionAddress>().is_ok(), "Expected a v3 address on stdin");
    let mut bell = create(&root.join("bell"), address);
    let mut watson = create(&root.join("watson"), address);

    let (bell_invite, bell_fingerprint) = bell.share();
    let (watson_invite, watson_fingerprint) = watson.share();
    watson.verify("Bell", &bell_invite, &bell_fingerprint);
    bell.verify("Watson", &watson_invite, &watson_fingerprint);
    bell.line("/chat");
    bell.until("Relay accepted the conversation invitation.");
    watson.until("Conversation with Bell ready.");

    (bell, watson)
}

/// ### Exchange messages and receipts over Tor before and after reopening both profiles
#[test]
#[ignore = "requires a trusted onion hostname on stdin and Tor on 127.0.0.1:9050"]
fn live_onion_exchange() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bell, mut watson) = start_chat(directory.path());
    bell.line("Tea is ready.");
    bell.until("Relay accepted for forwarding. Message #1 awaiting receipt.");
    watson.until("Bell: Tea is ready.");
    bell.until("Message #1: recipient confirmed receipt.");
    watson.line("On my way.");
    watson.until("Relay accepted for forwarding. Message #1 awaiting receipt.");
    bell.until("Watson: On my way.");
    watson.until("Message #1: recipient confirmed receipt.");

    for mut client in [bell, watson] {
        client.line("/quit");
        client.exit(true);
    }

    let mut bell = reopen(&directory.path().join("bell"), "Watson");
    let mut watson = reopen(&directory.path().join("watson"), "Bell");
    bell.line("Back again.");
    bell.until("Relay accepted for forwarding. Message #2 awaiting receipt.");
    watson.until("Bell: Back again.");
    bell.until("Message #2: recipient confirmed receipt.");

    for mut client in [bell, watson] {
        client.line("/quit");
        client.exit(true);
    }
}

/// ### Collect a queued message and its signed receipt in separate sessions
///
/// Both clients use this machine's Tor service. Checking the originating IPs
/// on separate networks also requires a second machine and relay observations.
#[test]
#[ignore = "requires a trusted onion hostname on stdin and Tor on 127.0.0.1:9050"]
fn live_delayed_exchange() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bell, mut watson) = start_chat(directory.path());
    watson.line("/quit");
    watson.exit(true);

    // Allow Tor to propagate the close. Only the queue reply proves Watson is offline.
    std::thread::sleep(Duration::from_secs(2));
    bell.line("See you tomorrow.");
    bell.until("Relay queued the message in memory. Message #1 awaiting receipt.");
    bell.line("/quit");
    bell.exit(true);

    let mut watson = reopen(&directory.path().join("watson"), "Bell");
    watson.until("Bell: See you tomorrow.");
    // The next prompt follows the attempt to send the receipt.
    assert!(!watson.until("> ").contains("Could not send the receipt"));
    watson.line("/quit");
    watson.exit(true);

    let mut bell = reopen(&directory.path().join("bell"), "Watson");
    bell.until("Message #1: recipient confirmed receipt.");
    bell.line("/retry");
    bell.until("No messages awaiting confirmation.");
    bell.line("/quit");
    bell.exit(true);
}
