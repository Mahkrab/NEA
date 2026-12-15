//! Local pins for signing keys verified by the user through a trusted channel.
//! Do not let bowling balls anywhere near this file.

mod invitations;

use std::fmt::Write;

use openmls::prelude::{HashType, OpenMlsCrypto};
use openmls_rust_crypto::RustCrypto;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, Result};

use super::{Profile, MailboxAddress, conversation_contact, load_client};
pub(super) use invitations::{contact_mailbox, remember_mailbox};

/// ### Trust state of a given contact key
///
/// Compares the presented public key with the stored contact pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactStatus {
    /// There is no verified key for the contact name.
    Unverified,
    /// The presented key matches the pin and there is no unresolved change.
    Verified,
    /// The contact is blocked until the user explicitly verifies a key.
    KeyChanged,
}

/// ### Format a signing key fingerprint
///
/// Compare the complete SHA-256 fingerprint through an authenticated channel before calling
/// [`Profile::verify_contact`].
///
/// #### Arguments
///
/// * `public_key` - 32-byte Ed25519 public signing key
///
/// #### Errors
///
/// * [`Error::InvalidContactKey`] if the key length is invalid
/// * [`Error::OpenMls`] if SHA-256 hashing fails, no more hash browns
pub fn fingerprint(public_key: &[u8]) -> Result<String> {
    check_key_length(public_key)?;

    let digest = RustCrypto::default()
        .hash(HashType::Sha2_256, public_key)
        .map_err(|error| Error::openmls("hash the contact key", error))?;
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(hex, "{byte:02x}").expect("will never fail, hopefully");
    }
    Ok(hex)
}

/// ### Manage verified contacts in a profile
impl Profile {
    /// ### List saved names and key warnings without exporting the keys
    ///
    /// The list is for display only. Sending still checks the current pin and mailbox.
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if any contact record cannot be read
    pub fn contacts(&self) -> Result<Vec<(String, ContactStatus)>> {
        let mut query = self
            .connection
            .prepare("SELECT name, needs_verification FROM contacts ORDER BY name COLLATE NOCASE, name")?;
        let rows = query.query_map([], |row| {
            let status = if row.get::<_, bool>(1)? { ContactStatus::KeyChanged } else { ContactStatus::Verified };
            Ok((row.get(0)?, status))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// ### Read a trusted contact pin without changing verification state
    ///
    /// Returns [`Error::ContactUnverified`] for a missing pin and
    /// [`Error::ContactKeyChanged`] while a change warning is unresolved.
    ///
    /// #### Arguments
    ///
    /// * `name` - Local name of the contact
    ///
    /// #### Errors
    ///
    /// * `Error::ContactUnverified` if there is no stored pin
    /// * `Error::ContactKeyChanged` if a warning is unresolved
    /// * `Error::Database` if the contact record cannot be read
    pub fn verified_contact_key(&self, name: &str) -> Result<Vec<u8>> {
        trusted_key(&self.connection, name)
    }

    /// ### Record an independently verified contact key
    ///
    /// Compare the fingerprint through a trusted channel first. This clears any change
    /// warning . A different verified key retires an active conversation with that
    /// contact.
    ///
    /// #### Arguments
    ///
    /// * `name` - Local contact name
    /// * `public_key` - Independently verified 32-byte signing key
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactNameRequired`] or [`Error::InvalidContactKey`] if the name or key is invalid
    /// * [`Error::OwnContactKey`] if the key belongs to this profile
    /// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if the old
    ///   conversation cannot be loaded for retirement because required MLS state is missing
    /// * [`Error::Database`] or [`Error::OpenMls`] if reading or updating storage fails
    pub fn verify_contact(&mut self, name: &str, public_key: &[u8]) -> Result<()> {
        self.save_contact(name, public_key, None)
    }

    /// ### Replace a contact's address only when explicitly replacing the identity
    ///
    /// #### Arguments
    ///
    /// * `name` - Local contact name
    /// * `public_key` - Independently verified signing key
    /// * `mailbox` - Address from the signed invitation, if available
    ///
    /// #### Errors
    ///
    /// * Contact validation, conversation retirement or database failures from [`Self::verify_contact`]
    /// * [`Error::MailboxChanged`] if the existing key has a different address
    fn save_contact(&mut self, name: &str, public_key: &[u8], mailbox: Option<MailboxAddress>) -> Result<()> {
        check_contact_input(name, public_key)?;
        if public_key == self.contact_key()? {
            return Err(Error::OwnContactKey);
        }
        self.update(|db| {
            if contact_record(db, name)?.is_some_and(|(pinned, _)| pinned != public_key)
                && conversation_contact(db)?.as_deref() == Some(name)
            {
                load_client(db)?.forget_group()?;
                db.execute("UPDATE profile SET group_id = NULL, contact_name = NULL WHERE singleton = 1", [])?;
            }
            db.execute(
                "INSERT INTO contacts (name, public_key, needs_verification) VALUES (?1, ?2, 0)
                 ON CONFLICT(name) DO UPDATE SET mailbox = CASE WHEN public_key = excluded.public_key THEN mailbox END,
                                                public_key = excluded.public_key,
                                                needs_verification = 0",
                params![name, public_key],
            )?;
            if let Some(address) = mailbox {
                remember_mailbox(db, name, address)?;
            }
            Ok(())
        })
    }

    /// ### Check a candidate key against the stored contact pin
    ///
    /// A mismatch stores a warning without changing the pin. A matching old pin does not
    /// clear that warning; the caller  must explicitly verify a key.
    ///
    /// #### Arguments
    ///
    /// * `name` - Local contact name
    /// * `public_key` - Candidate 32-byte signing key
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactNameRequired`] or [`Error::InvalidContactKey`] if the name or key is invalid
    /// * [`Error::Database`] if the pin or warning state cannot be read or updated
    pub fn check_contact_key(&mut self, name: &str, public_key: &[u8]) -> Result<ContactStatus> {
        check_contact_input(name, public_key)?;
        self.update(|db| check_key(db, name, public_key))
    }
}

/// ### Validate a contact name and signing key
///
/// #### Arguments
///
/// * `name` - Ccontact name
/// * `public_key` - Candidate signing key
///
/// #### Errors
///
/// * [`Error::ContactNameRequired`] if the name is not a nice name, like craig, or doesnt exist
/// * [`Error::InvalidContactKey`] if the key is not 32 bytes
fn check_contact_input(name: &str, public_key: &[u8]) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::ContactNameRequired);
    }
    check_key_length(public_key)
}

/// ### Check the length of an Ed25519 public key
///
/// #### Arguments
///
/// * `key` - Candidate public key
///
/// #### Errors
///
/// * [`Error::InvalidContactKey`] if the key is not 32 bytes
fn check_key_length(key: &[u8]) -> Result<()> {
    if key.len() != 32 {
        return Err(Error::InvalidContactKey);
    }
    Ok(())
}

/// ### Look up a contact pin and its warning state, Ooooo
///
/// #### Arguments
///
/// * `db` - Connection containing contact records
/// * `name` - Local contact name
///
/// #### Errors
///
/// * [`Error::Database`] if the contact record cannot be read
fn contact_record(db: &Connection, name: &str) -> Result<Option<(Vec<u8>, bool)>> {
    Ok(db
        .query_row("SELECT public_key, needs_verification FROM contacts WHERE name = ?1", [name], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?)
}

/// ### Compare a candidate key with the stored pin
///
/// #### Arguments
///
/// * `db` - Connection containing contact records
/// * `name` - Local contact name
/// * `candidate` - Signing key to compare
///
/// #### Errors
///
/// * [`Error::Database`] if the contact record cannot be read or its warning cannot be stored
pub(super) fn check_key(db: &Connection, name: &str, candidate: &[u8]) -> Result<ContactStatus> {
    let Some((pinned, blocked)) = contact_record(db, name)? else {
        return Ok(ContactStatus::Unverified);
    };
    if blocked {
        return Ok(ContactStatus::KeyChanged);
    }
    if pinned != candidate {
        db.execute("UPDATE contacts SET needs_verification = 1 WHERE name = ?1", [name])?;
        return Ok(ContactStatus::KeyChanged);
    }
    Ok(ContactStatus::Verified)
}

/// ### Read a verified contact key
///
/// #### Arguments
///
/// * `db` - Connection containing contact records
/// * `name` - Local contact name
///
/// #### Errors
///
/// * [`Error::ContactUnverified`] if the contact has no verified key
/// * [`Error::ContactKeyChanged`] if the contact has an unresolved key change
/// * [`Error::Database`] if the contact record cannot be read
pub(super) fn trusted_key(db: &Connection, name: &str) -> Result<Vec<u8>> {
    match contact_record(db, name)? {
        Some((key, false)) => Ok(key),
        Some((_, true)) => Err(Error::ContactKeyChanged),
        None => Err(Error::ContactUnverified),
    }
}
