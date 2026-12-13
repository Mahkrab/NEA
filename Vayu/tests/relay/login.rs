//! Exercise the relay protocol independently of the Vayu client's encoder.

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Shutdown, TcpStream},
    time::Duration,
};

use ed25519_dalek::{Signer, SigningKey};
use vayu::{Result, relay::LocalRelay};

use super::{wire_header, message_frame};

/// ### Open a connection without answering the challenge
///
/// #### Arguments
///
/// * `relay` - Local relay under test
///
/// #### Errors
///
/// * [`vayu::Error::Io`] if the connection or challenge read fails
pub(super) fn pending_client(relay: &LocalRelay) -> Result<(TcpStream, [u8; 32])> {
    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, relay.port()))?;
    socket.set_read_timeout(Some(Duration::from_secs(10)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut header = [0; 6];
    socket.read_exact(&mut header)?;
    assert_eq!(header, wire_header(34, 6, 8));
    let mut challenge = [0; 32];
    socket.read_exact(&mut challenge)?;
    Ok((socket, challenge))
}

/// ### Sign a login using a deterministic test key
///
/// #### Arguments
///
/// * `seed` - Repeated byte identifying a test mailbox
/// * `challenge` - Bytes issued for the connection being tested
pub(super) fn proof(seed: u8, challenge: &[u8; 32]) -> Vec<u8> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let address = key.verifying_key().to_bytes();
    let message = [b"Vayu mailbox login v1\0".as_slice(), &address, challenge].concat();
    let mut frame = wire_header(98, 6, 9).to_vec();
    frame.extend(address);
    frame.extend(key.sign(&message).to_bytes());
    frame
}

/// ### Derive the address of a deterministic test mailbox
///
/// #### Arguments
///
/// * `seed` - Repeated byte used to construct the test key
pub(super) fn address(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32]).verifying_key().to_bytes()
}

/// ### Register a fixture mailbox and return its public address
///
/// #### Arguments
///
/// * `relay` - Running relay
/// * `seed` - Test mailbox to connect
///
/// #### Errors
///
/// * [`vayu::Error::Io`] if the socket exchange fails
pub(super) fn raw_client(relay: &LocalRelay, seed: u8) -> Result<(TcpStream, [u8; 32])> {
    let (mut socket, challenge) = pending_client(relay)?;
    socket.write_all(&proof(seed, &challenge))?;
    let mut registration = [0; 6];
    socket.read_exact(&mut registration)?;
    assert_eq!(registration, wire_header(2, 6, 1));
    Ok((socket, address(seed)))
}

/// ### Check that a rejected socket cannot try a second proof
///
/// #### Arguments
///
/// * `socket` - Client awaiting the login result
///
/// #### Errors
///
/// * [`vayu::Error::Io`] if reading the rejection or close fails
fn rejected(mut socket: TcpStream) -> Result<()> {
    let mut response = [0; 6];
    socket.read_exact(&mut response)?;
    assert_eq!(response, wire_header(2, 6, 10));
    assert_eq!(socket.read(&mut [0])?, 0);
    Ok(())
}

/// ### Refuse an old proof even after its owner has disconnected
#[test]
fn proof_is_bound_to_one_connection() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut owner, challenge) = pending_client(&relay)?;
    let captured = proof(1, &challenge);
    owner.write_all(&captured)?;
    let mut registration = [0; 6];
    owner.read_exact(&mut registration)?;
    assert_eq!(registration[5], 1);
    owner.shutdown(Shutdown::Write)?;
    assert_eq!(owner.read(&mut [0])?, 0);

    // A fresh relay has no record of the previous login. The challenge still has to change.
    let restarted = LocalRelay::start()?;
    for target in [&relay, &restarted] {
        let (mut replay, fresh) = pending_client(target)?;
        assert_ne!(challenge, fresh);
        replay.write_all(&captured)?;
        rejected(replay)?;
        let _ = raw_client(target, 1)?;
    }
    Ok(())
}

/// ### Refuse another key's signature and malformed proofs without reserving the address
#[test]
fn rejects_false_claims() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut impostor, challenge) = pending_client(&relay)?;
    let mut forged = proof(2, &challenge);
    forged[6..38].copy_from_slice(&address(1));
    impostor.write_all(&forged)?;
    rejected(impostor)?;

    for header in [wire_header(97, 6, 9), wire_header(99, 6, 9), wire_header(98, 5, 9)] {
        let (mut malformed, _) = pending_client(&relay)?;
        malformed.write_all(&header)?;
        rejected(malformed)?;
    }
    let _ = raw_client(&relay, 1)?;
    Ok(())
}

/// ### Keep a pending socket out of forwarding in both directions
#[test]
fn pending_client_cannot_send_or_receive() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut pending, _) = pending_client(&relay)?;
    let (mut owner, mailbox) = raw_client(&relay, 1)?;
    owner.write_all(&message_frame(address(2), &[42]))?;
    let mut response = [0; 6];
    owner.read_exact(&mut response)?;
    assert_eq!(response, wire_header(2, 6, 12));

    pending.write_all(&message_frame(mailbox, &[42]))?;
    rejected(pending)?;
    Ok(())
}

/// ### Expire an unfinished proof even when a peer sends part of the header
#[test]
fn incomplete_login_expires() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut pending, _) = pending_client(&relay)?;
    pending.write_all(&[0])?;
    assert_eq!(pending.read(&mut [0])?, 0);
    Ok(())
}

/// ### Refuse a relay that confirms registration before asking for a proof
#[cfg(feature = "sqlcipher")]
#[test]
fn client_requires_a_challenge() -> Result<()> {
    use std::net::TcpListener;
    use vayu::{Error, profile::Profile, relay::RelayConnection};

    let root = tempfile::tempdir()?;
    let profile = Profile::create(root.path(), "login fixture")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let relay = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(&wire_header(2, 6, 1)).unwrap();
    });
    assert!(matches!(RelayConnection::connect(port, &profile), Err(Error::InvalidRelayFrame)));
    relay.join().unwrap();
    Ok(())
}
