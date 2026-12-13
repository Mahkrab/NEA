//! Check the receipt protocol independently of the client encoder.

use std::{
    io::{Read, Write},
    net::{Shutdown, TcpStream},
};

use sha2::{Digest, Sha256};
use ed25519_dalek::{Signer, SigningKey};
use vayu::{Result, relay::LocalRelay};

use super::{login, raw_client, wire_header, message_frame};

/// ### Open a test mailbox and keep its challenge for signing receipts
///
/// #### Arguments
///
/// * `relay` - Running relay with messages for mailbox two
/// * `expected` - Complete frames that should follow registration
///
/// #### Errors
///
/// * [`vayu::Error::Io`] if the login or delivery cannot be read
fn collect(relay: &LocalRelay, expected: &[u8]) -> Result<(TcpStream, [u8; 32])> {
    let (mut stream, challenge) = login::pending_client(relay)?;
    stream.write_all(&login::proof(2, &challenge))?;
    let mut bytes = vec![0; 6 + expected.len()];
    stream.read_exact(&mut bytes)?;
    assert_eq!(&bytes[..6], wire_header(2, 6, 1));
    assert_eq!(&bytes[6..], expected);
    Ok((stream, challenge))
}

/// ### Build a signed receipt for a test connection
///
/// #### Arguments
///
/// * `seed` - Test mailbox signing key seed
/// * `challenge` - Challenge issued on the socket being tested
/// * `payload` - Original message bytes without the frame header
fn receipt(seed: u8, challenge: &[u8; 32], payload: &[u8]) -> Vec<u8> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let id = Sha256::digest(payload);
    let signed = [b"Vayu mailbox receipt v1\0".as_slice(), &login::address(seed), challenge, &id].concat();
    let mut frame = wire_header(98, 6, 14).to_vec();
    frame.extend(id);
    frame.extend(key.sign(&signed).to_bytes());
    frame
}

/// ### Wait for route removal and check no unexpected frame followed the receipt
///
/// #### Arguments
///
/// * `stream` - Client that finished writing receipts
/// * `expected` - All remaining frames expected before the connection closes
///
/// #### Errors
///
/// * [`vayu::Error::Io`] if shutdown or reading to EOF fails
fn finish(mut stream: TcpStream, expected: &[u8]) -> Result<()> {
    stream.shutdown(Shutdown::Write)?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes)?;
    assert_eq!(bytes, expected);
    Ok(())
}

/// ### Keep both messages through a false claim, an altered ID and a replayed signature
#[test]
fn only_current_owner_can_confirm_one_message() -> Result<()> {
    let relay = LocalRelay::start()?;
    let (mut sender, _) = raw_client(&relay, 1)?;
    let first = message_frame(login::address(2), b"first");
    let second = message_frame(login::address(2), b"second");
    let both = [first.as_slice(), &second].concat();
    sender.write_all(&both)?;
    let mut replies = [0; 12];
    sender.read_exact(&mut replies)?;
    assert_eq!(replies, [wire_header(2, 6, 12); 2].concat().as_slice());

    // A different owner can sign the same identifier for their own mailbox only.
    let (mut other, challenge) = login::pending_client(&relay)?;
    other.write_all(&login::proof(3, &challenge))?;
    other.write_all(&receipt(3, &challenge, b"first"))?;
    finish(other, &wire_header(2, 6, 1))?;

    let invalid = wire_header(2, 6, 6);
    let (mut owner, challenge) = collect(&relay, &both)?;
    let old = receipt(2, &challenge, b"first");
    let mut changed = old.clone();
    changed[6..38].copy_from_slice(&Sha256::digest(b"second"));
    owner.write_all(&changed)?;
    finish(owner, &invalid)?;

    let (mut owner, fresh) = collect(&relay, &both)?;
    assert_ne!(challenge, fresh);
    owner.write_all(&old)?;
    finish(owner, &invalid)?;

    let (mut owner, challenge) = collect(&relay, &both)?;
    let confirmed = receipt(2, &challenge, b"first");
    owner.write_all(&confirmed)?;
    owner.write_all(&confirmed)?;
    finish(owner, &[])?;

    let (owner, _) = collect(&relay, &second)?;
    finish(owner, &[])?;

    // The sender should see exactly one confirmation across all those attempts.
    let mut expected = wire_header(162, 6, 15).to_vec();
    expected.extend(login::address(2));
    expected.extend(challenge);
    expected.extend_from_slice(&confirmed[6..]);
    finish(sender, &expected)
}
