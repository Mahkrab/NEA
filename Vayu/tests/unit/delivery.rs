//! Check the encrypted delivery records across failures, migration and chat changes.

use crate::invitation::Invitation;
use super::*;

/// ### Passphrase for the temporary delivery fixtures
pub(super) const PASSPHRASE: &str = "delivery test";

/// ### Create a verified pair with an active conversation
///
/// #### Arguments
///
/// * `root` - Temporary directory holding both profiles
///
/// #### Errors
///
/// * Profile, verification or MLS errors prevent the exchange
pub(super) fn pair(root: &Path) -> Result<(Profile, Profile)> {
    let mut bell = Profile::create(&root.join("bell"), PASSPHRASE)?;
    let mut watson = Profile::create(&root.join("watson"), PASSPHRASE)?;
    let invitation = Invitation::parse(&Invitation::share(&mut watson)?)?;
    bell.verify_invitation("Watson", &invitation)?;
    watson.verify_invitation("Bell", &Invitation::parse(&Invitation::share(&mut bell)?)?)?;
    watson.join("Bell", &bell.invite("Watson", invitation.key_package())?)?;
    Ok((bell, watson))
}

/// ### Upgrade a version two chat and recover exactly the same pending bytes after restart
#[test]
fn version_two_chat_retries_until_reset() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("bell");
    let (bell, watson) = pair(root.path())?;
    let address = watson.mailbox_address();
    let original = bell.mailbox_address();
    bell.connection.execute_batch(
        "ALTER TABLE profile DROP COLUMN relay;
         DROP TRIGGER retire_deliveries;
         DROP TABLE outbox;
         DROP TABLE received;
         DROP TABLE conversations;
         PRAGMA user_version = 2;",
    )?;
    drop(bell);
    let mut bell = Profile::open(&path, PASSPHRASE)?;
    assert!(original == bell.mailbox_address());
    let saved = bell.prepare_message("Watson", address, "Still the same chat")?;
    drop(bell);
    let mut bell = Profile::open(&path, PASSPHRASE)?;
    let pending = bell.pending_messages(address)?;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].ciphertext, saved.ciphertext);
    assert_eq!(pending[0].number, saved.number);
    assert!(matches!(bell.pending_messages(original), Err(Error::MailboxChanged)));
    bell.forget_conversation()?;
    assert_eq!(
        bell.connection
            .query_row("SELECT count(*) FROM outbox", [], |row| row.get::<_, usize>(0))?,
        0
    );
    Ok(())
}

/// ### Reject damaged bytes, recognise exact repeats and retire old delivery records
#[test]
fn retry_requires_an_exact_previously_accepted_message() -> Result<()> {
    let root = tempfile::tempdir()?;
    let (mut bell, mut watson) = pair(root.path())?;
    let address = watson.mailbox_address();
    let saved = bell.prepare_message("Watson", address, "Only once")?;
    let mut damaged = saved.ciphertext.clone();
    *damaged.last_mut().unwrap() ^= 1;
    for _ in 0..2 {
        assert!(matches!(watson.receive_with_receipt(&damaged), Err(Error::OpenMls { .. })));
    }
    assert_eq!(watson.receive_with_receipt(&saved.ciphertext)?.0.as_deref(), Some("Only once"));
    assert!(watson.receive_with_receipt(&saved.ciphertext)?.0.is_none());

    bell.connection
        .execute("UPDATE outbox SET created = unixepoch() - 14 * 86400", [])?;
    assert!(bell.pending_messages(address)?.is_empty());
    watson
        .connection
        .execute("UPDATE received SET created = unixepoch() - 14 * 86400", [])?;
    drop(watson);
    let watson = Profile::open(&root.path().join("watson"), PASSPHRASE)?;
    assert_eq!(
        watson
            .connection
            .query_row("SELECT count(*) FROM received", [], |row| row.get::<_, usize>(0))?,
        0
    );
    Ok(())
}

/// ### Block an automatic retry while an unexpected key is awaiting verification
#[test]
fn changed_contact_blocks_retries() -> Result<()> {
    let root = tempfile::tempdir()?;
    let (mut bell, watson) = pair(root.path())?;
    let recipient = watson.mailbox_address();
    bell.prepare_message("Watson", recipient, "Pending")?;
    let mut other = Profile::create(&root.path().join("other"), PASSPHRASE)?;
    let changed = Invitation::parse(&Invitation::share(&mut other)?)?;
    assert_eq!(bell.check_invitation("Watson", &changed)?, ContactStatus::KeyChanged);
    assert!(matches!(bell.pending_messages(recipient), Err(Error::ContactKeyChanged)));
    bell.verify_invitation("Watson", &changed)?;
    assert!(matches!(bell.pending_messages(other.mailbox_address()), Err(Error::NoActiveConversation)));
    assert_eq!(
        bell.connection
            .query_row("SELECT count(*) FROM outbox", [], |row| row.get::<_, usize>(0))?,
        0
    );
    Ok(())
}

/// ### Keep earlier retries in order when the outbox fills or a new send is refused
#[test]
fn full_outbox_preserves_earlier_messages() -> Result<()> {
    use crate::relay::MAILBOX_LIMIT;

    let root = tempfile::tempdir()?;
    let (mut bell, watson) = pair(root.path())?;
    let address = watson.mailbox_address();
    let mut saved = Vec::new();
    for _ in 0..MAILBOX_LIMIT {
        saved.push(bell.prepare_message("Watson", address, "Waiting")?);
    }
    assert!(matches!(bell.prepare_message("Watson", address, "Overflow"), Err(Error::OutboxFull)));

    // A definite refusal frees only the newest slot. It must never be retried.
    let rejected = saved.pop().unwrap();
    bell.discard_rejected(rejected.number)?;
    let replacement = bell.prepare_message("Watson", address, "Replacement")?;
    assert!(replacement.number > rejected.number);
    saved.push(replacement);

    let pending = bell.pending_messages(address)?;
    assert_eq!(pending.len(), saved.len());
    for (retry, original) in pending.iter().zip(saved) {
        assert_eq!(retry.number, original.number);
        assert_eq!(retry.ciphertext, original.ciphertext);
    }
    Ok(())
}
