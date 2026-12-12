//! Checks encrypted profile behaviour through the public API.

#![cfg(feature = "sqlcipher")]

use std::fs;

use rusqlite::Connection;
use vayu::{
    Error, Result,
    profile::{ContactStatus, Profile, fingerprint},
};

/// ### Passphrase used to exercise non-ASCII and quoted input
const PASSPHRASE: &str = "an example 'passphrase' £";

/// ### Check reopens for setup and continues the conversation after restart
#[test]
fn reopens_for_setup_and_continues_the_conversation_after_restart() -> Result<()> {
    let root = tempfile::tempdir()?;
    let bell_path = root.path().join("bell");
    let watson_path = root.path().join("watson");
    let mut bell = Profile::create(&bell_path, PASSPHRASE)?;
    let mut watson = Profile::create(&watson_path, "another passphrase")?;
    let bell_key = bell.contact_key()?;
    let watson_key = watson.contact_key()?;
    let watson_id = watson.identifier()?;
    assert_ne!(bell.identifier()?, watson_id);
    assert_ne!(bell_key, watson_key);
    assert_eq!(fingerprint(&[0; 32])?, "66687aadf862bd776c8fc18b8e9f8e20089714856ee233b3902a591d0d5f2925");
    bell.verify_contact("Watson", &watson_key)?;
    watson.verify_contact("Bell", &bell_key)?;
    let package = watson.key_package()?;
    drop(watson);

    let welcome = bell.invite("Watson", &package)?;
    let mut watson = Profile::open(&watson_path, "another passphrase")?;
    assert_eq!(watson.contact_key()?, watson_key);
    assert_eq!(watson.identifier()?, watson_id);
    watson.join("Bell", &welcome)?;
    let first = bell.encrypt("First message")?;
    assert_eq!(watson.receive(&first)?, "First message");
    drop(bell);
    drop(watson);

    let mut bell = Profile::open(&bell_path, PASSPHRASE)?;
    let mut watson = Profile::open(&watson_path, "another passphrase")?;
    assert_eq!(bell.contact_key()?, bell_key);
    assert_eq!(bell.check_contact_key("Watson", &watson_key)?, ContactStatus::Verified);
    assert!(matches!(watson.receive(&first), Err(Error::OpenMls { .. })));
    assert_eq!(watson.receive(&bell.encrypt("Tea ready ☕")?)?, "Tea ready ☕");
    assert_eq!(bell.receive(&watson.encrypt("On my way")?)?, "On my way");
    Ok(())
}

/// ### Check refuses wrong passphrase and duplicate creation without changing profile
#[test]
fn refuses_wrong_passphrase_and_duplicate_creation_without_changing_profile() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let profile = Profile::create(directory.path(), PASSPHRASE)?;
    let identity = profile.contact_key()?;
    drop(profile);
    let path = directory.path().join("profile.db");
    let original = fs::read(&path)?;
    assert!(matches!(Profile::open(directory.path(), "incorrect passphrase"), Err(Error::ProfileUnlock(_))));
    assert!(matches!(Profile::create(directory.path(), "replacement passphrase"), Err(Error::ProfileAlreadyExists)));
    assert_eq!(fs::read(&path)?, original);
    let reopened = Profile::open(directory.path(), PASSPHRASE)?;
    assert_eq!(reopened.contact_key()?, identity);
    Ok(())
}

/// ### Check profiles are encrypted and plaintext databases are rejected
#[test]
fn profiles_are_encrypted_and_plaintext_databases_are_rejected() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut profile = Profile::create(directory.path(), PASSPHRASE)?;
    let contact_name = "A contact name that should be encrypted";
    profile.verify_contact(contact_name, &[1; 32])?;
    drop(profile);
    let path = directory.path().join("profile.db");
    let bytes = fs::read(&path)?;
    assert!(!bytes.starts_with(b"SQLite format 3\0"));
    assert!(!bytes.windows(contact_name.len()).any(|part| part == contact_name.as_bytes()));

    let unkeyed = Connection::open(&path)?;
    assert!(
        unkeyed
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get::<_, i64>(0))
            .is_err()
    );

    let plaintext = tempfile::tempdir()?;
    let path = plaintext.path().join("profile.db");
    let database = Connection::open(&path)?;
    database.execute_batch("CREATE TABLE plain (value TEXT); INSERT INTO plain VALUES ('visible');")?;
    drop(database);
    let before = fs::read(&path)?;
    assert!(before.starts_with(b"SQLite format 3\0"));
    assert!(matches!(Profile::open(plaintext.path(), PASSPHRASE), Err(Error::ProfileUnlock(_))));
    assert_eq!(fs::read(path)?, before);
    Ok(())
}

/// ### Check rejects missing invalid and unusable profile paths
#[test]
fn rejects_missing_invalid_and_unusable_profile_paths() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let profile = directory.path().join("profile.db");
    assert!(matches!(Profile::open(directory.path(), PASSPHRASE), Err(Error::ProfileOpen(_))));
    assert!(!profile.exists());
    for passphrase in ["", "contains\0nul"] {
        assert!(matches!(Profile::create(directory.path(), passphrase), Err(Error::InvalidPassphrase)));
    }
    assert_eq!(fs::read_dir(directory.path())?.count(), 0);
    fs::write(&profile, b"not a database")?;
    assert!(matches!(Profile::open(directory.path(), PASSPHRASE), Err(Error::ProfileUnlock(_))));
    assert!(matches!(Profile::create(&profile, PASSPHRASE), Err(Error::Io(_))));
    assert_eq!(fs::read(profile)?, b"not a database");
    Ok(())
}

/// ### Check unexpected contact key blocks sending past restart until explicitly verified
#[test]
fn unexpected_contact_key_blocks_sending_past_restart_until_explicitly_verified() -> Result<()> {
    let root = tempfile::tempdir()?;
    let alice_path = root.path().join("alice");
    let mut alice = Profile::create(&alice_path, PASSPHRASE)?;
    let mut bob = Profile::create(&root.path().join("bob"), PASSPHRASE)?;
    let mut replacement = Profile::create(&root.path().join("replacement"), PASSPHRASE)?;
    let bob_key = bob.contact_key()?;
    let replacement_key = replacement.contact_key()?;
    let package = bob.key_package()?;
    assert_eq!(alice.check_contact_key("Bob", &bob_key)?, ContactStatus::Unverified);
    assert!(matches!(alice.invite("Bob", &package), Err(Error::ContactUnverified)));
    assert!(matches!(alice.verify_contact(" ", &bob_key), Err(Error::ContactNameRequired)));
    assert!(matches!(alice.verify_contact("Bob", &bob_key[..31]), Err(Error::InvalidContactKey)));
    assert!(matches!(alice.verify_contact("Alice", &alice.contact_key()?), Err(Error::OwnContactKey)));
    alice.verify_contact("Bob", &bob_key)?;
    assert!(matches!(alice.invite("Bob", b"malformed"), Err(Error::OpenMls { .. })));
    assert_eq!(alice.check_contact_key("Bob", &bob_key)?, ContactStatus::Verified);
    bob.verify_contact("Alice", &alice.contact_key()?)?;
    bob.join("Alice", &alice.invite("Bob", &package)?)?;
    assert!(matches!(alice.invite("Bob", &package), Err(Error::ConversationAlreadyExists)));

    let replacement_package = replacement.key_package()?;
    assert!(matches!(alice.invite("Bob", &replacement_package), Err(Error::ContactKeyChanged)));
    assert!(matches!(alice.encrypt("Blocked before restart"), Err(Error::ContactKeyChanged)));
    drop(alice);
    let mut alice = Profile::open(&alice_path, PASSPHRASE)?;
    assert_eq!(alice.check_contact_key("Bob", &bob_key)?, ContactStatus::KeyChanged);
    assert_eq!(alice.check_contact_key("Bob", &replacement_key)?, ContactStatus::KeyChanged);
    assert!(matches!(alice.encrypt("Still blocked"), Err(Error::ContactKeyChanged)));

    // Re-verifying the original key can restore the existing conversation.
    alice.verify_contact("Bob", &bob_key)?;
    assert_eq!(bob.receive(&alice.encrypt("Original contact")?)?, "Original contact");
    assert_eq!(alice.check_contact_key("Bob", &replacement_key)?, ContactStatus::KeyChanged);
    alice.verify_contact("Bob", &replacement_key)?;
    assert_eq!(alice.check_contact_key("Bob", &replacement_key)?, ContactStatus::Verified);
    assert!(matches!(alice.encrypt("Requires a new conversation"), Err(Error::NoActiveConversation)));
    replacement.verify_contact("Alice", &alice.contact_key()?)?;
    replacement.join("Alice", &alice.invite("Bob", &replacement_package)?)?;
    assert_eq!(replacement.receive(&alice.encrypt("New conversation")?)?, "New conversation");
    Ok(())
}

/// ### Check rejected welcome does not consume the private package
#[test]
fn rejected_welcome_does_not_consume_the_private_package() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut alice = Profile::create(&root.path().join("alice"), PASSPHRASE)?;
    let mut bob = Profile::create(&root.path().join("bob"), PASSPHRASE)?;
    alice.verify_contact("Bob", &bob.contact_key()?)?;
    bob.verify_contact("Wrong contact", &[1; 32])?;
    bob.verify_contact("Alice", &alice.contact_key()?)?;
    let welcome = alice.invite("Bob", &bob.key_package()?)?;
    assert!(matches!(bob.join("Wrong contact", &welcome), Err(Error::WelcomeConversationMismatch)));
    bob.join("Alice", &welcome)?;
    assert_eq!(bob.receive(&alice.encrypt("Accepted sender")?)?, "Accepted sender");
    Ok(())
}

/// ### Check two handles use the same committed ratchet
#[test]
fn two_handles_use_the_same_committed_ratchet() -> Result<()> {
    let root = tempfile::tempdir()?;
    let alice_path = root.path().join("alice");
    let mut alice = Profile::create(&alice_path, PASSPHRASE)?;
    let mut second_handle = Profile::open(&alice_path, PASSPHRASE)?;
    let mut bob = Profile::create(&root.path().join("bob"), PASSPHRASE)?;
    alice.verify_contact("Bob", &bob.contact_key()?)?;
    bob.verify_contact("Alice", &alice.contact_key()?)?;
    let welcome = alice.invite("Bob", &bob.key_package()?)?;
    bob.join("Alice", &welcome)?;
    assert_eq!(bob.receive(&alice.encrypt("First")?)?, "First");
    assert_eq!(bob.receive(&second_handle.encrypt("Second")?)?, "Second");
    Ok(())
}
