//! Check profile migration and the boundary between local and remote mailboxes.

use super::*;
use crate::relay::RelayConnection;

/// ### Independently encoded v3 address for a public Ed25519 test key
const HOST: &str = "25njqamcweflpvkl73j4szahhihoc4xt3ktcgjnpaingr5yhkenl5sid.onion";

/// ### Upgrade a version three chat without guessing a relay or losing pending bytes
#[test]
fn old_chat_needs_a_route() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("bell");
    let (mut bell, watson) = super::delivery_tests::pair(root.path())?;
    let mailbox = bell.mailbox_address();
    let recipient = watson.mailbox_address();
    let pending = bell.prepare_message("Watson", recipient, "Before the upgrade")?;
    version_four(&bell)?;
    bell.connection
        .execute_batch("ALTER TABLE profile DROP COLUMN relay; PRAGMA user_version = 3;")?;
    drop(bell);

    let mut bell = Profile::open(&path, super::delivery_tests::PASSPHRASE)?;
    assert!(bell.relay_route()?.is_none());
    assert!(bell.mailbox_address() == mailbox);
    assert_eq!(bell.pending_messages(recipient)?[0].ciphertext, pending.ciphertext);
    assert_eq!(
        bell.connection
            .query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?,
        5
    );
    Ok(())
}

/// ### Keep the first successful choice across opens and reject stale conflicting writes
#[test]
fn encrypted_choice_is_per_profile() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("bell");
    let bell = Profile::create(&path, "fixture")?;
    let stale = Profile::open(&path, "fixture")?;
    let other = Profile::create(&root.path().join("watson"), "fixture")?;
    let remote = RelayRoute::Tor(HOST.parse()?);
    bell.remember_route(&remote)?;
    assert!(matches!(stale.remember_route(&RelayRoute::Local), Err(Error::RelayChanged)));
    assert!(other.relay_route()?.is_none());
    other.remember_route(&RelayRoute::Local)?;
    let refused = RelayConnection::connect_onion(&HOST.parse()?, 0, &other);
    assert!(matches!(refused, Err(Error::RelayChanged)));
    drop(stale);
    drop(bell);

    let bytes = fs::read(path.join(DATABASE_NAME))?;
    assert!(!bytes.windows(HOST.len()).any(|window| window == HOST.as_bytes()));
    let bell = Profile::open(&path, "fixture")?;
    assert!(bell.relay_route()? == Some(remote));
    Ok(())
}

/// ### Fail before opening a socket when a saved setting is damaged
#[test]
fn damaged_route_stops_login() -> Result<()> {
    let root = tempfile::tempdir()?;
    let profile = Profile::create(root.path(), "fixture")?;
    for invalid in ["", "127.0.0.1", "invalid.onion"] {
        profile.connection.execute("UPDATE profile SET relay = ?1", [invalid])?;
        assert!(matches!(Profile::open(root.path(), "fixture"), Err(Error::InvalidOnionAddress)));
        assert!(matches!(RelayConnection::connect(7000, &profile), Err(Error::InvalidOnionAddress)));
    }
    profile.connection.execute_batch("ALTER TABLE profile DROP COLUMN relay;")?;
    assert!(matches!(Profile::open(root.path(), "fixture"), Err(Error::Database(_))));
    Ok(())
}

/// ### Restore the old single-chat schema around an actual MLS conversation
fn version_four(bell: &Profile) -> Result<()> {
    bell.connection.execute_batch(
        "DROP TRIGGER retire_deliveries;
         ALTER TABLE outbox DROP COLUMN chat;
         ALTER TABLE received DROP COLUMN chat;
         DROP TABLE conversations;
         CREATE TRIGGER retire_deliveries AFTER UPDATE OF group_id ON profile
         WHEN OLD.group_id IS NOT NEW.group_id BEGIN DELETE FROM outbox; DELETE FROM received; END;
         PRAGMA user_version = 4;",
    )?;
    Ok(())
}

/// ### Keep retries and duplicate recognition across upgrade, switching and a separate reset
#[test]
fn upgrade_and_reset_only_one_chat() -> Result<()> {
    use crate::invitation::Invitation;
    use super::delivery_tests::{pair, PASSPHRASE};
    let root = tempfile::tempdir()?;
    let path = root.path().join("bell");
    let (mut bell, mut watson) = pair(root.path())?;
    let address = watson.mailbox_address();
    bell.remember_route(&RelayRoute::Local)?;
    let original = bell.prepare_message("Watson", address, "Before upgrade")?;
    let received = watson.encrypt("Already seen")?;
    assert_eq!(bell.receive_in_chat(&received)?.1.as_deref(), Some("Already seen"));
    version_four(&bell)?;
    drop(bell);

    let mut bell = Profile::open(&path, PASSPHRASE)?;
    assert!(bell.relay_route()? == Some(RelayRoute::Local));
    let mut holmes = Profile::create(&root.path().join("holmes"), PASSPHRASE)?;
    let invitation = Invitation::parse(&Invitation::share(&mut holmes)?)?;
    bell.verify_invitation("Holmes", &invitation)?;
    holmes.verify_invitation("Bell", &Invitation::parse(&Invitation::share(&mut bell)?)?)?;
    holmes.join("Bell", &bell.invite("Holmes", invitation.key_package())?)?;
    bell.prepare_message("Holmes", holmes.mailbox_address(), "Only Holmes")?;
    assert!(matches!(bell.prepare_message("Watson", address, "Wrong chat"), Err(Error::NoActiveConversation)));
    assert!(bell.receive_in_chat(&received)?.1.is_none());
    let answer = watson.encrypt("Background")?;
    let (name, text, _) = bell.receive_in_chat(&answer)?;
    assert_eq!(name, "Watson");
    assert_eq!(text.as_deref(), Some("Background"));
    assert_eq!(bell.conversation_contact()?.as_deref(), Some("Holmes"));
    assert!(matches!(bell.select_conversation("Missing"), Err(Error::ContactUnverified)));
    bell.forget_conversation()?;
    assert!(bell.pending_for("Holmes", holmes.mailbox_address())?.is_empty());
    assert_eq!(bell.conversations()?, ["Watson"]);
    bell.select_conversation("Watson")?;
    let retry = bell.pending_messages(address)?;
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].number, original.number);
    assert_eq!(retry[0].ciphertext, original.ciphertext);
    assert_eq!(watson.receive(&retry[0].ciphertext)?, "Before upgrade");
    assert!(bell.receive_in_chat(&answer)?.1.is_none());
    Ok(())
}
