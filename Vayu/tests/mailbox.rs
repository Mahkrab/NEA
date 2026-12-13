//! Checks mailbox identity and trust through public profiles and invitations.

#![cfg(feature = "sqlcipher")]

use std::fs;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use vayu::{
    Error, Result,
    invitation::Invitation,
    profile::{Profile, ContactStatus},
    relay::{LocalRelay, RelayConnection},
};

/// ### Passphrase for temporary test profiles
const PASSPHRASE: &str = "mailbox fixture";

/// ### Keep the same address across new packages, relay connections and profile unlocks
#[test]
fn address_survives_reconnection_and_reopening() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("watson");
    let mut watson = Profile::create(&path, PASSPHRASE)?;
    let address = watson.mailbox_address();
    assert_ne!(address.as_bytes().as_slice(), watson.contact_key()?);
    let relay = LocalRelay::start()?;
    let connection = RelayConnection::connect(relay.port(), &watson)?;
    let first = Invitation::parse(&Invitation::share(&mut watson, connection.route())?)?;
    assert!(first.mailbox_address() == address);
    drop(connection);
    drop(watson);

    let mut watson = Profile::open(&path, PASSPHRASE)?;
    let connection = RelayConnection::connect(relay.port(), &watson)?;
    let second = Invitation::parse(&Invitation::share(&mut watson, connection.route())?)?;
    assert_ne!(first.route(), second.route());
    assert_ne!(first.key_package(), second.key_package());
    assert!(second.mailbox_address() == address);
    assert!(watson.mailbox_address() == address);
    Ok(())
}

/// ### Save a mailbox only with a verified identity and keep warnings across restarts
#[test]
fn mailbox_follows_the_verified_contact() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("bell");
    let mut bell = Profile::create(&path, PASSPHRASE)?;
    let mut watson = Profile::create(&directory.path().join("watson"), PASSPHRASE)?;
    let mut other = Profile::create(&directory.path().join("other"), PASSPHRASE)?;
    let relay = LocalRelay::start()?;
    let connection = RelayConnection::connect(relay.port(), &watson)?;
    let invitation = Invitation::parse(&Invitation::share(&mut watson, connection.route())?)?;
    let other_connection = RelayConnection::connect(relay.port(), &other)?;
    let replacement = Invitation::parse(&Invitation::share(&mut other, other_connection.route())?)?;
    assert!(bell.mailbox_address() != watson.mailbox_address());
    assert_eq!(bell.check_invitation("Watson", &invitation)?, ContactStatus::Unverified);
    assert!(matches!(bell.contact_mailbox("Watson"), Err(Error::ContactUnverified)));
    bell.verify_invitation("Watson", &invitation)?;
    drop(bell);

    let bytes = fs::read(path.join("profile.db"))?;
    assert!(!bytes.windows(32).any(|part| part == watson.mailbox_address().as_bytes()));
    let mut bell = Profile::open(&path, PASSPHRASE)?;
    assert!(bell.contact_mailbox("Watson")? == Some(watson.mailbox_address()));
    assert_eq!(bell.check_invitation("Watson", &replacement)?, ContactStatus::KeyChanged);
    drop(bell);

    let mut bell = Profile::open(&path, PASSPHRASE)?;
    assert!(matches!(bell.contact_mailbox("Watson"), Err(Error::ContactKeyChanged)));
    bell.verify_contact("Watson", invitation.public_key())?;
    assert!(bell.contact_mailbox("Watson")? == Some(watson.mailbox_address()));
    bell.verify_invitation("Watson", &replacement)?;
    assert!(bell.contact_mailbox("Watson")? == Some(other.mailbox_address()));
    // A bare replacement signing key carries no authority for the previous mailbox.
    bell.verify_contact("Watson", invitation.public_key())?;
    assert!(bell.contact_mailbox("Watson")?.is_none());
    assert_eq!(bell.check_invitation("Watson", &invitation)?, ContactStatus::Verified);
    assert!(bell.contact_mailbox("Watson")? == Some(watson.mailbox_address()));
    Ok(())
}

/// ### Reject an otherwise valid invitation with a substituted mailbox
#[test]
fn changing_only_the_address_breaks_the_package_signature() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut watson = Profile::create(directory.path(), PASSPHRASE)?;
    let relay = LocalRelay::start()?;
    let connection = RelayConnection::connect(relay.port(), &watson)?;
    let token = Invitation::share(&mut watson, connection.route())?;
    let mut bytes = URL_SAFE_NO_PAD.decode(token.strip_prefix("vayu1:").unwrap()).unwrap();
    let address = watson.mailbox_address();
    let offset = bytes.windows(32).position(|part| part == address.as_bytes()).unwrap();
    bytes[offset] ^= 1;
    let altered = format!("vayu1:{}", URL_SAFE_NO_PAD.encode(bytes));
    assert!(matches!(Invitation::parse(&altered), Err(Error::OpenMls { .. })));
    Ok(())
}

/// ### Reject a second session while keeping the owner connected
#[test]
fn duplicate_login_keeps_the_original_connection() -> Result<()> {
    use vayu::relay::{PayloadKind, RelayEvent};

    let directory = tempfile::tempdir()?;
    let profile = Profile::create(directory.path(), PASSPHRASE)?;
    let relay = LocalRelay::start()?;
    let mut owner = RelayConnection::connect(relay.port(), &profile)?;
    for _ in 0..2 {
        assert!(matches!(RelayConnection::connect(relay.port(), &profile), Err(Error::MailboxInUse)));
    }
    owner.submit(owner.route(), PayloadKind::Message, b"still here")?;
    assert_eq!(owner.next_event()?, RelayEvent::Delivery { kind: PayloadKind::Message, bytes: b"still here".to_vec() });
    assert_eq!(owner.next_event()?, RelayEvent::Accepted);

    drop(relay);
    let restarted = LocalRelay::start()?;
    let _ = RelayConnection::connect(restarted.port(), &profile)?;
    Ok(())
}
