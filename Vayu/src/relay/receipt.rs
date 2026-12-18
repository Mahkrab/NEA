//! Identify an encrypted message by its exact bytes and sign its receipt for one login.

use sha2::{Digest, Sha256};
use ed25519_dalek::{Signature, VerifyingKey};

use crate::{Error, Result, profile::Profile};
use super::{RelaySender, RelayConnection, frame::Kind, login::Session};

/// ### SHA-256 identifier followed by an Ed25519 signature
pub(super) const RECEIPT_BYTES: usize = 32 + 64;

/// ### Stable identifier for one encrypted application message
///
/// The mailbox is checked separately. Reusing the same ciphertext preserves
/// the identifier without trusting a label supplied by the sender or relay.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct MessageId(pub(crate) [u8; 32]);

impl MessageId {
    /// ### Identify the exact bytes authenticated by the recipient
    ///
    /// #### Arguments
    ///
    /// * `ciphertext` - Encoded MLS application message, excluding relay framing
    pub(crate) fn from_ciphertext(ciphertext: &[u8]) -> Self {
        Self(Sha256::digest(ciphertext).into())
    }
}

/// ### A processed message awaiting confirmation by its recipient
///
/// Only [`Profile::receive_with_receipt`] can create this value. Keeping the
/// profile with the identifier prevents signing for a different conversation.
pub struct Receipt<'a> {
    profile: &'a Profile,
    id: MessageId,
}

impl Profile {
    /// ### Prepare a receipt only after committing the new MLS state
    ///
    /// A previously processed ciphertext returns a fresh receipt and no display text.
    ///
    /// #### Arguments
    ///
    /// * `ciphertext` - Original MLS application bytes delivered by the relay
    ///
    /// #### Errors
    ///
    /// * Any [`Profile::receive`] failure, including authentication or commit failure,
    ///   returns neither the message text nor a receipt
    pub fn receive_with_receipt(&mut self, ciphertext: &[u8]) -> Result<(Option<String>, Receipt<'_>)> {
        let (_, text, receipt) = self.receive_in_chat(ciphertext)?;
        Ok((text, receipt))
    }

    /// ### Return the authenticated chat alongside its message and receipt
    ///
    /// * `ciphertext` - Original encrypted application bytes
    ///
    /// #### Errors
    ///
    /// * Unknown groups, failed authentication or a failed commit produce no receipt
    pub fn receive_in_chat(&mut self, ciphertext: &[u8]) -> Result<(String, Option<String>, Receipt<'_>)> {
        let id = MessageId::from_ciphertext(ciphertext);
        let (name, text) = self.receive_once(id, ciphertext)?;
        Ok((name, text, Receipt { profile: self, id }))
    }
}

impl Session {
    /// ### Bind a receipt to its purpose, mailbox, connection and message
    ///
    /// #### Arguments
    ///
    /// * `id` - Identifier of the encrypted message being confirmed
    fn receipt_message(&self, id: MessageId) -> Vec<u8> {
        [b"Vayu mailbox receipt v1\0".as_slice(), self.mailbox.as_bytes(), &self.challenge, &id.0].concat()
    }

    /// ### Only accept a receipt signed by the owner on this connection
    ///
    /// #### Arguments
    ///
    /// * `bytes` - Message identifier and signature from a receipt frame
    ///
    /// Returns no identifier for an invalid signature or malformed receipt.
    pub(super) fn verify_receipt(&self, bytes: &[u8]) -> Option<MessageId> {
        let (digest, signature) = bytes.split_first_chunk::<32>()?;
        let id = MessageId(*digest);
        let key = VerifyingKey::from_bytes(self.mailbox.as_bytes()).ok()?;
        let signature = Signature::from_slice(signature).ok()?;
        key.verify_strict(&self.receipt_message(id), &signature).ok()?;
        Some(id)
    }
}

impl RelayConnection {
    /// ### Confirm a message after [`Profile::receive`] has committed successfully
    ///
    /// A receipt is one-way. Writing it does not establish that the relay acted on it.
    ///
    /// #### Arguments
    ///
    /// * `receipt` - Confirmation prepared by the receiving profile
    ///
    /// #### Errors
    ///
    /// * [`Error::MailboxKeyUnavailable`] if the profile or saved key differs from the login
    /// * [`Error::Database`] if loading the signing key fails
    /// * [`Error::RelayIo`] if writing fails and the connection closes
    pub fn acknowledge(&mut self, receipt: Receipt<'_>) -> Result<()> {
        let Receipt { profile, id } = receipt;
        if profile.mailbox_address() != self.session.mailbox {
            return Err(Error::MailboxKeyUnavailable);
        }
        let signature = profile.sign_mailbox(&self.session.receipt_message(id))?;
        self.write(Kind::Receipt, &[id.0.as_slice(), &signature].concat())
    }
}

impl RelaySender {
    /// ### Send a receipt while the reader continues handling incoming frames
    ///
    /// See [`RelayConnection::acknowledge`] for the processing requirement and errors.
    ///
    /// #### Arguments
    ///
    /// * `receipt` - Confirmation prepared by the receiving profile
    pub fn acknowledge(&mut self, receipt: Receipt<'_>) -> Result<()> {
        self.0.acknowledge(receipt)
    }
}
