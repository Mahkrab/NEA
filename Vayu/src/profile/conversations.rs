//! Each verified contact has at most one group. Only the selected group is mirrored
//! in the profile row for foreground operations and reopening the last chat.

use rusqlite::{Connection, OptionalExtension};

use super::{Profile, Provider, Client, Error, Result, contacts};

/// ### Load the named group or just the identity for a new chat
///
/// * `db` - Current transaction
/// * `name` - Local contact or None to load just the signing identity
///
/// #### Errors
///
/// * Database, signing key or MLS errors if the stored state cannot be loaded
pub(super) fn load<'a>(db: &'a Connection, name: Option<&str>) -> Result<Client<Provider<'a>>> {
    let (identifier, key, group): (Vec<u8>, Vec<u8>, Option<Vec<u8>>) = db.query_row(
        "SELECT identifier, public_key, (SELECT group_id FROM conversations WHERE name = ?1) FROM profile",
        [name],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Client::load(Provider::new(db), identifier, &key, group.as_deref())
}

/// ### Retire only the affected group and its deliveries
///
/// * `db` - Transaction replacing a key or removing a chat
/// * `name` - Contact whose group is no longer usable
///
/// #### Errors
///
/// * MLS or storage failures roll back the removal
pub(super) fn remove(db: &Connection, name: &str) -> Result<()> {
    let mut client = load(db, Some(name))?;
    if client.group_id().is_some() {
        client.forget_group()?;
        db.execute("DELETE FROM conversations WHERE name = ?1", [name])?;
        db.execute("UPDATE profile SET group_id = NULL, contact_name = NULL WHERE contact_name = ?1", [name])?;
    }
    Ok(())
}

/// ### Use the unauthenticated group ID only to locate a candidate for MLS verification
///
/// * `db` - Current transaction
/// * `bytes` - Encoded application message
///
/// #### Errors
///
/// * Malformed messages, unknown groups and untrusted contacts cannot be routed
pub(super) fn route(db: &Connection, bytes: &[u8]) -> Result<String> {
    use openmls::prelude::{MlsMessageIn, tls_codec::Deserialize};
    let message = MlsMessageIn::tls_deserialize_exact(bytes)
        .map_err(|error| Error::openmls("decode the received message", error))?
        .try_into_protocol_message()
        .map_err(|_| Error::ExpectedApplicationMessage)?;
    let name: String = db
        .query_row("SELECT name FROM conversations WHERE group_id = ?1", [message.group_id().as_slice()], |row| {
            row.get(0)
        })
        .optional()?
        .ok_or(Error::NoActiveConversation)?;
    contacts::trusted_key(db, &name)?;
    Ok(name)
}

impl Profile {
    /// ### Accept a Welcome for a verified pending invitation, even in the background
    ///
    /// * `welcome` - Encoded MLS Welcome
    /// * `pending` - Local contacts verified in this session and awaiting setup
    /// * `selected` - Contact currently visible in the interface
    ///
    /// #### Errors
    ///
    /// * [`Error::WelcomeConversationMismatch`] for an unknown or ambiguous sender
    /// * Trust, MLS or database failures roll back the one-time package consumption
    pub fn join_pending(&mut self, welcome: &[u8], pending: &[String], selected: Option<&str>) -> Result<String> {
        self.update(|db| {
            // Only the authenticated sender can identify which new chat to bind.
            let mut client = load(db, None)?;
            let name = client.join_matching(welcome, |key| {
                let mut matching =
                    db.prepare("SELECT name FROM contacts WHERE public_key = ?1 AND needs_verification = 0")?;
                let mut names = matching.query_map([key], |row| row.get::<_, String>(0))?;
                let mut found = None;
                for row in &mut names {
                    let name = row?;
                    if pending.contains(&name) && found.replace(name).is_some() {
                        return Err(Error::WelcomeConversationMismatch);
                    }
                }
                found.ok_or(Error::WelcomeConversationMismatch)
            })?;
            let group = client.group_id().ok_or(Error::NoActiveConversation)?;
            if Some(name.as_str()) == selected {
                super::bind_conversation(db, &name, &client)?;
            } else {
                db.execute("INSERT INTO conversations VALUES (?1, ?2)", rusqlite::params![name, group])?;
            }
            Ok(name)
        })
    }

    /// ### List chats independently of saved contacts awaiting an invitation
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the chat index cannot be read
    pub fn conversations(&self) -> Result<Vec<String>> {
        let mut query = self.connection.prepare("SELECT name FROM conversations ORDER BY name")?;
        Ok(query.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// ### Select a saved conversation without advancing either ratchet
    ///
    /// * `name` - Verified local contact
    ///
    /// #### Errors
    ///
    /// * [`Error::NoActiveConversation`] if this contact has no group
    /// * Trust or storage failures leave the previous selection intact
    pub fn select_conversation(&mut self, name: &str) -> Result<()> {
        self.update(|db| {
            contacts::trusted_key(db, name)?;
            let client = load(db, Some(name))?;
            let group = client.group_id().ok_or(Error::NoActiveConversation)?;
            db.execute("UPDATE profile SET group_id = ?1, contact_name = ?2", rusqlite::params![group, name])?;
            Ok(())
        })
    }
}
