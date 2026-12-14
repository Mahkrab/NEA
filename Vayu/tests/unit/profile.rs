//! Checks profile transaction rollback and identity recovery.

#[path = "delivery.rs"]
mod delivery_tests;
#[path = "mailbox.rs"]
mod mailbox_tests;
#[path = "route.rs"]
mod route_tests;

use std::error::Error as _;

use openmls_sqlite_storage::Codec;

use super::*;

/// ### Check JSON errors do not quote decrypted storage values
#[test]
fn codec_error_omits_decrypted_values() {
    let value = br#""private test value""#;
    let error = store::Json::from_slice::<u64>(value).expect_err("stored value has the wrong type");
    assert!(!error.to_string().contains("private test value"));
    assert!(!format!("{error:?}").contains("private test value"));
    assert!(error.source().is_none());
}

/// ### Check failed group binding rolls back openmls writes
#[test]
fn failed_group_binding_rolls_back_openmls_writes() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut alice = Profile::create(&root.path().join("alice"), "test passphrase")?;
    let mut bob = Profile::create(&root.path().join("bob"), "test passphrase")?;
    alice.verify_contact("Bob", &bob.contact_key()?)?;
    bob.verify_contact("Alice", &alice.contact_key()?)?;
    let package = bob.key_package()?;
    alice.connection.execute_batch(
        "CREATE TEMP TRIGGER reject_group BEFORE UPDATE OF group_id ON profile
         BEGIN SELECT RAISE(ABORT, 'test storage failure'); END;",
    )?;
    let error = alice.invite("Bob", &package).expect_err("storage must fail");
    assert!(matches!(
        &error,
        Error::Database(source) if source.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation)
    ));
    assert!(!error.to_string().contains("test storage failure"));
    assert!(!format!("{error:?}").contains("test storage failure"));
    let groups: i64 = alice
        .connection
        .query_row("SELECT count(*) FROM openmls_group_data", [], |row| row.get(0))?;
    assert_eq!(groups, 0);
    assert_eq!(conversation_contact(&alice.connection)?, None);
    alice.connection.execute_batch("DROP TRIGGER reject_group;")?;
    bob.join("Alice", &alice.invite("Bob", &package)?)?;
    assert_eq!(bob.receive(&alice.encrypt("After retry")?)?, "After retry");
    Ok(())
}

/// ### Check failed commit does not return plaintext and receive can retry
#[test]
fn failed_commit_does_not_return_plaintext_and_receive_can_retry() -> Result<()> {
    let root = tempfile::tempdir()?;
    let bob_path = root.path().join("bob");
    let mut alice = Profile::create(&root.path().join("alice"), "test passphrase")?;
    let mut bob = Profile::create(&bob_path, "test passphrase")?;
    alice.verify_contact("Bob", &bob.contact_key()?)?;
    bob.verify_contact("Alice", &alice.contact_key()?)?;
    let welcome = alice.invite("Bob", &bob.key_package()?)?;
    bob.join("Alice", &welcome)?;
    let message = alice.encrypt("After commit")?;

    // A reader in rollback-journal mode allows the update but blocks COMMIT.
    let mut reader = store::connect(&bob_path.join(DATABASE_NAME), "test passphrase")?;
    let read = reader.transaction()?;
    read.query_row("SELECT count(*) FROM profile", [], |_| Ok(()))?;
    bob.connection.busy_timeout(std::time::Duration::ZERO)?;
    assert!(matches!(
        bob.receive_with_receipt(&message),
        Err(Error::Database(source)) if source.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)
    ));
    read.commit()?;
    assert_eq!(bob.receive_with_receipt(&message)?.0.as_deref(), Some("After commit"));
    Ok(())
}

/// ### Check missing signing material does not create a new identity
#[test]
fn missing_signing_material_does_not_create_a_new_identity() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let profile = Profile::create(directory.path(), "test passphrase")?;
    profile.connection.execute_batch("DELETE FROM openmls_signature_keys;")?;
    drop(profile);
    let path = directory.path().join(DATABASE_NAME);
    let before = fs::read(&path)?;
    assert!(matches!(Profile::open(directory.path(), "test passphrase"), Err(Error::SigningKeyUnavailable)));
    assert_eq!(fs::read(path)?, before);
    Ok(())
}
