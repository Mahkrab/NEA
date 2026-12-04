use openmls::{
    framing::errors::MessageDecryptionError,
    group::{ProcessMessageError, ValidationError, WelcomeError},
};
use openmls_rust_crypto::MemoryStorageError;

use super::*;

#[test]
fn modified_ciphertext_is_rejected_without_plaintext() -> Result<()> {
    let mut sender = Client::new()?;
    let mut recipient = Client::new()?;
    let welcome = sender.invite(&recipient.key_package()?, recipient.contact_key())?;
    recipient.join(&welcome, sender.contact_key())?;

    let original = sender.encrypt("The original message")?;
    let mut modified = original.clone();
    // The ciphertext is the last field in an MLS PrivateMessage.
    *modified.last_mut().expect("MLS message has bytes") ^= 1;
    let error = recipient
        .receive(&modified)
        .expect_err("modified ciphertext");
    assert!(matches!(
        error.downcast_ref::<ProcessMessageError<MemoryStorageError>>(),
        Some(ProcessMessageError::ValidationError(
            ValidationError::UnableToDecrypt(MessageDecryptionError::AeadError)
        ))
    ));
    assert_eq!(recipient.receive(&original)?, "The original message");
    Ok(())
}

#[test]
fn unrelated_client_cannot_join_from_welcome() -> Result<()> {
    let mut sender = Client::new()?;
    let mut recipient = Client::new()?;
    let mut unrelated = Client::new()?;
    let _unrelated_package = unrelated.key_package()?;
    let welcome = sender.invite(&recipient.key_package()?, recipient.contact_key())?;

    let error = unrelated
        .join(&welcome, sender.contact_key())
        .expect_err("unrelated client");
    assert!(matches!(
        error.downcast_ref::<WelcomeError<MemoryStorageError>>(),
        Some(WelcomeError::NoMatchingKeyPackage)
    ));
    assert!(unrelated.group.is_none());
    recipient.join(&welcome, sender.contact_key())?;
    Ok(())
}

#[test]
fn key_package_with_unexpected_contact_key_is_rejected() -> Result<()> {
    let mut sender = Client::new()?;
    let recipient = Client::new()?;
    let unrelated = Client::new()?;

    let error = sender
        .invite(&unrelated.key_package()?, recipient.contact_key())
        .expect_err("unexpected contact key");
    assert_eq!(
        error.to_string(),
        "The key package signing key does not match the verified contact"
    );
    assert!(sender.group.is_none());
    Ok(())
}

#[test]
fn welcome_from_unexpected_sender_is_rejected() -> Result<()> {
    let mut sender = Client::new()?;
    let mut recipient = Client::new()?;
    let expected_sender = Client::new()?;
    let welcome = sender.invite(&recipient.key_package()?, recipient.contact_key())?;

    let error = recipient
        .join(&welcome, expected_sender.contact_key())
        .expect_err("unexpected Welcome sender");
    assert_eq!(
        error.to_string(),
        "The Welcome does not match the expected conversation"
    );
    assert!(recipient.group.is_none());
    Ok(())
}
