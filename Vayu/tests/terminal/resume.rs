//! Reopen saved chats through the real CLI and check when sending must stay blocked.

use std::path::Path;

use vayu::{profile::Profile, invitation::Invitation};

use super::{relay, Terminal, PASSPHRASE};

/// ### Start a verified conversation before testing a disconnect
///
/// #### Arguments
///
/// * `bell_path` - Sender's temporary profile directory
/// * `watson_path` - Recipient's temporary profile directory
///
/// #### Errors
///
/// * Profile, invitation or MLS errors prevent the clients from starting the chat
pub(super) fn saved_chat(bell_path: &Path, watson_path: &Path) -> vayu::Result<(Profile, Profile)> {
    let mut bell = Profile::create(bell_path, PASSPHRASE)?;
    let mut watson = Profile::create(watson_path, PASSPHRASE)?;
    let invitation = Invitation::parse(&Invitation::share(&mut watson)?)?;
    bell.verify_invitation("Watson", &invitation)?;
    watson.verify_invitation("Bell", &Invitation::parse(&Invitation::share(&mut bell)?)?)?;
    watson.join("Bell", &bell.invite("Watson", invitation.key_package())?)?;
    Ok((bell, watson))
}

/// ### Reopen a client and wait for its first command prompt
///
/// #### Arguments
///
/// * `path` - Protected profile containing the saved state
/// * `port` - Port of the running test relay
pub(super) fn reopen(path: &Path, port: &str) -> (Terminal, String) {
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
    watson.until("Relay queued the message in memory. Message #");
    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Resumed conversation with Watson."));
    bell.until("Watson: Is Bell online?");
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

/// ### Collect a full mailbox after the sender exits and reject a damaged message
#[test]
fn offline_messages_arrive_when_only_the_recipient_is_running() -> vayu::Result<()> {
    use vayu::relay::{MAILBOX_LIMIT, PayloadKind, RelayConnection, RelayEvent};

    let root = tempfile::tempdir()?;
    let watson_path = root.path().join("watson");
    let (_relay, port) = relay();
    let mut damaged = Vec::new();
    {
        let (mut bell, watson) = saved_chat(&root.path().join("bell"), &watson_path)?;
        let address = watson.mailbox_address();
        drop(watson);

        let mut sender = RelayConnection::connect(port.parse().unwrap(), &bell)?;
        for index in 0..MAILBOX_LIMIT {
            let mut bytes = bell.encrypt_for("Watson", &format!("Offline message [{index}]"))?;
            if index == 0 {
                *bytes.last_mut().unwrap() ^= 1;
                damaged.clone_from(&bytes);
            }
            sender.submit(address, PayloadKind::Message, &bytes)?;
            assert_eq!(sender.next_event()?, RelayEvent::Queued);
        }
    }

    // The relay is the only process left with a copy of these frames.
    let (mut watson, _) = reopen(&watson_path, &port);
    let output = watson.until(&format!("Bell: Offline message [{}]", MAILBOX_LIMIT - 1));
    assert!(output.contains("Incoming payload rejected:"));
    assert!(!output.contains("Offline message [0]"));
    let received: Vec<_> = output.lines().filter(|line| line.starts_with("Bell: ")).collect();
    let expected: Vec<_> = (1..MAILBOX_LIMIT).map(|i| format!("Bell: Offline message [{i}]")).collect();
    assert_eq!(received, expected);

    // The next submission's status establishes that the relay processed all
    // preceding receipts. None of those receipts should produce a status.
    watson.line("Back online");
    watson.until("Relay queued the message in memory.");
    watson.line("/quit");
    watson.exit(true);

    let profile = Profile::open(&watson_path, PASSPHRASE)?;
    let mut owner = RelayConnection::connect(port.parse().unwrap(), &profile)?;
    let bell = profile.contact_mailbox("Bell")?.unwrap();
    owner.submit(bell, PayloadKind::Message, &[42])?;
    assert_eq!(owner.next_event()?, RelayEvent::Delivery { kind: PayloadKind::Message, bytes: damaged });
    assert_eq!(owner.next_event()?, RelayEvent::Queued);
    Ok(())
}

/// ### Recover a lost receipt after restarting both profiles and the relay
#[test]
fn lost_receipt_retries_without_printing_twice() -> vayu::Result<()> {
    use vayu::relay::{LocalRelay, PayloadKind, RelayConnection, RelayEvent};

    let root = tempfile::tempdir()?;
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    {
        let (mut bell, mut watson) = saved_chat(&bell_path, &watson_path)?;
        let relay = LocalRelay::start()?;
        let mut sender = RelayConnection::connect(relay.port(), &bell)?;
        let mut owner = RelayConnection::connect(relay.port(), &watson)?;
        let saved = bell.prepare_message("Watson", watson.mailbox_address(), "Display once")?;
        sender.submit(watson.mailbox_address(), PayloadKind::Message, &saved.ciphertext)?;
        let RelayEvent::Delivery { bytes, .. } = owner.next_event()? else { panic!("expected a live delivery") };
        let (text, _unsent) = watson.receive_with_receipt(&bytes)?;
        assert_eq!(text.as_deref(), Some("Display once"));
        // Neither the recipient's receipt nor the sender's relay reply is processed.
    }

    let (_relay, port) = relay();
    let (mut watson, _) = reopen(&watson_path, &port);
    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Retried message #1."));
    bell.until("Message #1: recipient confirmed receipt.");
    bell.line("/retry");
    bell.until("No messages awaiting confirmation.");

    // A second, identical line typed deliberately is a distinct MLS message.
    bell.line("Display once");
    bell.until("Message #2: recipient confirmed receipt.");
    bell.line("End of test");
    let output = watson.until("Bell: End of test");
    assert_eq!(output.matches("Bell: Display once").count(), 1);
    assert!(!output.contains("Incoming payload rejected"));
    Ok(())
}

/// ### Return the saved receipt while the original recipient is offline
#[test]
fn sender_recovers_confirmation_after_missing_the_reply() {
    let root = tempfile::tempdir().unwrap();
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    let (_relay, port) = relay();
    let mut bell = Terminal::create(&bell_path, &port);
    let mut watson = Terminal::create(&watson_path, &port);
    let (a, key_a) = bell.share();
    let (b, key_b) = watson.share();
    bell.verify("Watson", &b, &key_b);
    watson.verify("Bell", &a, &key_a);
    bell.line("/chat");
    watson.until("Conversation with Bell ready.");
    watson.line("/quit");
    watson.exit(true);

    bell.line("A delayed exchange");
    bell.until("Relay queued the message in memory. Message #1 awaiting receipt.");
    bell.line("/retry");
    let retry = bell.until("Retried message #1.");
    assert!(!retry.contains("confirmed receipt"));
    bell.line("/quit");
    bell.exit(true);

    let (mut watson, _) = reopen(&watson_path, &port);
    watson.until("Bell: A delayed exchange");
    // A response to a subsequent submission ensures the receipt reached the relay.
    watson.line("Acknowledged");
    watson.until("Relay queued the message in memory.");
    watson.line("/quit");
    watson.exit(true);
    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Retried message #1."));
    bell.until("Message #1: recipient confirmed receipt.");
    bell.line("/retry");
    bell.until("No messages awaiting confirmation.");
}

/// ### Retry the background chat on login without redirecting the next send
#[test]
fn background_retry_keeps_the_last_chat_selected() -> vayu::Result<()> {
    let root = tempfile::tempdir()?;
    let bell_path = root.path().join("bell");
    let holmes_path = root.path().join("holmes");
    let watson_path = root.path().join("watson");
    {
        let (mut bell, watson) = saved_chat(&bell_path, &watson_path)?;
        bell.prepare_message("Watson", watson.mailbox_address(), "Retry for Watson")?;
        let mut holmes = Profile::create(&holmes_path, PASSPHRASE)?;
        let invitation = Invitation::parse(&Invitation::share(&mut holmes)?)?;
        bell.verify_invitation("Holmes", &invitation)?;
        holmes.verify_invitation("Bell", &Invitation::parse(&Invitation::share(&mut bell)?)?)?;
        holmes.join("Bell", &bell.invite("Holmes", invitation.key_package())?)?;
    }
    let (_server, port) = relay();
    let (mut watson, _) = reopen(&watson_path, &port);
    let (mut holmes, _) = reopen(&holmes_path, &port);
    let (mut bell, startup) = reopen(&bell_path, &port);
    assert!(startup.contains("Resumed conversation with Holmes."));
    watson.until("Bell: Retry for Watson");
    bell.until("Message #1: recipient confirmed receipt.");
    bell.line("New message for Holmes");
    holmes.until("Bell: New message for Holmes");
    bell.until("Message #2: recipient confirmed receipt.");
    bell.line("/quit");
    bell.exit(true);
    let mut bell = Profile::open(&bell_path, PASSPHRASE)?;
    assert_eq!(bell.conversation_contact()?.as_deref(), Some("Holmes"));
    bell.select_conversation("Watson")?;
    assert!(bell.pending_messages(bell.contact_mailbox("Watson")?.unwrap())?.is_empty());
    Ok(())
}
