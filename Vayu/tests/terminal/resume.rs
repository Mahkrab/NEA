//! Reopen saved chats through the real CLI and check when sending must stay blocked.

use std::path::Path;

use vayu::profile::Profile;

use super::{relay, Terminal, PASSPHRASE};

/// ### Reopen a client and wait for its first command prompt
///
/// #### Arguments
///
/// * `path` - Protected profile containing the saved state
/// * `port` - Port of the running test relay
fn reopen(path: &Path, port: &str) -> (Terminal, String) {
    let mut client = Terminal::client(path, port);
    client.hidden("Profile passphrase: ", PASSPHRASE);
    let startup = client.until("> ");
    assert!(startup.contains("Connected to local relay."));
    assert!(!startup.contains(PASSPHRASE));
    (client, startup)
}

/// ### Restart both clients and the relay, then exchange messages without another invitation
#[test]
fn both_clients_resume_and_reset_clears_the_selection() {
    let directory = tempfile::tempdir().unwrap();
    let bell_path = directory.path().join("bell");
    let watson_path = directory.path().join("watson");
    {
        let (_relay, port) = relay();
        let mut bell = Terminal::create(&bell_path, &port);
        let mut watson = Terminal::create(&watson_path, &port);
        let (bell_invite, bell_key) = bell.share();
        let (watson_invite, watson_key) = watson.share();
        bell.verify("Watson", &watson_invite, &watson_key);
        watson.verify("Bell", &bell_invite, &bell_key);
        bell.line("/chat");
        bell.until("Relay accepted the conversation invitation.");
        watson.until("Conversation with Bell ready.");
        for client in [&mut bell, &mut watson] {
            client.line("/quit");
            client.exit(true);
        }
    }

    let (_relay, port) = relay();
    let (mut watson, startup) = reopen(&watson_path, &port);
    assert!(startup.contains("Resumed conversation with Bell."));
    // Resuming a local conversation says nothing about the other client's availability.
    watson.line("Is Bell online?");
    watson.until("Relay queued the message in memory. Collection is not available yet.");
    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Resumed conversation with Watson."));
    bell.line("Back online");
    watson.until("Bell: Back online");
    watson.line("/send Welcome back");
    bell.until("Watson: Welcome back");

    // Selecting a different verified contact must never send through the resumed chat.
    let mut other = Terminal::create(&directory.path().join("other"), &port);
    let (invitation, fingerprint) = other.share();
    bell.verify("Other", &invitation, &fingerprint);
    bell.line("Wrong contact");
    bell.until("No active conversation");
    bell.line("/quit");
    bell.exit(true);
    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Resumed conversation with Watson."));
    bell.line("/chat");
    bell.until("The client already has a conversation");
    bell.line("/reset");
    bell.until("Type yes to confirm:");
    bell.line("yes");
    bell.until("Local conversation removed.");
    bell.line("/quit");
    bell.exit(true);

    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(!startup.contains("Resumed conversation"));
    assert!(!startup.contains("Saved conversation"));
    bell.line("No chat selected");
    bell.until("No active conversation");
}

/// ### Recover a verified contact missing its mailbox without replacing the MLS group
#[test]
fn older_chat_needs_one_signed_invitation() -> vayu::Result<()> {
    let directory = tempfile::tempdir()?;
    let bell_path = directory.path().join("bell");
    let watson_path = directory.path().join("watson");
    {
        // An older profile can have a verified signing key and conversation but no address.
        let mut bell = Profile::create(&bell_path, PASSPHRASE)?;
        let mut watson = Profile::create(&watson_path, PASSPHRASE)?;
        bell.verify_contact("Watson", &watson.contact_key()?)?;
        watson.verify_contact("Bell", &bell.contact_key()?)?;
        let welcome = watson.invite("Bell", &bell.key_package()?)?;
        bell.join("Watson", &welcome)?;
        assert!(bell.contact_mailbox("Watson")?.is_none());
    }

    let (_relay, port) = relay();
    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Saved conversation with Watson paused."));
    assert!(startup.contains("Use /add Watson"));
    assert!(!startup.contains("Resumed conversation"));
    bell.line("Missing address");
    let response = bell.until("> ");
    assert!(response.contains("Invalid or missing mailbox address"));
    assert!(!response.contains("Relay accepted"));

    let (mut watson, _) = reopen(&watson_path, &port);
    bell.add("Watson", &watson.share().0);
    bell.until("Contact already verified.");
    bell.line("Same conversation");
    watson.until("Bell: Same conversation");
    bell.line("/quit");
    bell.exit(true);

    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Resumed conversation with Watson."));
    bell.line("Address saved");
    watson.until("Bell: Address saved");
    Ok(())
}
