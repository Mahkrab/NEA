//! Test the remote CLI separately from the local relay and offline proxy tests.

use std::{io, path::Path, time::Duration};

use super::{VAYU, Terminal, PASSPHRASE};

/// ### Supply the trusted address privately before creating a disposable profile
///
/// #### Arguments
///
/// * `path` - Empty profile directory for one participant
/// * `address` - Full onion hostname obtained over authenticated SSH
fn remote(path: &Path, address: &str) -> Terminal {
    let mut client = Terminal::start(VAYU, &["--profile", path.to_str().unwrap(), "--tor"]);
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

/// ### Exchange an MLS Welcome, two messages and both signed receipts over Tor
///
/// Read the hostname from stdin so it never appairs in the test command.
/// The relay may retain signed receipts for these temporary mailboxes.
#[test]
#[ignore = "requires a trusted onion hostname on stdin and Tor on 127.0.0.1:9050"]
fn live_onion_exchange() {
    let mut address = String::new();
    io::stdin().read_line(&mut address).unwrap();
    let address = address.trim_end();
    assert!(address.parse::<vayu::relay::OnionAddress>().is_ok(), "Expected a v3 address on stdin");
    let directory = tempfile::tempdir().unwrap();
    let mut bell = create(&directory.path().join("bell"), address);
    let mut watson = create(&directory.path().join("watson"), address);

    let (bell_invite, bell_fingerprint) = bell.share();
    let (watson_invite, watson_fingerprint) = watson.share();
    watson.verify("Bell", &bell_invite, &bell_fingerprint);
    bell.verify("Watson", &watson_invite, &watson_fingerprint);
    bell.line("/chat");
    watson.until("Conversation with Bell ready.");

    bell.line("Tea is ready.");
    watson.until("Bell: Tea is ready.");
    bell.until("Message #1: recipient confirmed receipt.");
    watson.line("On my way.");
    bell.until("Watson: On my way.");
    watson.until("Message #1: recipient confirmed receipt.");

    for mut client in [bell, watson] {
        client.line("/quit");
        client.exit(true);
    }
}
