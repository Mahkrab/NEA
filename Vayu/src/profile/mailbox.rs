//! Stable mailbox keys and their binding to signed MLS key packages.

use ed25519_dalek::{Signer, Signature, SigningKey, VerifyingKey};
use openmls::prelude::{
    Capabilities, Extension, Extensions, ExtensionType, KeyPackage, KeyPackageBuilder, OpenMlsRand, UnknownExtension,
};
use openmls_rust_crypto::RustCrypto;
use rusqlite::{Connection, OptionalExtension};
use zeroize::Zeroizing;

use crate::{Error, Result};
use super::Profile;

/// ### Private-use MLS key package extension for Vayu mailbox addresses
const MAILBOX_EXTENSION: u16 = 0xf001;

/// ### Public Ed25519 verification key for one mailbox
///
/// The address survives reconnects. Knowing it does not grant access to the mailbox.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct MailboxAddress([u8; 32]);

impl MailboxAddress {
    /// ### Return the public bytes used in a signed invitation
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// ### Check the encoding of a stored or received mailbox key
    ///
    /// #### Arguments
    ///
    /// * `bytes` - Public Ed25519 key
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidMailboxAddress`] for a malformed or weak key
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self> {
        let bytes = bytes.try_into().map_err(|_| Error::InvalidMailboxAddress)?;
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| Error::InvalidMailboxAddress)?;
        if key.is_weak() {
            return Err(Error::InvalidMailboxAddress);
        }
        Ok(Self(bytes))
    }

    /// ### Read the mailbox only after OpenMLS has verified the package signature
    ///
    /// #### Arguments
    ///
    /// * `package` - Validated public key package
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidMailboxAddress`] for a missing, invalid or reused identity key
    pub(crate) fn from_package(package: &KeyPackage) -> Result<Self> {
        let extension = package
            .extensions()
            .unknown(MAILBOX_EXTENSION)
            .ok_or(Error::InvalidMailboxAddress)?;
        let address = Self::parse(&extension.0)?;
        if address.0 == package.leaf_node().signature_key().as_slice() {
            return Err(Error::InvalidMailboxAddress);
        }
        Ok(address)
    }

    /// ### Include the mailbox in the data signed by the profile's MLS key
    ///
    /// #### Errors
    ///
    /// * [`Error::OpenMls`] if OpenMLS rejects the key package extension
    pub(super) fn package_builder(self) -> Result<KeyPackageBuilder> {
        let extension = Extension::Unknown(MAILBOX_EXTENSION, UnknownExtension(self.0.to_vec()));
        let extensions = Extensions::single(extension)
            .map_err(|error| Error::openmls("include the mailbox in the key package", error))?;
        let capabilities = Capabilities::builder()
            .extensions(vec![ExtensionType::Unknown(MAILBOX_EXTENSION)])
            .build();
        Ok(KeyPackage::builder()
            .leaf_node_capabilities(capabilities)
            .key_package_extensions(extensions))
    }
}

/// ### Add a mailbox to a new or version 1 profile in the caller's transaction
///
/// Existing contacts have no address until they supply a signed invitation.
///
/// #### Arguments
///
/// * `db` - Unlocked profile database containing the original identity
///
/// #### Errors
///
/// * [`Error::OpenMls`] if random key generation fails
/// * [`Error::Database`] if schema or key storage fails
pub(super) fn initialise(db: &Connection) -> Result<()> {
    let seed = Zeroizing::new(
        RustCrypto::default()
            .random_array()
            .map_err(|error| Error::openmls("generate mailbox key material", error))?,
    );
    let key = SigningKey::from_bytes(&seed);
    let pair = Zeroizing::new(key.to_keypair_bytes());
    db.execute_batch(
        "CREATE TABLE mailbox (
            singleton INTEGER PRIMARY KEY CHECK (singleton = 1) REFERENCES profile(singleton),
            key_pair BLOB NOT NULL CHECK (length(key_pair) = 64)
        ) STRICT;
        ALTER TABLE contacts ADD COLUMN mailbox BLOB CHECK (length(mailbox) = 32);",
    )?;
    db.execute("INSERT INTO mailbox (singleton, key_pair) VALUES (1, ?1)", [pair.as_slice()])?;
    Ok(())
}

/// ### Check that the saved private and public halves still agree
///
/// Never silently replace a lost key, as contacts will still hold the old address.
///
/// #### Arguments
///
/// * `db` - Unlocked database with the mailbox schema
///
/// #### Errors
///
/// * [`Error::MailboxKeyUnavailable`] if the key pair is missing or inconsistent
/// * [`Error::Database`] if reading the database fails
pub(super) fn load(db: &Connection) -> Result<MailboxAddress> {
    Ok(MailboxAddress(load_key(db)?.verifying_key().to_bytes()))
}

/// ### Read the private key only for the operation that needs it
///
/// #### Arguments
///
/// * `db` - Unlocked profile database
///
/// #### Errors
///
/// * [`Error::MailboxKeyUnavailable`] if either half is missing or the pair disagrees
/// * [`Error::Database`] if the query fails
fn load_key(db: &Connection) -> Result<SigningKey> {
    let pair = db
        .query_row("SELECT key_pair FROM mailbox WHERE singleton = 1", [], |row| {
            row.get::<_, [u8; 64]>(0).map(Zeroizing::new)
        })
        .optional()?
        .ok_or(Error::MailboxKeyUnavailable)?;
    SigningKey::from_keypair_bytes(&pair).map_err(|_| Error::MailboxKeyUnavailable)
}

/// ### Bind the signature to a Vayu login and the claimed mailbox
///
/// Both fields after the fixed label are exactly 32 bytes.
///
/// #### Arguments
///
/// * `address` - Public mailbox key claimed in the proof
/// * `challenge` - Random bytes issued for this connection
fn login_message(address: &[u8; 32], challenge: &[u8; 32]) -> Vec<u8> {
    [b"Vayu mailbox login v1\0".as_slice(), address, challenge].concat()
}

impl Profile {
    /// ### Sign one relay challenge without exposing the private key
    ///
    /// #### Arguments
    ///
    /// * `challenge` - Random bytes received from the relay
    ///
    /// #### Errors
    ///
    /// * [`Error::MailboxKeyUnavailable`] if the key is missing, damaged or has changed since unlock
    /// * [`Error::Database`] if reading the key fails
    pub(crate) fn sign_login(&self, challenge: &[u8; 32]) -> Result<[u8; 64]> {
        self.sign_mailbox(&login_message(self.mailbox.as_bytes(), challenge))
    }

    /// ### Sign a labelled login or receipt with the original mailbox key
    ///
    /// #### Arguments
    ///
    /// * `message` - Protocol label and fixed-width fields prepared by Vayu
    ///
    /// #### Errors
    ///
    /// * [`Error::MailboxKeyUnavailable`] if the saved key is absent, damaged or changed
    /// * [`Error::Database`] if reading the key fails
    pub(crate) fn sign_mailbox(&self, message: &[u8]) -> Result<[u8; 64]> {
        let key = load_key(&self.connection)?;
        if key.verifying_key().as_bytes() != self.mailbox.as_bytes() {
            return Err(Error::MailboxKeyUnavailable);
        }
        Ok(key.sign(message).to_bytes())
    }
}

impl MailboxAddress {
    /// ### Recover the authenticated address from a mailbox proof
    ///
    /// #### Arguments
    ///
    /// * `proof` - Claimed public key followed by the Ed25519 signature
    /// * `challenge` - Challenge issued by the relay on this socket
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayAuthenticationFailed`] for an invalid key, signature or proof length
    pub(crate) fn verify_login(proof: &[u8], challenge: &[u8; 32]) -> Result<Self> {
        let (address, signature) = proof.split_first_chunk::<32>().ok_or(Error::RelayAuthenticationFailed)?;
        let key = VerifyingKey::from_bytes(address).map_err(|_| Error::RelayAuthenticationFailed)?;
        let signature = Signature::from_slice(signature).map_err(|_| Error::RelayAuthenticationFailed)?;
        // Strict verification also rejects weak public keys.
        key.verify_strict(&login_message(address, challenge), &signature)
            .map_err(|_| Error::RelayAuthenticationFailed)?;
        Ok(Self(*address))
    }
}
