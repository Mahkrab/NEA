//! Keep the relay choice beside the mailbox it belongs to inside SQLCipher.

use rusqlite::Connection;

use super::Profile;
use crate::{Error, Result, relay::OnionAddress};

/// ### The route chosen on the first successful login
///
/// Local ports can change between tests. A remote mailbox stays with its
/// original onion service, including when the user resets a conversation.
#[derive(PartialEq, Eq)]
pub enum RelayRoute {
    /// Local testing always requires an explicit port.
    Local,
    /// The full checked hostname is kept out of diagnostic output.
    Tor(OnionAddress),
}

/// ### Read and revalidate the stored choice before any connection
///
/// #### Arguments
///
/// * `connection` - Unlocked profile or migration transaction
///
/// #### Errors
///
/// * [`Error::Database`] if the setting cannot be read
/// * [`Error::InvalidOnionAddress`] for an empty or malformed saved hostname
pub(super) fn load(connection: &Connection) -> Result<Option<RelayRoute>> {
    let value: String = connection.query_row("SELECT relay FROM profile WHERE singleton = 1", [], |row| row.get(0))?;
    match value.as_str() {
        "unset" => Ok(None),
        "local" => Ok(Some(RelayRoute::Local)),
        _ => Ok(Some(RelayRoute::Tor(value.parse()?))),
    }
}

impl Profile {
    /// ### Read the relay choice, returning `None` until the first successful login
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] or [`Error::InvalidOnionAddress`] if the saved choice is unreadable
    pub fn relay_route(&self) -> Result<Option<RelayRoute>> {
        load(&self.connection)
    }

    /// ### Refuse to move an existing mailbox to another relay
    ///
    /// #### Arguments
    ///
    /// * `route` - Destination selected for this login
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayChanged`] for a different route or hostname
    /// * Errors from [`Self::relay_route`] if the stored choice is damaged
    pub(crate) fn check_route(&self, route: &RelayRoute) -> Result<()> {
        if self.relay_route()?.is_some_and(|saved| saved != *route) {
            return Err(Error::RelayChanged);
        }
        Ok(())
    }

    /// ### Save a working route before the session can retry pending messages
    ///
    /// #### Arguments
    ///
    /// * `route` - Destination that accepted this mailbox's proof
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the write fails
    /// * [`Error::RelayChanged`] if another session chose a different relay first
    /// * [`Error::InvalidOnionAddress`] for a damaged saved address
    pub(crate) fn remember_route(&self, route: &RelayRoute) -> Result<()> {
        let value = match route {
            RelayRoute::Local => "local",
            RelayRoute::Tor(address) => address.hostname(),
        };
        // Never overwrite a choice made while Tor was opening the circuit.
        let saved = self
            .connection
            .execute("UPDATE profile SET relay = ?1 WHERE singleton = 1 AND relay = 'unset'", [value])?;
        if saved == 0 && self.relay_route()?.as_ref() != Some(route) {
            return Err(Error::RelayChanged);
        }
        Ok(())
    }
}
