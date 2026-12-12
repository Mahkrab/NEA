//! Exercises the relay on real loopback sockets.

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Shutdown, TcpStream},
    time::Duration,
};

#[cfg(feature = "sqlcipher")]
use vayu::profile::Profile;
use vayu::{
    Error, Result,
    relay::{LocalRelay, MAX_PAYLOAD_BYTES, PayloadKind, RelayConnection, RelayEvent},
};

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
    let mut bell_connection = RelayConnection::connect(relay.port())?;
    let mut watson_connection = RelayConnection::connect(relay.port())?;

    let welcome = bell.invite("Watson", &watson.key_package()?)?;
    let delivered = deliver(&mut bell_connection, &mut watson_connection, PayloadKind::Welcome, &welcome)?;
    watson.join("Bell", &delivered)?;

    let text = "Hello, Watson. Can you hear me?";
    let encrypted = bell.encrypt(text)?;
    let mut altered = encrypted.clone();
    *altered.last_mut().unwrap() ^= 1;
    let delivered = deliver(&mut bell_connection, &mut watson_connection, PayloadKind::Message, &altered)?;
    assert!(matches!(watson.receive(&delivered), Err(Error::OpenMls { .. })));
    let delivered = deliver(&mut bell_connection, &mut watson_connection, PayloadKind::Message, &encrypted)?;
    // Check the actual forwarded bytes before either recipient decrypts them.
    assert!(!delivered.windows(text.len()).any(|part| part == text.as_bytes()));
    assert_eq!(watson.receive(&delivered)?, text);

    let reply = "Loud and clear, Bell.";
    let encrypted = watson.encrypt(reply)?;
    let delivered = deliver(&mut watson_connection, &mut bell_connection, PayloadKind::Message, &encrypted)?;
    assert!(!delivered.windows(reply.len()).any(|part| part == reply.as_bytes()));
    assert_eq!(bell.receive(&delivered)?, reply);
    Ok(())
}

/// ### Check the size boundary and that a rejected submission leaves the connection usable
#[test]
fn limits_outgoing_payloads_and_forwards_the_maximum() -> Result<()> {
    let relay = LocalRelay::start()?;
    let mut sender = RelayConnection::connect(relay.port())?;
    let mut recipient = RelayConnection::connect(relay.port())?;
    let bytes = vec![0xa5; MAX_PAYLOAD_BYTES + 1];
    assert!(matches!(sender.submit(recipient.route(), PayloadKind::Message, &bytes), Err(Error::RelayFrameTooLarge)));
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
fn deliver(
    sender: &mut RelayConnection,
    recipient: &mut RelayConnection,
    kind: PayloadKind,
    bytes: &[u8],
) -> Result<Vec<u8>> {
    sender.submit(recipient.route(), kind, bytes)?;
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
    let empty_message = wire_header(10, 1, 3, 1);
    let future_version = wire_header(11, 2, 3, 1);
    let unknown_kind = wire_header(11, 1, 0xff, 1);
    let forged_acceptance = wire_header(10, 1, 4, 0);
    let truncated = wire_header(11, 1, 3, 1);
    let too_large = (11 + MAX_PAYLOAD_BYTES as u32).to_be_bytes();
    for (data, close_write, response) in [
        (empty_message.as_slice(), false, 6),
        (&future_version, false, 6),
        (&unknown_kind, false, 6),
        (&forged_acceptance, false, 6),
        (&truncated, true, 6),
        (&too_large, false, 7),
    ] {
        let (mut stream, _) = raw_client(&relay)?;
        stream.write_all(data)?;
        if close_write {
            stream.shutdown(Shutdown::Write)?;
        }
        // For oversized input, the length alone is enough to reject the frame.
        let mut reply = [0; 14];
        stream.read_exact(&mut reply)?;
        assert_eq!(reply, wire_header(10, 1, response, 0));
        assert_eq!(stream.read(&mut [0])?, 0);
    }

    let mut sender = RelayConnection::connect(relay.port())?;
    let mut recipient = RelayConnection::connect(relay.port())?;
    let _ = deliver(&mut sender, &mut recipient, PayloadKind::Message, b"still online")?;
    Ok(())
}

/// ### Report a stale route after a recipient disconnects
#[test]
fn reports_a_disconnected_recipient_and_keeps_the_sender_connected() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut sender, _) = raw_client(&relay)?;
    let (mut recipient, closed_route) = raw_client(&relay)?;
    recipient.shutdown(Shutdown::Write)?;
    // EOF follows relay route removal, so there is no race with the disconnect.
    assert_eq!(recipient.read(&mut [0])?, 0);
    let (mut replacement, live_route) = raw_client(&relay)?;
    assert_ne!(live_route, closed_route);

    let mut submission = [0; 15];
    submission[..14].copy_from_slice(&wire_header(11, 1, 3, closed_route));
    submission[14] = 0x42;
    sender.write_all(&submission)?;
    let mut response = [0; 14];
    sender.read_exact(&mut response)?;
    assert_eq!(response, wire_header(10, 1, 5, 0));

    submission[..14].copy_from_slice(&wire_header(11, 1, 3, live_route));
    sender.write_all(&submission)?;
    sender.read_exact(&mut response)?;
    assert_eq!(response, wire_header(10, 1, 4, 0));
    let mut delivery = [0; 15];
    replacement.read_exact(&mut delivery)?;
    assert_eq!(delivery, submission);
    Ok(())
}

/// ### Close connected sockets when the relay stops
#[test]
fn stopping_the_relay_closes_client_connections() -> Result<()> {
    let relay = LocalRelay::start()?;
    let mut connection = RelayConnection::connect(relay.port())?;
    drop(relay);
    assert!(matches!(connection.next_event(), Err(Error::RelayIo(error))
        if error.kind() == std::io::ErrorKind::UnexpectedEof));
    Ok(())
}

/// ### Open a raw socket and read the relay's connection registration
///
/// #### Arguments
///
/// * `relay` - Running relay to connect to
fn raw_client(relay: &LocalRelay) -> Result<(TcpStream, u64)> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, relay.port()))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut registration = [0; 14];
    stream.read_exact(&mut registration)?;
    let (prefix, route) = registration.split_at(6);
    assert_eq!(prefix, [0, 0, 0, 10, 1, 1]);
    let route = u64::from_be_bytes(route.try_into().unwrap());
    assert_ne!(route, 0);
    Ok((stream, route))
}

/// ### Encode a fixture header independently of the relay parser
///
/// #### Arguments
///
/// * `length` - Number of bytes following the length field
/// * `version` - Wire protocol version
/// * `kind` - Wire frame kind byte
/// * `route` - Route encoded in the header
fn wire_header(length: u32, version: u8, kind: u8, route: u64) -> [u8; 14] {
    let mut header = [0; 14];
    header[..4].copy_from_slice(&length.to_be_bytes());
    header[4] = version;
    header[5] = kind;
    header[6..].copy_from_slice(&route.to_be_bytes());
    header
}
