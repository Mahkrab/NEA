//! Exercise the relay protocol independently of the Vayu client's encoder.

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Shutdown, TcpStream},
    time::Duration,
};

use ed25519_dalek::{Signer, SigningKey};
use vayu::{Result, relay::LocalRelay};

use super::wire_header;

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
    let mut header = [0; 14];
    socket.read_exact(&mut header)?;
    assert_eq!(header, wire_header(42, 2, 8, 0));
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
fn proof(seed: u8, challenge: &[u8; 32]) -> Vec<u8> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let address = key.verifying_key().to_bytes();
    let message = [b"Vayu mailbox login v1\0".as_slice(), &address, challenge].concat();
    let mut frame = wire_header(106, 2, 9, 0).to_vec();
    frame.extend(address);
    frame.extend(key.sign(&message).to_bytes());
    frame
}

/// ### Register a fixture mailbox and read its temporary route
///
/// #### Arguments
///
/// * `relay` - Running relay
/// * `seed` - Test mailbox to connect
///
/// #### Errors
///
/// * [`vayu::Error::Io`] if the socket exchange fails
pub(super) fn raw_client(relay: &LocalRelay, seed: u8) -> Result<(TcpStream, u64)> {
    let (mut socket, challenge) = pending_client(relay)?;
    socket.write_all(&proof(seed, &challenge))?;
    let mut registration = [0; 14];
    socket.read_exact(&mut registration)?;
    let route = u64::from_be_bytes(registration[6..].try_into().unwrap());
    assert_ne!(route, 0);
    assert_eq!(registration, wire_header(10, 2, 1, route));
    Ok((socket, route))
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
    let mut response = [0; 14];
    socket.read_exact(&mut response)?;
    assert_eq!(response, wire_header(10, 2, 10, 0));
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
    let mut registration = [0; 14];
    owner.read_exact(&mut registration)?;
    assert_eq!(registration[5], 1);
    owner.shutdown(Shutdown::Write)?;
    assert_eq!(owner.read(&mut [0])?, 0);

    let (mut replay, fresh) = pending_client(&relay)?;
    assert_ne!(challenge, fresh);
    replay.write_all(&captured)?;
    rejected(replay)?;
    let _ = raw_client(&relay, 1)?;
    Ok(())
}

/// ### Refuse another key's signature and malformed proofs without reserving the address
#[test]
fn rejects_false_claims() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut impostor, challenge) = pending_client(&relay)?;
    let mut forged = proof(2, &challenge);
    forged[14..46].copy_from_slice(SigningKey::from_bytes(&[1; 32]).verifying_key().as_bytes());
    impostor.write_all(&forged)?;
    rejected(impostor)?;

    for header in [wire_header(105, 2, 9, 0), wire_header(106, 2, 9, 1), wire_header(106, 1, 9, 0)] {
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
    let (mut owner, route) = raw_client(&relay, 1)?;
    // The first accepted socket has the first reserved route on a fresh relay.
    let mut message = wire_header(11, 2, 3, 1).to_vec();
    message.push(42);
    owner.write_all(&message)?;
    let mut response = [0; 14];
    owner.read_exact(&mut response)?;
    assert_eq!(response, wire_header(10, 2, 5, 0));

    message[..14].copy_from_slice(&wire_header(11, 2, 3, route));
    pending.write_all(&message)?;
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

/// ### Refuse a relay that assigns a route before asking for a proof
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
        socket.write_all(&wire_header(10, 2, 1, 1)).unwrap();
    });
    assert!(matches!(RelayConnection::connect(port, &profile), Err(Error::InvalidRelayFrame)));
    relay.join().unwrap();
    Ok(())
}
