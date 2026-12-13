//! Interrupt one frame at a time between the real terminal clients and the local relay.

use std::{
    thread,
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
};

use vayu::relay::{LocalRelay, MAX_PAYLOAD_BYTES};

use super::{
    TIMEOUT, Terminal, PASSPHRASE,
    resume::{reopen, saved_chat},
};

/// ### Read one complete frame so the test can decide whether to pass it on
///
/// #### Arguments
///
/// * `socket` - Connection to the client or relay
/// * `kind` - Expected frame type in the version 6 exchange
///
/// #### Errors
///
/// * [`io::Error`] if the socket closes early or the read times out
fn frame(socket: &mut TcpStream, kind: u8) -> io::Result<Vec<u8>> {
    let mut prefix = [0; 4];
    socket.read_exact(&mut prefix)?;
    let length = u32::from_be_bytes(prefix) as usize;
    assert!((2..=34 + MAX_PAYLOAD_BYTES).contains(&length));
    let mut bytes = vec![0; 4 + length];
    bytes[..4].copy_from_slice(&prefix);
    socket.read_exact(&mut bytes[4..])?;
    assert_eq!(&bytes[4..6], &[6, kind]);
    Ok(bytes)
}

/// ### Pass through the real challenge, proof and registration before cutting a connection
///
/// #### Arguments
///
/// * `listener` - Local test socket used by one terminal at a time
/// * `port` - Uninterrupted relay listening port
///
/// #### Errors
///
/// * [`io::Error`] if the connections or login exchange fail
fn login(listener: &TcpListener, port: u16) -> io::Result<(TcpStream, TcpStream)> {
    let (mut client, _) = listener.accept()?;
    let mut relay = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    for socket in [&client, &relay] {
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
    }
    client.write_all(&frame(&mut relay, 8)?)?;
    relay.write_all(&frame(&mut client, 9)?)?;
    client.write_all(&frame(&mut relay, 1)?)?;
    Ok((client, relay))
}

/// ### Lose a submission, a queue reply and a receipt during the same conversation
#[test]
fn interrupted_exchange_displays_once_and_confirms_only_after_receipt() -> vayu::Result<()> {
    let root = tempfile::tempdir()?;
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    drop(saved_chat(&bell_path, &watson_path)?);

    let relay = LocalRelay::start()?;
    let port = relay.port();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let via = listener.local_addr()?.port().to_string();
    let interruptions = thread::spawn(move || -> io::Result<()> {
        // Bell loses the connection before the relay sees the message.
        let original = {
            let (mut bell, _relay) = login(&listener, port)?;
            frame(&mut bell, 3)?
        };
        {
            // This time the relay queues the same bytes, but Bell misses its reply.
            let (mut bell, mut relay) = login(&listener, port)?;
            let retry = frame(&mut bell, 3)?;
            assert_eq!(retry, original);
            relay.write_all(&retry)?;
            frame(&mut relay, 12)?;
        }
        // Watson processes the message. Stop his receipt before it reaches the relay.
        let (mut watson, mut relay) = login(&listener, port)?;
        let delivery = frame(&mut relay, 3)?;
        assert_eq!(delivery, original);
        watson.write_all(&delivery)?;
        frame(&mut watson, 14)?;
        Ok(())
    });

    let (mut bell, _) = reopen(&bell_path, &via);
    bell.line("Did you get this?");
    let failed = bell.until("Relay connection lost.");
    assert!(failed.contains("Relay acceptance is unconfirmed."));
    bell.exit(false);

    // The retry is interrupted before the first command prompt.
    let mut bell = Terminal::client(&bell_path, &via);
    bell.hidden("Profile passphrase: ", PASSPHRASE);
    let missed = bell.until("Relay connection lost.");
    assert!(missed.contains("Retry interrupted."));
    bell.exit(false);
    for output in [failed, missed] {
        assert!(!output.contains("Relay accepted"));
        assert!(!output.contains("Relay queued"));
        assert!(!output.contains("Retried message"));
        assert!(!output.contains("confirmed receipt"));
    }

    let (mut watson, _) = reopen(&watson_path, &via);
    let first = watson.until("Relay connection lost.");
    assert_eq!(first.matches("Bell: Did you get this?").count(), 1);
    watson.exit(false);
    interruptions.join().unwrap()?;

    // Connect directly. A later message marks the end of the output to check.
    let direct = port.to_string();
    let (mut bell, startup) = reopen(&bell_path, &direct);
    assert!(startup.contains("Retried message #1. Awaiting receipt."));
    assert!(!startup.contains("confirmed receipt"));
    let (mut watson, _) = reopen(&watson_path, &direct);
    bell.until("Message #1: recipient confirmed receipt.");
    bell.line("Still there?");
    let second = watson.until("Bell: Still there?");
    assert!(!second.contains("Did you get this?"));
    assert!(!second.contains("Incoming payload rejected"));
    bell.until("Message #2: recipient confirmed receipt.");
    Ok(())
}
