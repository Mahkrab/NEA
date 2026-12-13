//! Exercises the relay on real loopback sockets.

#[path = "relay/login.rs"]
mod login;
#[path = "relay/receipts.rs"]
mod receipts;

use std::{
    io::{Read, Write},
    net::Shutdown,
};

#[cfg(feature = "sqlcipher")]
use vayu::{
    Error,
    profile::Profile,
    relay::{PayloadKind, RelayConnection, RelayEvent},
};
use vayu::{
    Result,
    relay::{LocalRelay, MAX_PAYLOAD_BYTES},
};
use login::raw_client;

/// ### Forward an MLS Welcome and encrypted messages between protected profiles
#[cfg(feature = "sqlcipher")]
#[test]
fn protected_profiles_exchange_mls_payloads_through_the_relay() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut bell = Profile::create(&directory.path().join("bell"), "test passphrase")?;
    let mut watson = Profile::create(&directory.path().join("watson"), "test passphrase")?;
    bell.verify_contact("Watson", &watson.contact_key()?)?;
    watson.verify_contact("Bell", &bell.contact_key()?)?;
    let relay = LocalRelay::start()?;
    let mut bell_connection = RelayConnection::connect(relay.port(), &bell)?;
    let mut watson_connection = RelayConnection::connect(relay.port(), &watson)?;

    let welcome = bell.invite("Watson", &watson.key_package()?)?;
    let delivered = deliver(&mut bell_connection, &mut watson_connection, PayloadKind::Welcome, &welcome)?;
    watson.join("Bell", &delivered)?;

    let text = "Hello, Watson. Can you hear me?";
    let encrypted = bell.encrypt(text)?;
    let mut altered = encrypted.clone();
    *altered.last_mut().unwrap() ^= 1;
    let delivered = deliver(&mut bell_connection, &mut watson_connection, PayloadKind::Message, &altered)?;
    assert!(matches!(watson.receive_with_receipt(&delivered), Err(Error::OpenMls { .. })));
    let delivered = deliver(&mut bell_connection, &mut watson_connection, PayloadKind::Message, &encrypted)?;
    // Check the actual forwarded bytes before either recipient decrypts them.
    assert!(!delivered.windows(text.len()).any(|part| part == text.as_bytes()));
    let (received, receipt) = watson.receive_with_receipt(&delivered)?;
    assert_eq!(received.as_deref(), Some(text));
    // A receipt prepared by Watson cannot be sent on Bell's authenticated socket.
    assert!(matches!(bell_connection.acknowledge(receipt), Err(Error::MailboxKeyUnavailable)));

    // Encrypting the same words again creates a new message with its own receipt.
    let repeated = bell.encrypt(text)?;
    assert_ne!(encrypted, repeated);
    let delivered = deliver(&mut bell_connection, &mut watson_connection, PayloadKind::Message, &repeated)?;
    let (received, receipt) = watson.receive_with_receipt(&delivered)?;
    assert_eq!(received.as_deref(), Some(text));
    watson_connection.acknowledge(receipt)?;
    assert!(matches!(bell_connection.next_event()?, RelayEvent::Confirmed(_)));

    let reply = "Loud and clear, Bell.";
    let encrypted = watson.encrypt(reply)?;
    let delivered = deliver(&mut watson_connection, &mut bell_connection, PayloadKind::Message, &encrypted)?;
    assert!(!delivered.windows(reply.len()).any(|part| part == reply.as_bytes()));
    assert_eq!(bell.receive(&delivered)?, reply);
    Ok(())
}

/// ### Check the size boundary and that a rejected submission leaves the connection usable
#[cfg(feature = "sqlcipher")]
#[test]
fn limits_outgoing_payloads_and_forwards_the_maximum() -> Result<()> {
    let relay = LocalRelay::start()?;
    let directory = tempfile::tempdir()?;
    let bell = Profile::create(&directory.path().join("bell"), "test passphrase")?;
    let watson = Profile::create(&directory.path().join("watson"), "test passphrase")?;
    let mut sender = RelayConnection::connect(relay.port(), &bell)?;
    let mut recipient = RelayConnection::connect(relay.port(), &watson)?;
    let bytes = vec![0xa5; MAX_PAYLOAD_BYTES + 1];
    assert!(matches!(
        sender.submit(recipient.mailbox_address(), PayloadKind::Message, &bytes),
        Err(Error::RelayFrameTooLarge)
    ));
    let _ = deliver(&mut sender, &mut recipient, PayloadKind::Message, &bytes[..MAX_PAYLOAD_BYTES])?;
    Ok(())
}

/// ### Check byte preservation and separate acceptance from delivery
///
/// #### Arguments
///
/// * `sender` - Submitting connection
/// * `recipient` - Receiving connection
/// * `kind` - Payload kind to submit and expect
/// * `bytes` - Payload to forward and compare
#[cfg(feature = "sqlcipher")]
fn deliver(
    sender: &mut RelayConnection,
    recipient: &mut RelayConnection,
    kind: PayloadKind,
    bytes: &[u8],
) -> Result<Vec<u8>> {
    sender.submit(recipient.mailbox_address(), kind, bytes)?;
    assert_eq!(sender.next_event()?, RelayEvent::Accepted);
    let RelayEvent::Delivery { kind: received_kind, bytes: delivered } = recipient.next_event()? else {
        panic!("expected a forwarded payload");
    };
    assert_eq!(received_kind, kind);
    assert_eq!(delivered, bytes);
    Ok(delivered)
}

/// ### Refuse bad headers and truncated frames and close only the offending connection
#[test]
fn rejects_malformed_and_oversized_input() -> Result<()> {
    let relay = LocalRelay::start()?;
    let mut weak_key = wire_header(35, 6, 3).to_vec();
    weak_key.extend([0; 32]);
    let mut truncated = message_frame(login::address(2), b"x");
    truncated.pop();
    let too_large = (35 + MAX_PAYLOAD_BYTES as u32).to_be_bytes();
    for (data, close_write, response) in [
        (wire_header(2, 6, 3).to_vec(), false, 6),  // missing mailbox
        (wire_header(35, 5, 3).to_vec(), false, 6), // previous protocol without sender confirmation
        (wire_header(35, 7, 3).to_vec(), false, 6), // future version
        (wire_header(35, 6, 0xff).to_vec(), false, 6),
        (wire_header(2, 6, 4).to_vec(), false, 6),   // forged acceptance
        (wire_header(2, 6, 12).to_vec(), false, 6),  // forged queue response
        (wire_header(2, 6, 13).to_vec(), false, 6),  // forged rejection
        (wire_header(97, 6, 14).to_vec(), false, 6), // short receipt
        (wire_header(99, 6, 14).to_vec(), false, 6), // oversized receipt
        (wire_header(35, 6, 3).to_vec(), true, 6),   // truncated mailbox
        (message_frame(login::address(2), &[]), false, 6),
        (weak_key, false, 6),
        (truncated, true, 6),
        (too_large.to_vec(), false, 7),
    ] {
        let (mut stream, _) = raw_client(&relay, 1)?;
        stream.write_all(&data)?;
        if close_write {
            stream.shutdown(Shutdown::Write)?;
        }
        // For oversized input, the length alone is enough to reject the frame.
        let mut reply = [0; 6];
        stream.read_exact(&mut reply)?;
        assert_eq!(reply, wire_header(2, 6, response));
        assert_eq!(stream.read(&mut [0])?, 0);
    }

    // A different client can still forward a full-sized frame after all the failures.
    let (mut sender, _) = raw_client(&relay, 2)?;
    let (mut recipient, mailbox) = raw_client(&relay, 3)?;
    let message = message_frame(mailbox, &vec![0xa5; MAX_PAYLOAD_BYTES]);
    sender.write_all(&message)?;
    let mut response = [0; 6];
    sender.read_exact(&mut response)?;
    assert_eq!(response, wire_header(2, 6, 4));
    let mut received = vec![0; message.len()];
    recipient.read_exact(&mut received)?;
    assert_eq!(received, message);
    Ok(())
}

/// ### Deliver only the authenticated mailbox's backlog, ahead of new traffic
#[test]
fn reconnect_collects_in_order_and_keeps_unconfirmed_copies() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut sender, _) = raw_client(&relay, 1)?;
    let (mut recipient, mailbox) = raw_client(&relay, 2)?;
    recipient.shutdown(Shutdown::Write)?;
    // EOF follows removal, so the next submission cannot race the disconnect.
    assert_eq!(recipient.read(&mut [0])?, 0);

    let first = message_frame(mailbox, b"first");
    let other = message_frame(login::address(3), b"other mailbox");
    let second = message_frame(mailbox, b"second");
    let mut response = [0; 6];
    for frame in [&first, &other, &second] {
        sender.write_all(frame)?;
        sender.read_exact(&mut response)?;
        assert_eq!(response, wire_header(2, 6, 12));
    }

    let (mut owner, address) = raw_client(&relay, 2)?;
    assert_eq!(address, mailbox);
    // Submit before reading anything after registration.
    let live = message_frame(mailbox, b"live");
    sender.write_all(&live)?;
    sender.read_exact(&mut response)?;
    assert_eq!(response, wire_header(2, 6, 4));
    let (mut neighbour, _) = raw_client(&relay, 3)?;
    for (client, expected) in [(&mut owner, [first.as_slice(), &second, &live].concat()), (&mut neighbour, other)] {
        client.shutdown(Shutdown::Write)?;
        let mut received = Vec::new();
        client.read_to_end(&mut received)?;
        assert_eq!(received, expected);
    }

    // All three frames still need a receipt, including the one forwarded live.
    let (mut again, _) = raw_client(&relay, 2)?;
    again.shutdown(Shutdown::Write)?;
    let mut received = Vec::new();
    again.read_to_end(&mut received)?;
    assert_eq!(received, [first, second, live].concat());
    Ok(())
}

/// ### Reject overflow without disconnecting the sender and start empty on restart
#[cfg(feature = "sqlcipher")]
#[test]
fn full_mailbox_does_not_close_the_connection() -> Result<()> {
    let root = tempfile::tempdir()?;
    let bell = Profile::create(&root.path().join("bell"), "queue limit fixture")?;
    let watson = Profile::create(&root.path().join("watson"), "queue limit fixture")?;
    let mailbox = watson.mailbox_address();
    let relay = LocalRelay::start()?;
    let mut sender = RelayConnection::connect(relay.port(), &bell)?;

    // A failed Welcome must not consume any of Watson's 64 places.
    sender.submit(mailbox, PayloadKind::Welcome, &[1])?;
    assert!(matches!(sender.next_event(), Err(Error::RelayRecipientDisconnected)));
    for byte in 0..64 {
        sender.submit(mailbox, PayloadKind::Message, &[byte])?;
        assert_eq!(sender.next_event()?, RelayEvent::Queued);
    }
    sender.submit(mailbox, PayloadKind::Message, &[64])?;
    assert!(matches!(sender.next_event(), Err(Error::RelayQueueFull)));
    let mut recipient = RelayConnection::connect(relay.port(), &watson)?;
    for byte in 0..64 {
        assert_eq!(recipient.next_event()?, RelayEvent::Delivery { kind: PayloadKind::Message, bytes: vec![byte] });
    }
    // Even a live delivery needs a retry slot until the recipient confirms it.
    sender.submit(mailbox, PayloadKind::Message, &[65])?;
    assert!(matches!(sender.next_event(), Err(Error::RelayQueueFull)));
    let other = Profile::create(&root.path().join("other"), "queue limit fixture")?;
    let mut available = RelayConnection::connect(relay.port(), &other)?;
    deliver(&mut sender, &mut available, PayloadKind::Message, &[66])?;

    drop(relay);
    let restarted = LocalRelay::start()?;
    let mut sender = RelayConnection::connect(restarted.port(), &bell)?;
    sender.submit(mailbox, PayloadKind::Message, &[66])?;
    assert_eq!(sender.next_event()?, RelayEvent::Queued);
    Ok(())
}

/// ### Reject a delivery for another mailbox before passing it to the application
#[cfg(feature = "sqlcipher")]
#[test]
fn client_rejects_a_misdirected_frame() -> Result<()> {
    use std::net::{Ipv4Addr, TcpListener};

    let root = tempfile::tempdir()?;
    let profile = Profile::create(root.path(), "wrong destination fixture")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    // A stand-in relay deliberately returns a different destination after registration.
    let relay = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut socket, _) = listener.accept()?;
        socket.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
        socket.write_all(&wire_header(34, 6, 8))?;
        socket.write_all(&[42; 32])?;
        let mut proof = [0; 102];
        socket.read_exact(&mut proof)?;
        socket.write_all(&wire_header(2, 6, 1))?;
        socket.write_all(&message_frame(login::address(2), b"wrong mailbox"))
    });
    let mut client = RelayConnection::connect(port, &profile)?;
    assert!(matches!(client.next_event(), Err(Error::InvalidRelayFrame)));
    relay.join().unwrap()?;
    Ok(())
}

/// ### Close connected sockets when the relay stops
#[test]
fn stopping_the_relay_closes_client_connections() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut connection, _) = raw_client(&relay, 1)?;
    let (mut pending, _) = login::pending_client(&relay)?;
    drop(relay);
    assert_eq!(connection.read(&mut [0])?, 0);
    assert_eq!(pending.read(&mut [0])?, 0);
    Ok(())
}

/// ### Encode a fixture header independently of the relay parser
///
/// #### Arguments
///
/// * `length` - Number of bytes following the length field
/// * `version` - Wire protocol version
/// * `kind` - Wire frame kind byte
fn wire_header(length: u32, version: u8, kind: u8) -> [u8; 6] {
    let mut header = [0; 6];
    header[..4].copy_from_slice(&length.to_be_bytes());
    header[4] = version;
    header[5] = kind;
    header
}

/// ### Encode a message independently of the client library
///
/// #### Arguments
///
/// * `mailbox` - Public key of the intended recipient
/// * `bytes` - Test payload
fn message_frame(mailbox: [u8; 32], bytes: &[u8]) -> Vec<u8> {
    let mut frame = wire_header(34 + bytes.len() as u32, 6, 3).to_vec();
    frame.extend(mailbox);
    frame.extend_from_slice(bytes);
    frame
}
