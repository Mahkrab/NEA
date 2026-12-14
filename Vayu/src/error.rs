//! Failures reported by client, contact, profile and relay operations.

use std::{error::Error as StdError, fmt, io, str::Utf8Error};

/// ### Vayu operation failure
#[non_exhaustive]
pub enum Error {
    /// The platform did not supply a user data directory.
    DefaultProfileUnavailable,
    /// The passphrase was empty or contained a NUL byte.
    InvalidPassphrase,
    /// A file already exists at the profile's destination.
    ProfileAlreadyExists,
    /// The SQLite library does not provide SQLCipher.
    SqlCipherUnavailable,
    /// The database could not apply the passphrase. The key statement can contain secrets, Oooo.
    ProfileKeySetupFailed,
    /// SQLite could not open the profile file.
    ProfileOpen(rusqlite::Error),
    /// The first read failed. The passphrase may be wrong or the file unreadable.
    ProfileUnlock(rusqlite::Error),
    /// The database schema version is unsupported.
    UnsupportedProfile,
    /// OpenMLS could not find or read the profile's private signing key.
    SigningKeyUnavailable,
    /// The saved mailbox key pair is missing or inconsistent.
    MailboxKeyUnavailable,
    /// The signed key package has no usable mailbox address.
    InvalidMailboxAddress,
    /// A verified signing key has advertised a different mailbox.
    MailboxChanged,
    /// The profile records a conversation whose MLS state is incomplete.
    IncompleteConversation,
    /// A contact name was empty or consisted only of whitespace.
    ContactNameRequired,
    /// The contact key did not have the required Ed25519 public key length.
    InvalidContactKey,
    /// The contact key belongs to the current profile.
    OwnContactKey,
    /// The public invitation has invalid encoding, fields or version.
    InvalidInvitation,
    /// The invitation identity does not match the signed key package.
    InvitationIdentityMismatch,
    /// No verified key is stored for the selected contact.
    ContactUnverified,
    /// The contact key differs from the pin or a previous change still needs verification.
    ContactKeyChanged,
    /// The profile already has its one active conversation.
    ConversationAlreadyExists,
    /// An active conversation is required for this operation.
    NoActiveConversation,
    /// The package uses a different cipher suite from Vayu's.
    UnsupportedKeyPackageCipherSuite,
    /// The decoded MLS message is not a Welcome.
    ExpectedWelcome,
    /// The Welcome's cipher suite, membership or sender failed Vayu's checks.
    WelcomeConversationMismatch,
    /// The message is not an encrypted MLS application message.
    ExpectedApplicationMessage,
    /// Authenticated plaintext is not UTF-8. Only the decoding location is retained.
    InvalidMessageText(Utf8Error),
    /// The hostname is not a valid v3 onion address.
    InvalidOnionAddress,
    /// The requested relay differs from the one chosen for this profile.
    RelayChanged,
    /// No connection could be made to the local SOCKS listener.
    TorUnavailable(io::Error),
    /// The proxy connection failed during negotiation.
    TorIo(io::Error),
    /// The proxy did not speak the expected SOCKS5 protocol.
    InvalidTorReply,
    /// The proxy refused the request to open an onion connection.
    TorRejected,
    /// A relay socket or worker operation failed.
    RelayIo(io::Error),
    /// The relay rejected the mailbox proof.
    RelayAuthenticationFailed,
    /// Another connection has already proved ownership of this mailbox.
    MailboxInUse,
    /// The relay frame was truncated, malformed or used an unsupported version or kind.
    InvalidRelayFrame,
    /// The declared or outgoing payload exceeds the relay limit.
    RelayFrameTooLarge,
    /// The mailbox owner is offline or the relay could not write to their socket.
    RelayRecipientDisconnected,
    /// A submission could not reserve a mailbox or relay queue slot.
    RelayQueueFull,
    /// The profile already has the maximum number of unconfirmed messages.
    OutboxFull,
    /// The filesystem operation failed.
    Io(io::Error),
    /// An operation on the profile database failed.
    Database(rusqlite::Error),
    /// An OpenMLS operation failed. The cause type depends on the operation and provider.
    OpenMls {
        /// Fixed description of the operation, with no user input.
        operation: &'static str,
        /// Underlying protocol, cryptographic or provider error.
        source: Box<dyn StdError + Send + Sync>,
    },
}

impl Error {
    /// ### Attach operation context to an OpenMLS error
    ///
    /// #### Arguments
    ///
    /// * `operation` - Description for the user with no request or profile data
    /// * `source` - Original failure for diagnostic use
    pub(crate) fn openmls(operation: &'static str, source: impl StdError + Send + Sync + 'static) -> Self {
        Self::OpenMls { operation, source: Box::new(source) }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::DefaultProfileUnavailable => "No default profile directory",
            Self::InvalidPassphrase => "A profile passphrase must be non-empty and contain no NUL bytes",
            Self::ProfileAlreadyExists => "A profile file already exists at this location",
            Self::SqlCipherUnavailable => "SQLCipher is required to use a Vayu profile",
            Self::ProfileKeySetupFailed => "Could not set the profile passphrase",
            Self::ProfileOpen(_) => "Could not open the profile database",
            Self::ProfileUnlock(_) => "Could not unlock the profile. Check its passphrase and file",
            Self::UnsupportedProfile => "The file does not contain a supported Vayu profile",
            Self::SigningKeyUnavailable => "The profile signing key is missing or unreadable",
            Self::MailboxKeyUnavailable => "The profile mailbox key is missing or unreadable",
            Self::InvalidMailboxAddress => "Invalid or missing mailbox address. Ask for a fresh invitation",
            Self::MailboxChanged => "The mailbox for this verified key has changed. The saved address was kept",
            Self::IncompleteConversation => "The profile conversation is incomplete",
            Self::ContactNameRequired => "A contact needs a local name",
            Self::InvalidContactKey => "Expected a 32-byte Ed25519 public key",
            Self::OwnContactKey => "A contact must have a different key from this profile",
            Self::InvalidInvitation => "Invalid contact invitation",
            Self::InvitationIdentityMismatch => "Invitation identity does not match its signed key package",
            Self::ContactUnverified => "Contact key has not been verified",
            Self::ContactKeyChanged => "Contact key has changed and needs verification",
            Self::ConversationAlreadyExists => "The client already has a conversation",
            Self::NoActiveConversation => "No active conversation",
            Self::UnsupportedKeyPackageCipherSuite => "The key package uses an unsupported cipher suite",
            Self::ExpectedWelcome => "Expected an MLS Welcome, :(",
            Self::WelcomeConversationMismatch => "The Welcome does not match the expected conversation",
            Self::ExpectedApplicationMessage => "Expected an encrypted application message",
            Self::InvalidMessageText(_) => "The message text is not valid UTF-8, must be gobbledeegook",
            Self::InvalidOnionAddress => "Invalid v3 onion address. Check the full hostname with the relay operator",
            Self::RelayChanged => "This profile uses a different relay. Use a separate profile for another relay",
            Self::TorUnavailable(_) => {
                "Cannot reach the local Tor proxy. Start Tor or check --socks-port (default 9050)"
            }
            Self::TorIo(_) => "Tor timed out or the connection to the proxy was interrupted. Try again",
            Self::InvalidTorReply => "Unexpected response from the local Tor proxy",
            Self::TorRejected => "Tor could not open the tasty onion service. Check the address and relay",
            Self::RelayIo(_) => "A relay connection operation failed",
            Self::RelayAuthenticationFailed => "The relay rejected the mailbox login",
            Self::MailboxInUse => "This mailbox is already connected. Close the other session and try again",
            Self::InvalidRelayFrame => "Invalid relay frame",
            Self::RelayFrameTooLarge => "Relay frame exceeds the size limit",
            Self::RelayRecipientDisconnected => "The recipient is unavailable on the relay",
            Self::OutboxFull => "Too many messages awaiting confirmation. Message not sent.",
            Self::RelayQueueFull => "The relay queue is full. Message not accepted.",
            Self::Io(_) => "A Vayu file operation failed",
            Self::Database(_) => "A profile database operation failed",
            Self::OpenMls { operation, .. } => return write!(f, "Could not {operation}"),
        };
        f.write_str(message)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Error")
            .field("message", &format_args!("{self}"))
            .finish_non_exhaustive()
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Database(source) | Self::ProfileOpen(source) | Self::ProfileUnlock(source) => Some(source),
            Self::InvalidMessageText(source) => Some(source),
            Self::Io(source) | Self::TorUnavailable(source) | Self::TorIo(source) | Self::RelayIo(source) => {
                Some(source)
            }
            Self::OpenMls { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self::Io(source)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(source: rusqlite::Error) -> Self {
        Self::Database(source)
    }
}
