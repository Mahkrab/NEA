//! Copyable invitations for a profile's public MLS identity and signed mailbox.
//!
//! The token carries a 16-byte identifier, a 32-byte signing key and the MLS
//! key package. Only the signed package supplies the destination mailbox.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use openmls::prelude::BasicCredential;
use openmls_rust_crypto::RustCrypto;

use crate::{
    Error, Result, client,
    profile::{Profile, MailboxAddress},
    relay::MAX_PAYLOAD_BYTES,
};

/// ### Version prefix for copyable invitations
const PREFIX: &str = "vayu2:";
/// ### Combined identifier and signing key length in bytes
const HEADER_BYTES: usize = 16 + 32;
/// ### Older invitations included an unsigned connection number before the identity
const LEGACY_ROUTE_BYTES: usize = 8;

/// ### Validated public invitation
///
/// The package is bound to the included MLS identity. Validation does not
/// confirm the owner's identity or whether the mailbox is online.
#[derive(Clone)]
pub struct Invitation {
    public_key: [u8; 32],
    mailbox: MailboxAddress,
    key_package: Vec<u8>,
}

impl Invitation {
    /// ### Create a copyable invitation for the unlocked profile
    ///
    /// The package's private material stays in the encrypted profile. Each call
    /// generates a fresh single-use package.
    ///
    /// #### Arguments
    ///
    /// * `profile` - Unlocked profile that stores the new private package
    ///
    /// #### Errors
    ///
    /// * Profile read and key-package generation errors
    pub fn share(profile: &mut Profile) -> Result<String> {
        let mut bytes = profile.identifier()?;
        bytes.extend(profile.contact_key()?);
        bytes.extend(profile.key_package()?);
        Ok(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
    }

    /// ### Decode and validate a pasted invitation without touching contact storage
    ///
    /// #### Arguments
    ///
    /// * `text` - Pasted invitation token
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidInvitation`] for invalid encoding, length or version
    /// * [`Error::InvitationIdentityMismatch`] if the signed identity differs from the header
    /// * [`Error::InvalidMailboxAddress`] if the package lacks a valid, separate mailbox key
    /// * MLS package validation errors, including expired or unsupported packages
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let (encoded, skip) = if let Some(body) = text.strip_prefix(PREFIX) {
            (body, 0)
        } else if let Some(body) = text.strip_prefix("vayu1:") {
            // Discard the unsigned route. The package still needs a valid signed mailbox.
            (body, LEGACY_ROUTE_BYTES)
        } else {
            return Err(Error::InvalidInvitation);
        };
        let max_encoded = (4 * (skip + HEADER_BYTES + MAX_PAYLOAD_BYTES)).div_ceil(3);
        if encoded.len() > max_encoded {
            return Err(Error::InvalidInvitation);
        }
        let bytes = URL_SAFE_NO_PAD.decode(encoded).map_err(|_| Error::InvalidInvitation)?;
        let bytes = bytes.get(skip..).ok_or(Error::InvalidInvitation)?;
        let (header, key_package) = bytes.split_at_checked(HEADER_BYTES).ok_or(Error::InvalidInvitation)?;
        if key_package.is_empty() || key_package.len() > MAX_PAYLOAD_BYTES {
            return Err(Error::InvalidInvitation);
        }
        let public_key = header[16..].try_into().unwrap();

        let package = client::validate_package(&RustCrypto::default(), key_package)?;
        if package.last_resort() {
            return Err(Error::InvalidInvitation);
        }
        let leaf = package.leaf_node();
        let credential =
            BasicCredential::try_from(leaf.credential().clone()).map_err(|_| Error::InvitationIdentityMismatch)?;
        if credential.identity() != &header[..16] || leaf.signature_key().as_slice() != public_key {
            return Err(Error::InvitationIdentityMismatch);
        }
        let mailbox = MailboxAddress::from_package(&package)?;
        Ok(Self { public_key, mailbox, key_package: key_package.to_vec() })
    }

    /// ### Return the signed address, pending verification of the contact's identity
    pub fn mailbox_address(&self) -> MailboxAddress {
        self.mailbox
    }

    /// ### Read the signing key for fingerprint comparison
    pub fn public_key(&self) -> &[u8] {
        &self.public_key
    }

    /// ### Read the validated MLS key package for conversation setup
    pub fn key_package(&self) -> &[u8] {
        &self.key_package
    }
}
