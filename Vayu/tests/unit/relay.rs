//! Follow one protected conversation through failed mailbox claims and a reconnect.

use std::io::Read;

use crate::invitation::Invitation;
use super::*;

/// ### Read the challenge on a new test socket
///
/// Keeping the first exchange visible lets the test reuse an accepted proof
/// without exposing the profile's signing key or changing the client API.
///
/// #### Arguments
///
/// * `relay` - Loopback relay shared by the temporary profiles
///
/// #### Errors
///
/// * [`Error::Io`] if the test socket cannot be opened or configured
/// * Frame errors if the relay fails to issue a complete challenge
fn challenge(relay: &LocalRelay) -> Result<(TcpStream, [u8; 32])> {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, relay.port()))?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let request = frame::read(&stream)?;
    assert!(matches!(request.kind, Kind::Challenge));
    Ok((stream, request.bytes.try_into().unwrap()))
}

/// ### Check that a refused login leaves no usable connection
///
/// #### Arguments
///
/// * `stream` - Test socket awaiting a proof
/// * `proof` - Address and signature to submit
///
/// #### Errors
///
/// * Frame or socket errors if the relay fails to reply and close
fn expect_rejection(mut stream: TcpStream, proof: &[u8]) -> Result<()> {
    frame::write(&stream, Kind::Proof, proof)?;
    // An occupied mailbox must not hide the fact that the signature was invalid.
    assert!(matches!(frame::read(&stream)?.kind, Kind::Rejected));
    assert_eq!(stream.read(&mut [0])?, 0);
    Ok(())
}

/// ### Check a different profile cannot claim the advertised address
///
/// #### Arguments
///
/// * `relay` - Relay holding the current mailbox registrations
/// * `mailbox` - Public address taken from the verified invitation
/// * `third` - Independent profile with its own mailbox key
///
/// #### Errors
///
/// * [`Error::Database`] or [`Error::MailboxKeyUnavailable`] if signing fails
/// * Frame or socket errors if the login exchange fails
fn check_wrong_owner(relay: &LocalRelay, mailbox: MailboxAddress, third: &Profile) -> Result<()> {
    let (claim, fresh) = challenge(relay)?;
    let wrong_signature = third.sign_login(&fresh)?;
    expect_rejection(claim, &[mailbox.as_bytes().as_slice(), &wrong_signature].concat())
}

/// ### Keep the original chat usable after a false claim and a repeated login proof
#[test]
fn mailbox_owner_reconnects_after_rejected_claims() -> Result<()> {
    let root = tempfile::tempdir()?;
    let passphrase = "temporary mailbox fixture";
    let watson_path = root.path().join("watson");
    let mut bell = Profile::create(&root.path().join("bell"), passphrase)?;
    let mut watson = Profile::create(&watson_path, passphrase)?;
    let third = Profile::create(&root.path().join("third"), passphrase)?;
    let invitation = Invitation::parse(&Invitation::share(&mut watson)?)?;
    bell.verify_invitation("Watson", &invitation)?;
    watson.verify_invitation("Bell", &Invitation::parse(&Invitation::share(&mut bell)?)?)?;
    let mailbox = bell.contact_mailbox("Watson")?.unwrap();

    let relay = LocalRelay::start()?;
    let mut sender = RelayConnection::connect(relay.port(), &bell)?;
    let (mut owner, original) = challenge(&relay)?;
    let signature = watson.sign_login(&original)?;
    let accepted_proof = [mailbox.as_bytes().as_slice(), &signature].concat();
    frame::write(&owner, Kind::Proof, &accepted_proof)?;
    assert!(matches!(frame::read(&owner)?.kind, Kind::Registered));

    // The third profile knows Watson's public address but holds a different key.
    check_wrong_owner(&relay, mailbox, &third)?;

    // A failed claim must not evict the original owner.
    let welcome = bell.invite("Watson", invitation.key_package())?;
    sender.submit(mailbox, PayloadKind::Welcome, &welcome)?;
    assert_eq!(sender.next_event()?, RelayEvent::Accepted);
    let delivery = frame::read(&owner)?;
    assert!(matches!(delivery.kind, Kind::Payload(PayloadKind::Welcome, to) if to == mailbox));
    watson.join("Bell", &delivery.bytes)?;

    // Wait for the relay to remove the live connection before trying the old proof.
    owner.shutdown(Shutdown::Write)?;
    assert_eq!(owner.read(&mut [0])?, 0);
    drop(watson);
    let offline = bell.encrypt_for("Watson", "While offline")?;
    sender.submit(mailbox, PayloadKind::Message, &offline)?;
    assert_eq!(sender.next_event()?, RelayEvent::Queued);

    check_wrong_owner(&relay, mailbox, &third)?;
    // Check that the very same profile can log in under its own address.
    let mut third_connection = RelayConnection::connect(relay.port(), &third)?;
    let (replay, fresh) = challenge(&relay)?;
    assert_ne!(fresh, original);
    expect_rejection(replay, &accepted_proof)?;

    // Keep Bell connected and use his original saved address for the reopened profile.
    let mut watson = Profile::open(&watson_path, passphrase)?;
    let mut recipient = RelayConnection::connect(relay.port(), &watson)?;
    let message = bell.encrypt_for("Watson", "Back online?")?;
    sender.submit(mailbox, PayloadKind::Message, &message)?;
    assert_eq!(sender.next_event()?, RelayEvent::Accepted);
    for (expected, text) in [(offline, "While offline"), (message, "Back online?")] {
        let RelayEvent::Delivery { kind: PayloadKind::Message, bytes } = recipient.next_event()? else {
            panic!("expected the message to Watson");
        };
        assert_eq!(bytes, expected);
        assert_eq!(watson.receive(&bytes)?, text);
    }

    let reply = watson.encrypt_for("Bell", "Yes, Bell.")?;
    recipient.submit(watson.contact_mailbox("Bell")?.unwrap(), PayloadKind::Message, &reply)?;
    assert_eq!(recipient.next_event()?, RelayEvent::Accepted);
    let RelayEvent::Delivery { kind: PayloadKind::Message, bytes } = sender.next_event()? else {
        panic!("expected the reply to Bell");
    };
    assert_eq!(bell.receive(&bytes)?, "Yes, Bell.");

    // All deliveries have finished. Closing the write half lets us check for
    // stray bytes up to EOF without guessing how long a quiet socket should wait.
    third_connection.stream.shutdown(Shutdown::Write)?;
    assert_eq!(third_connection.stream.read(&mut [0])?, 0);
    Ok(())
}
