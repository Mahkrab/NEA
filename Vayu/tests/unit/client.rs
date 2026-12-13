//! Checks client authentication and message handling with in-memory storage.

use std::error::Error as _;

use openmls::{
    framing::errors::MessageDecryptionError,
    group::{ProcessMessageError, ValidationError, WelcomeError},
};
use openmls_rust_crypto::{MemoryStorageError, OpenMlsRustCrypto};

use super::*;

/// ### Helpers for clients backed by in-memory OpenMLS storage
impl Client<OpenMlsRustCrypto> {
    /// ### Build a plain MLS key package for tests without a persistent profile
    ///
    /// #### Errors
    ///
    /// * [`Error::OpenMls`] if generating, storing or encoding the package fails
    fn key_package(&self) -> Result<Vec<u8>> {
        self.build_key_package(KeyPackage::builder())
    }

    /// ### Create a test client with independent in-memory storage
    ///
    /// #### Errors
    ///
    /// * [`Error::OpenMls`] if the identity cannot be generated or stored
    fn new() -> Result<Self> {
        Self::create(OpenMlsRustCrypto::default())
    }

    /// ### Invite a client after checking its expected signing key
    ///
    /// #### Arguments
    ///
    /// * `key_package` - Encoded package from the recipient
    /// * `expected_key` - Signing key expected for that recipient
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactKeyChanged`] if the package's signing key differs from the expected key
    /// * Any error from package validation or conversation creation
    fn invite(&mut self, key_package: &[u8], expected_key: &[u8]) -> Result<Vec<u8>> {
        let package = self.validate_package(key_package)?;
        if package.leaf_node().signature_key().as_slice() != expected_key {
            return Err(Error::ContactKeyChanged);
        }
        self.invite_package(package)
    }
}

/// ### Check modified ciphertext is rejected without plaintext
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
    let error = recipient.receive(&modified).expect_err("modified ciphertext");
    assert!(matches!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<ProcessMessageError<MemoryStorageError>>()),
        Some(ProcessMessageError::ValidationError(ValidationError::UnableToDecrypt(MessageDecryptionError::AeadError)))
    ));
    assert_eq!(recipient.receive(&original)?, "The original message");
    Ok(())
}

/// ### Check an unrelated client cannot join or decrypt the conversation
#[test]
fn unrelated_client_cannot_join_from_welcome() -> Result<()> {
    let mut sender = Client::new()?;
    let mut recipient = Client::new()?;
    let mut unrelated = Client::new()?;
    let _unrelated_package = unrelated.key_package()?;
    let welcome = sender.invite(&recipient.key_package()?, recipient.contact_key())?;

    let error = unrelated.join(&welcome, sender.contact_key()).expect_err("unrelated client");
    assert!(matches!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<WelcomeError<MemoryStorageError>>()),
        Some(WelcomeError::NoMatchingKeyPackage)
    ));
    assert!(unrelated.group.is_none());
    recipient.join(&welcome, sender.contact_key())?;

    // Give the unrelated client its own working group before trying the other group's message.
    let mut other = Client::new()?;
    let other_welcome = other.invite(&unrelated.key_package()?, unrelated.contact_key())?;
    unrelated.join(&other_welcome, other.contact_key())?;
    let message = sender.encrypt("For the original recipient")?;
    assert!(matches!(unrelated.receive(&message), Err(Error::OpenMls { .. })));
    assert_eq!(recipient.receive(&message)?, "For the original recipient");
    assert_eq!(unrelated.receive(&other.encrypt("Separate chat")?)?, "Separate chat");
    Ok(())
}

/// ### Check key package with unexpected contact key is rejected
#[test]
fn key_package_with_unexpected_contact_key_is_rejected() -> Result<()> {
    let mut sender = Client::new()?;
    let recipient = Client::new()?;
    let unrelated = Client::new()?;

    let error = sender
        .invite(&unrelated.key_package()?, recipient.contact_key())
        .expect_err("unexpected contact key");
    assert!(matches!(error, Error::ContactKeyChanged));
    assert!(sender.group.is_none());
    Ok(())
}

/// ### Check welcome from unexpected sender is rejected
#[test]
fn welcome_from_unexpected_sender_is_rejected() -> Result<()> {
    let mut sender = Client::new()?;
    let mut recipient = Client::new()?;
    let expected_sender = Client::new()?;
    let welcome = sender.invite(&recipient.key_package()?, recipient.contact_key())?;

    let error = recipient
        .join(&welcome, expected_sender.contact_key())
        .expect_err("unexpected Welcome sender");
    assert!(matches!(error, Error::WelcomeConversationMismatch));
    assert!(recipient.group.is_none());
    Ok(())
}
