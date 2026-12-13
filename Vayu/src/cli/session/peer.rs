//! A saved chat can use its verified mailbox without a fresh MLS key package.

use vayu::{
    Error, Result,
    invitation::Invitation,
    profile::{Profile, MailboxAddress},
};

/// ### Contact selected by reopening a chat or by running `/add`
pub(super) enum Peer {
    /// The profile already holds the MLS group for this local contact.
    Saved(String),
    /// A verified invitation supplies the package for setting up a new group.
    Invited(String, Invitation),
}

impl Peer {
    /// ### Resolve the selected mailbox again before each send
    ///
    /// A change warning can be recorded after startup, even if the user cancels
    /// the fingerprint prompt. The saved name alone never authorises a send.
    ///
    /// #### Arguments
    ///
    /// * `profile` - Unlocked profile containing the current contact pins
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactUnverified`] if no key is saved
    /// * [`Error::ContactKeyChanged`] if a warning is pending or an invitation no longer matches
    /// * [`Error::InvalidMailboxAddress`] if the address is missing, invalid or our own
    /// * [`Error::MailboxChanged`] if the invitation differs from the saved address
    /// * [`Error::Database`] if the contact cannot be read
    pub(super) fn destination(&self, profile: &Profile) -> Result<(&str, MailboxAddress)> {
        let name = match self {
            Self::Saved(name) | Self::Invited(name, _) => name,
        };
        let mailbox = profile.contact_mailbox(name)?.ok_or(Error::InvalidMailboxAddress)?;
        if mailbox == profile.mailbox_address() {
            return Err(Error::InvalidMailboxAddress);
        }
        if let Self::Invited(_, invitation) = self {
            if profile.verified_contact_key(name)? != invitation.public_key() {
                return Err(Error::ContactKeyChanged);
            }
            if mailbox != invitation.mailbox_address() {
                return Err(Error::MailboxChanged);
            }
        }
        Ok((name, mailbox))
    }

    /// ### Require a verified invitation for conversation setup
    ///
    /// #### Arguments
    ///
    /// * `profile` - Unlocked profile used to verify the selected contact
    ///
    /// #### Errors
    ///
    /// * [`Error::ConversationAlreadyExists`] if the conversation has already resumed
    /// * Contact, mailbox and database errors from [`Self::destination`]
    pub(super) fn invitation(&self, profile: &Profile) -> Result<(&str, &Invitation)> {
        let (name, _) = self.destination(profile)?;
        match self {
            Self::Invited(_, invitation) => Ok((name, invitation)),
            Self::Saved(_) => Err(Error::ConversationAlreadyExists),
        }
    }
}
