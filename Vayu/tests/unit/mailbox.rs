//! Checks encrypted profile upgrades and failure paths that need access to the database.

use crate::{
    invitation::Invitation,
    relay::{LocalRelay, RelayConnection},
};

use super::*;

/// ### Passphrase for temporary databases
const PASSPHRASE: &str = "upgrade fixture";

/// ### Return a test profile to the schema that predates mailboxes
///
/// #### Arguments
///
/// * `profile` - Temporary profile with its identity and optional conversation in place
///
/// #### Errors
///
/// * [`Error::Database`] if restoring the old schema fails
fn original_schema(profile: Profile) -> Result<()> {
    profile.connection.execute_batch(
        "DROP TABLE mailbox;
         ALTER TABLE contacts DROP COLUMN mailbox;
         PRAGMA user_version = 1;",
    )?;
    Ok(())
}

/// ### Upgrade without changing the identity, verified contact or active conversation
#[test]
fn upgrade_preserves_a_saved_conversation() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("bell");
    let mut bell = Profile::create(&path, PASSPHRASE)?;
    let mut watson = Profile::create(&root.path().join("watson"), PASSPHRASE)?;
    let key = bell.contact_key()?;
    let identifier = bell.identifier()?;
    bell.verify_contact("Watson", &watson.contact_key()?)?;
    watson.verify_contact("Bell", &key)?;
    let welcome = bell.invite("Watson", &watson.key_package()?)?;
    watson.join("Bell", &welcome)?;
    original_schema(bell)?;

    let mut bell = Profile::open(&path, PASSPHRASE)?;
    let address = bell.mailbox_address();
    assert_eq!(bell.contact_key()?, key);
    assert_eq!(bell.identifier()?, identifier);
    assert_eq!(bell.verified_contact_key("Watson")?, watson.contact_key()?);
    assert!(bell.contact_mailbox("Watson")?.is_none());
    assert_eq!(watson.receive(&bell.encrypt("After upgrade")?)?, "After upgrade");
    drop(bell);
    assert!(Profile::open(&path, PASSPHRASE)?.mailbox_address() == address);
    Ok(())
}

/// ### Roll back the mailbox table if adding the contact column fails
#[test]
fn failed_upgrade_leaves_version_one_intact() -> Result<()> {
    let root = tempfile::tempdir()?;
    let profile = Profile::create(root.path(), PASSPHRASE)?;
    let key = profile.contact_key()?;
    original_schema(profile)?;
    let db = store::connect(&root.path().join(DATABASE_NAME), PASSPHRASE)?;
    db.execute_batch("ALTER TABLE contacts ADD COLUMN mailbox TEXT;")?;
    assert!(matches!(Profile::open(root.path(), PASSPHRASE), Err(Error::Database(_))));
    assert!(store::needs_mailbox_upgrade(&db)?);
    assert!(!db.table_exists(None, "mailbox")?);
    db.execute_batch("ALTER TABLE contacts DROP COLUMN mailbox;")?;
    assert_eq!(Profile::open(root.path(), PASSPHRASE)?.contact_key()?, key);
    Ok(())
}

/// ### Refuse to replace missing or damaged mailbox material on reopen
#[test]
fn damaged_mailbox_fails_closed() -> Result<()> {
    let root = tempfile::tempdir()?;
    let profile = Profile::create(root.path(), PASSPHRASE)?;
    let relay = LocalRelay::start()?;
    for sql in ["UPDATE mailbox SET key_pair = zeroblob(64)", "DELETE FROM mailbox"] {
        profile.connection.execute_batch(sql)?;
        assert!(matches!(RelayConnection::connect(relay.port(), &profile), Err(Error::MailboxKeyUnavailable)));
        let file = root.path().join(DATABASE_NAME);
        let before = fs::read(&file)?;
        assert!(matches!(Profile::open(root.path(), PASSPHRASE), Err(Error::MailboxKeyUnavailable)));
        assert_eq!(fs::read(file)?, before);
    }
    Ok(())
}

/// ### Reject a second signed address for the same verified identity
#[test]
fn conflicting_mailbox_does_not_overwrite_the_pin() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut bell = Profile::create(&root.path().join("bell"), PASSPHRASE)?;
    let mut watson = Profile::create(&root.path().join("watson"), PASSPHRASE)?;
    let relay = LocalRelay::start()?;
    let connection = RelayConnection::connect(relay.port(), &watson)?;
    let first = Invitation::parse(&Invitation::share(&mut watson, connection.route())?)?;
    bell.verify_invitation("Watson", &first)?;
    // Simulate two copies of the same identity advertising different mailbox keys.
    watson.mailbox = bell.mailbox_address();
    let second = Invitation::parse(&Invitation::share(&mut watson, connection.route())?)?;
    assert!(matches!(bell.check_invitation("Watson", &second), Err(Error::MailboxChanged)));
    assert!(matches!(bell.verify_invitation("Watson", &second), Err(Error::MailboxChanged)));
    assert!(matches!(bell.invite("Watson", second.key_package()), Err(Error::MailboxChanged)));
    assert!(bell.contact_mailbox("Watson")? == Some(first.mailbox_address()));
    assert!(bell.conversation_contact()?.is_none());
    Ok(())
}

/// ### Keep the original contact and conversation if the replacement address cannot be saved
#[test]
fn failed_mailbox_write_rolls_back_identity_replacement() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut bell = Profile::create(&root.path().join("bell"), PASSPHRASE)?;
    let mut watson = Profile::create(&root.path().join("watson"), PASSPHRASE)?;
    let mut other = Profile::create(&root.path().join("other"), PASSPHRASE)?;
    let relay = LocalRelay::start()?;
    let connection = RelayConnection::connect(relay.port(), &watson)?;
    let original = Invitation::parse(&Invitation::share(&mut watson, connection.route())?)?;
    let other_connection = RelayConnection::connect(relay.port(), &other)?;
    let replacement = Invitation::parse(&Invitation::share(&mut other, other_connection.route())?)?;
    bell.verify_invitation("Watson", &original)?;
    watson.verify_contact("Bell", &bell.contact_key()?)?;
    watson.join("Bell", &bell.invite("Watson", original.key_package())?)?;
    bell.connection.execute_batch(
        "CREATE TEMP TRIGGER reject_mailbox BEFORE UPDATE OF mailbox ON contacts
         WHEN NEW.mailbox IS NOT NULL
         BEGIN SELECT RAISE(ABORT, 'test storage failure'); END;",
    )?;
    assert!(matches!(bell.verify_invitation("Watson", &replacement), Err(Error::Database(_))));
    assert_eq!(bell.verified_contact_key("Watson")?, original.public_key());
    assert!(bell.contact_mailbox("Watson")? == Some(original.mailbox_address()));
    assert_eq!(watson.receive(&bell.encrypt("Still here")?)?, "Still here");
    Ok(())
}
