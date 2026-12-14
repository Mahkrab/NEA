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
        4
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
