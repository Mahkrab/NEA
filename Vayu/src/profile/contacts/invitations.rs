//! Associate signed mailbox addresses with independently verified contact keys.

use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, Result, invitation::Invitation};
use super::{Profile, ContactStatus, MailboxAddress, check_key, check_contact_input};

/// ### Check a contact's signed invitation before saving the mailbox
impl Profile {
    /// ### Look up a verified contact's mailbox, do not get trapped inside, it is small
    ///
    /// A contact verified with just a signing key needs a certified fresh invitation before
    /// an address is available.
    ///
    /// #### Arguments
    ///
    /// * `name` - Local contact name
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactUnverified`] if the name has no saved key
    /// * [`Error::ContactKeyChanged`] if a key change is unresolved
    /// * [`Error::InvalidMailboxAddress`] if the saved mailbox key is invalid
    /// * [`Error::Database`] if the contact cannot be read
    pub fn contact_mailbox(&self, name: &str) -> Result<Option<MailboxAddress>> {
        contact_mailbox(&self.connection, name)
    }

    /// ### Check an invitation and learn the mailbox of an already verified contact
    ///
    /// A changed identity saves a warning without replacing either key.
    ///
    /// #### Arguments
    ///
    /// * `name` - Local contact name
    /// * `invitation` - Validated package containing both public keys
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactNameRequired`] if the name is blank
    /// * [`Error::OwnContactKey`] if the invitation belongs to this profile
    /// * [`Error::InvalidMailboxAddress`] if the saved mailbox is malformed
    /// * [`Error::MailboxChanged`] if the same identity advertises another address
    /// * [`Error::Database`] if the contact cannot be checked or updated
    pub fn check_invitation(&mut self, name: &str, invitation: &Invitation) -> Result<ContactStatus> {
        let key = invitation.public_key();
        check_contact_input(name, key)?;
        if key == self.contact_key()? {
            return Err(Error::OwnContactKey);
        }
        self.update(|db| {
            let status = check_key(db, name, key)?;
            if status == ContactStatus::Verified {
                remember_mailbox(db, name, invitation.mailbox_address())?;
            }
            Ok(status)
        })
    }

    /// ### Save the verified identity and its signed mailbox address together
    ///
    /// Compare the signing key fingerprint through a trusted channel first.
    ///
    /// #### Arguments
    ///
    /// * `name` - Local contact name
    /// * `invitation` - Invitation whose fingerprint the user confirmed
    ///
    /// #### Errors
    ///
    /// * [`Error::MailboxChanged`] if the same identity advertises another address
    /// * [`Error::InvalidMailboxAddress`] if the saved mailbox is malformed
    /// * Errors from [`Self::verify_contact`] if verification or storage fails
    pub fn verify_invitation(&mut self, name: &str, invitation: &Invitation) -> Result<()> {
        self.save_contact(name, invitation.public_key(), Some(invitation.mailbox_address()))
    }
}

/// ### Read the mailbox and verification state in one database snapshot
///
/// #### Arguments
///
/// * `db` - Profile connection or current transaction
/// * `name` - Local contact name
///
/// #### Errors
///
/// * The trust, address and database errors from [`Profile::contact_mailbox`]
pub(in crate::profile) fn contact_mailbox(db: &Connection, name: &str) -> Result<Option<MailboxAddress>> {
    let record = db
        .query_row("SELECT mailbox, needs_verification FROM contacts WHERE name = ?1", [name], |row| {
            Ok((row.get::<_, Option<Vec<u8>>>(0)?, row.get::<_, bool>(1)?))
        })
        .optional()?;
    match record {
        None => Err(Error::ContactUnverified),
        Some((_, true)) => Err(Error::ContactKeyChanged),
        Some((bytes, false)) => bytes.as_deref().map(MailboxAddress::parse).transpose(),
    }
}

/// ### Pin the first signed address for a verified key
///
/// #### Arguments
///
/// * `db` - Transaction that verified the signing key
/// * `name` - Local contact name
/// * `address` - Mailbox signed by the verified key
///
/// #### Errors
///
/// * [`Error::MailboxChanged`] if a different address is already saved
/// * Trust, address or database errors if reading or saving the contact fails
pub(in crate::profile) fn remember_mailbox(db: &Connection, name: &str, address: MailboxAddress) -> Result<()> {
    match contact_mailbox(db, name)? {
        Some(saved) if saved != address => return Err(Error::MailboxChanged),
        Some(_) => {}
        None => {
            db.execute("UPDATE contacts SET mailbox = ?1 WHERE name = ?2", params![address.as_bytes(), name])?;
        }
    }
    Ok(())
}
