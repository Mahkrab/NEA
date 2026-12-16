//! Keep unconfirmed ciphertext and processed identifiers inside the protected profile.

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    Error, Result,
    relay::{MessageId, Confirmation, MAILBOX_LIMIT, MAX_PAYLOAD_BYTES},
};
use super::{Profile, conversations, contacts, load_client, MailboxAddress, require_trusted_conversation};

/// ### One committed MLS message awaiting a signed confirmation
///
/// The number is local to this profile and is never sent to the relay.
pub struct PendingMessage {
    /// Number shown beside the submission and its eventual confirmation.
    pub number: i64,
    /// Original encrypted bytes used for every attempt.
    pub ciphertext: Vec<u8>,
}

/// ### Limit local retries and duplicate recognition to fourteen days
///
/// #### Arguments
///
/// * `db` - Encrypted profile transaction
///
/// #### Errors
///
/// * [`Error::Database`] if the old records cannot be removed
pub(super) fn expire(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM outbox WHERE created <= unixepoch() - 14 * 86400", [])?;
    db.execute("DELETE FROM received WHERE created <= unixepoch() - 14 * 86400", [])?;
    Ok(())
}

/// ### Check that the saved destination still belongs to the trusted conversation
///
/// #### Arguments
///
/// * `db` - Current profile transaction
/// * `name` - Contact selected for a new send, or none for a resumed conversation
/// * `recipient` - Destination selected by the client
///
/// #### Errors
///
/// * Conversation or trust errors if the saved contact is unavailable
/// * [`Error::MailboxChanged`] if the address no longer matches the pin
fn check_destination(db: &Connection, name: Option<&str>, recipient: MailboxAddress) -> Result<()> {
    let active = require_trusted_conversation(db)?;
    if name.is_some_and(|selected| selected != active) {
        return Err(Error::NoActiveConversation);
    }
    if contacts::contact_mailbox(db, &active)? != Some(recipient) {
        return Err(Error::MailboxChanged);
    }
    Ok(())
}

impl Profile {
    /// ### Save the original ciphertext in the same transaction as the MLS ratchet
    ///
    /// #### Arguments
    ///
    /// * `name` - Selected contact in the active conversation
    /// * `recipient` - Verified mailbox to which retries are restricted
    /// * `text` - Application text to encrypt once
    ///
    /// #### Errors
    ///
    /// * Conversation or contact errors if the selection is no longer trusted
    /// * [`Error::OutboxFull`] if too many messages are still unconfirmed
    /// * [`Error::RelayFrameTooLarge`] if the encrypted message cannot fit in a relay frame
    /// * Storage or encryption failures roll back both changes
    pub fn prepare_message(&mut self, name: &str, recipient: MailboxAddress, text: &str) -> Result<PendingMessage> {
        self.update(|db| {
            check_destination(db, Some(name), recipient)?;
            expire(db)?;
            let pending: usize = db.query_row("SELECT count(*) FROM outbox", [], |row| row.get(0))?;
            if pending >= MAILBOX_LIMIT {
                return Err(Error::OutboxFull);
            }
            let ciphertext = load_client(db)?.encrypt(text)?;
            if ciphertext.len() > MAX_PAYLOAD_BYTES {
                return Err(Error::RelayFrameTooLarge);
            }
            let id = MessageId::from_ciphertext(&ciphertext);
            db.execute(
                "INSERT INTO outbox(recipient, id, ciphertext, chat) VALUES (?1, ?2, ?3, ?4)",
                params![recipient.as_bytes(), id.0, ciphertext, name],
            )?;
            Ok(PendingMessage { number: db.last_insert_rowid(), ciphertext })
        })
    }

    /// ### Recover unconfirmed messages in their original submission order
    ///
    /// #### Arguments
    ///
    /// * `recipient` - Verified address of the resumed chat
    ///
    /// #### Errors
    ///
    /// * Contact, conversation or storage errors prevent automatic retries
    pub fn pending_messages(&mut self, recipient: MailboxAddress) -> Result<Vec<PendingMessage>> {
        let name = self.conversation_contact()?.ok_or(Error::NoActiveConversation)?;
        self.pending_for(&name, recipient)
    }

    /// ### Retry an existing chat without changing the visible conversation
    ///
    /// * `name` - Saved owner of the pending messages
    /// * `recipient` - Mailbox to check against the current pin
    ///
    /// #### Errors
    ///
    /// * Trust, mailbox or database errors prevent returning ciphertext
    pub fn pending_for(&mut self, name: &str, recipient: MailboxAddress) -> Result<Vec<PendingMessage>> {
        self.update(|db| {
            if contacts::contact_mailbox(db, name)? != Some(recipient) {
                return Err(Error::MailboxChanged);
            }
            expire(db)?;
            let mut query =
                db.prepare("SELECT number, ciphertext FROM outbox WHERE recipient = ?1 AND chat = ?2 ORDER BY number")?;
            let rows = query.query_map(params![recipient.as_bytes(), name], |row| {
                Ok(PendingMessage { number: row.get(0)?, ciphertext: row.get(1)? })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// ### Drop a new submission explicitly refused by the relay
    ///
    /// #### Arguments
    ///
    /// * `number` - Local message number, never taken from the network
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the pending row cannot be removed
    pub fn discard_rejected(&mut self, number: i64) -> Result<()> {
        self.connection.execute("DELETE FROM outbox WHERE number = ?1", [number])?;
        Ok(())
    }

    /// ### Match a verified signature to an outstanding message exactly once
    ///
    /// #### Arguments
    ///
    /// * `proof` - Recipient and message identifier checked by the relay reader
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the delivery status cannot be recorded
    pub fn confirm_delivery(&mut self, proof: Confirmation) -> Result<Option<i64>> {
        self.update(|db| {
            expire(db)?;
            Ok(db
                .query_row(
                    "DELETE FROM outbox WHERE recipient = ?1 AND id = ?2 RETURNING number",
                    params![proof.recipient.as_bytes(), proof.id.0],
                    |row| row.get(0),
                )
                .optional()?)
        })
    }

    /// ### Commit the duplicate check and MLS update together before displaying text
    ///
    /// #### Arguments
    ///
    /// * `id` - Locally calculated hash of the complete ciphertext
    /// * `ciphertext` - Original encrypted application bytes
    ///
    /// #### Errors
    ///
    /// * Contact, MLS or storage errors leave no new record to acknowledge
    pub(crate) fn receive_once(&mut self, id: MessageId, ciphertext: &[u8]) -> Result<(String, Option<String>)> {
        self.update(|db| {
            let name = conversations::route(db, ciphertext)?;
            expire(db)?;
            // Only exact copies of previously authenticated bytes can skip MLS.
            // A failed decryption rolls back this insert along with the ratchet.
            let inserted = db.execute(
                "INSERT INTO received(id, chat) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                params![id.0, name],
            )?;
            if inserted == 0 {
                return Ok((name, None));
            }
            let text = conversations::load(db, Some(&name))?.receive(ciphertext)?;
            Ok((name, Some(text)))
        })
    }
}
