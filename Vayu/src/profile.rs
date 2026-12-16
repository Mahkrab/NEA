//! Passphrase protected profiles for one client and its MLS conversations.
//!
//! Each operation uses the unlocked profiles database. Callers must verify
//! contact fingerprints through an authenticated channel independent of the
//! source of a candidate key.

#[cfg(all(test, feature = "sqlcipher"))]
#[path = "../tests/unit/profile.rs"]
mod tests;

mod contacts;
mod conversations;
mod delivery;
mod mailbox;
mod route;
mod store;

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use rusqlite::{Connection, TransactionBehavior, params};
use tempfile::NamedTempFile;

use crate::{Error, Result, client::Client};
use store::Provider;

pub use contacts::{ContactStatus, fingerprint};
pub use route::RelayRoute;
pub use mailbox::MailboxAddress;
pub use delivery::PendingMessage;

/// ### File name of the encrypted profile database
const DATABASE_NAME: &str = "profile.db";

/// ### Unlocked profile
///
/// Contains the identity, verified contacts and MLS state.
///
/// Drop the profile to close the database. Passphrases are supplied by the
/// caller.
pub struct Profile {
    connection: Connection,
    mailbox: MailboxAddress,
}

/// ### Manage an unlocked profile and its conversation
impl Profile {
    /// ### Find the default profile directory
    ///
    /// An explicitly selected directory can be used for another identity.
    ///
    /// #### Errors
    ///
    /// * [`Error::DefaultProfileUnavailable`] if the platform does not supply a user data directory
    pub fn default_directory() -> Result<PathBuf> {
        let dirs = ProjectDirs::from("", "", "vayu").ok_or(Error::DefaultProfileUnavailable)?;
        Ok(dirs.data_local_dir().join("profile"))
    }

    /// ### Check whether the selected directory contains a profile file
    ///
    /// A damaged file still counts as an existing profile. Returns [`Error::Io`]
    /// if the path cannot be inspected.
    ///
    /// #### Arguments
    ///
    /// * `directory` - Directory to inspect for the profile file
    pub fn exists(directory: &Path) -> Result<bool> {
        match fs::symlink_metadata(directory.join(DATABASE_NAME)) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// ### Create and uncock a profile
    ///
    /// An existing profile is never overwritten.
    ///
    /// #### Arguments, well let me think...
    ///
    /// * `directory` - Directory in which to create the profile
    /// * `passphrase` - Non-empty passphrase used to protect the database
    ///
    /// #### Errors
    ///
    /// * [`Error::ProfileAlreadyExists`] if the destination already contains a file
    /// * [`Error::Io`] if the directory or temporary file cannot be created or published
    /// * [`Error::Database`] or [`Error::OpenMls`] if schema or identity initialisation fails
    /// * Errors from [`Self::open`] if keying or reopening the encrypted database fails
    pub fn create(directory: &Path, passphrase: &str) -> Result<Self> {
        fs::create_dir_all(directory)?;
        let database = NamedTempFile::new_in(directory)?;
        {
            let mut connection = store::connect(database.path(), passphrase)?;
            store::initialise(&mut connection)?;
            let tx = connection.transaction()?;
            let client = Client::create(Provider::new(&tx))?;
            tx.execute(
                "INSERT INTO profile (singleton, identifier, public_key) VALUES (1, ?1, ?2)",
                params![client.identifier(), client.contact_key()],
            )?;
            store::add_mailbox(&tx)?;
            store::upgrade(&tx)?;
            tx.commit()?;
            connection.close().map_err(|(_, error)| error)?;
        }
        database
            .persist_noclobber(directory.join(DATABASE_NAME))
            .map_err(|error| match error.error.kind() {
                ErrorKind::AlreadyExists => Error::ProfileAlreadyExists,
                _ => Error::Io(error.error),
            })?;
        Self::open(directory, passphrase)
    }

    /// ### Unlock an existing profile
    ///
    /// Upgrade older profiles and validate their saved route in the same transaction as the identity checks.
    ///
    /// #### Arguments
    ///
    /// * `directory` - Directory containing the profile database
    /// * `passphrase` - Passphrase used when the profile was created
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidPassphrase`] if the passphrase is empty or contains a NUL byte
    /// * [`Error::ProfileOpen`] if the file is missing or cannot be opened
    /// * [`Error::SqlCipherUnavailable`] if encryption support is absent
    /// * [`Error::ProfileKeySetupFailed`] if SQLCipher cannot apply the passphrase
    /// * [`Error::ProfileUnlock`] if the passphrase is wrong or the database cannot be read
    /// * [`Error::UnsupportedProfile`] if the schema version is unsupported
    /// * [`Error::InvalidOnionAddress`] if the saved relay cannot be validated
    /// * [`Error::MailboxKeyUnavailable`] if a saved mailbox key is missing or inconsistent
    /// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if required
    ///   MLS records are missing or the signing key is unreadable
    /// * [`Error::Database`] or [`Error::OpenMls`] if a database or MLS operation fails
    pub fn open(directory: &Path, passphrase: &str) -> Result<Self> {
        let mut connection = store::connect(&directory.join(DATABASE_NAME), passphrase)?;
        let tx = connection.transaction()?;
        let needs_mailbox = store::needs_mailbox_upgrade(&tx)?;
        load_client(&tx)?;
        if needs_mailbox {
            store::add_mailbox(&tx)?;
        }
        let mailbox = mailbox::load(&tx)?;
        store::upgrade(&tx)?;
        route::load(&tx)?;
        delivery::expire(&tx)?;
        tx.commit()?;
        Ok(Self { connection, mailbox })
    }

    /// ### Return this profile's stable public mailbox address
    pub fn mailbox_address(&self) -> MailboxAddress {
        self.mailbox
    }

    /// ### Read the public signing key
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the profile database cannot return the key
    pub fn contact_key(&self) -> Result<Vec<u8>> {
        Ok(self
            .connection
            .query_row("SELECT public_key FROM profile WHERE singleton = 1", [], |row| row.get(0))?)
    }

    /// ### Read the opaque MLS credential identifier
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the profile database cannot return the identifier
    pub fn identifier(&self) -> Result<Vec<u8>> {
        Ok(self
            .connection
            .query_row("SELECT identifier FROM profile WHERE singleton = 1", [], |row| row.get(0))?)
    }

    /// ### Create a key package and store its private material
    ///
    /// #### Errors
    ///
    /// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if the
    ///   profile's MLS state is incomplete or its signing key is unreadable
    /// * [`Error::Database`] or [`Error::OpenMls`] if loading state, creating the package
    ///   or committing the transaction fails
    pub fn key_package(&mut self) -> Result<Vec<u8>> {
        let builder = self.mailbox.package_builder()?;
        self.update(|db| load_client(db)?.build_key_package(builder))
    }

    /// ### Invite a verified contact to a conversation
    ///
    /// A valid package with a different key blocks the contact until a key is
    /// independently verified again. Malformed packages leave contact records intact.
    ///
    /// #### Arguments
    ///
    /// * `contact` - Local name of the verified contact
    /// * `key_package` - Encoded package received from the contact
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactUnverified`] or [`Error::ContactKeyChanged`] if the contact is untrusted
    /// * [`Error::UnsupportedKeyPackageCipherSuite`] if the package uses another cipher suite
    /// * [`Error::InvalidMailboxAddress`] or [`Error::MailboxChanged`] for a missing, invalid or conflicting mailbox
    /// * [`Error::ConversationAlreadyExists`] if this contact already has a group
    /// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if stored MLS state is missing
    /// * [`Error::Database`] or [`Error::OpenMls`] if package validation, setup or storage fails
    pub fn invite(&mut self, contact: &str, key_package: &[u8]) -> Result<Vec<u8>> {
        self.invite_with(contact, key_package, Ok)
    }

    /// ### Create a Welcome and run an operation before committing the new group
    ///
    /// See [`Self::invite`] for validation and trust errors. An error from
    /// `forward` discards the new group. External effects of `forward` cannot
    /// be undone if the database commit fails.
    ///
    /// #### Arguments
    ///
    /// * `contact` - Local name of the verified contact
    /// * `key_package` - Encoded package from that contact
    /// * `forward` - Operation called with the Welcome before the transaction commits
    pub fn invite_with<T>(
        &mut self,
        contact: &str,
        key_package: &[u8],
        forward: impl FnOnce(Vec<u8>) -> Result<T>,
    ) -> Result<T> {
        self.update(|db| {
            let mut client = conversations::load(db, Some(contact))?;
            let package = client.validate_package(key_package)?;
            let key = package.leaf_node().signature_key().as_slice();
            // Commit a trust warning even though there is no Welcome.
            match contacts::check_key(db, contact, key)? {
                ContactStatus::Verified => {}
                ContactStatus::Unverified => return Ok(Err(Error::ContactUnverified)),
                ContactStatus::KeyChanged => return Ok(Err(Error::ContactKeyChanged)),
            }
            contacts::remember_mailbox(db, contact, MailboxAddress::from_package(&package)?)?;
            let welcome = client.invite_package(package)?;
            bind_conversation(db, contact, &client)?;
            Ok(Ok(forward(welcome)?))
        })?
    }

    /// ### Join a verified contact’s conversation
    ///
    /// A rejected Welcome rolls back any package consumption. An accepted Welcome
    /// consumes the private material for the one-time key package.
    ///
    /// #### Arguments
    ///
    /// * `contact` - Local name of the verified inviter
    /// * `welcome` - Encoded MLS Welcome
    ///
    /// #### Errors
    ///
    /// * [`Error::ContactUnverified`] or [`Error::ContactKeyChanged`] if the inviter is untrusted
    /// * [`Error::ConversationAlreadyExists`] if this contact already has a group
    /// * [`Error::ExpectedWelcome`] or [`Error::WelcomeConversationMismatch`] if the decoded
    ///   message is the wrong type or fails the expected membership or cipher suite checks
    /// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if stored MLS state is missing
    /// * [`Error::Database`] or [`Error::OpenMls`] if decoding, joining or storage fails
    pub fn join(&mut self, contact: &str, welcome: &[u8]) -> Result<()> {
        self.update(|db| {
            let key = contacts::trusted_key(db, contact)?;
            let mut client = conversations::load(db, Some(contact))?;
            client.join(welcome, &key)?;
            bind_conversation(db, contact, &client)
        })
    }

    /// ### Encrypt text for the verified contact
    ///
    /// #### Arguments
    ///
    /// * `text` - UTF-8 message to encrypt
    ///
    /// #### Errors
    ///
    /// * [`Error::NoActiveConversation`] if there is no active conversation
    /// * [`Error::ContactUnverified`] or [`Error::ContactKeyChanged`] if the contact is untrusted
    /// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if stored MLS state is missing
    /// * [`Error::Database`] or [`Error::OpenMls`] if encryption, encoding or storage fails
    pub fn encrypt(&mut self, text: &str) -> Result<Vec<u8>> {
        self.encrypt_message(None, text)
    }

    /// ### Encrypt only if the selected contact matches the active conversation
    ///
    /// Returns the errors from [`Self::encrypt`], with [`Error::NoActiveConversation`]
    /// also covering a conversation with a different contact.
    ///
    /// #### Arguments
    ///
    /// * `contact` - Local name expected for the active conversation
    /// * `text` - UTF-8 message to encrypt
    pub fn encrypt_for(&mut self, contact: &str, text: &str) -> Result<Vec<u8>> {
        self.encrypt_message(Some(contact), text)
    }

    /// ### Commit the ratchet before returning ciphertext to the caller
    ///
    /// #### Arguments
    ///
    /// * `contact` - Required active contact, or none to use the current conversation
    /// * `text` - UTF-8 message to encrypt
    ///
    /// #### Errors
    ///
    /// * The active conversation or contact is unavailable or untrusted
    /// * Encryption or database operations fail
    fn encrypt_message(&mut self, contact: Option<&str>, text: &str) -> Result<Vec<u8>> {
        self.update(|db| {
            let active = require_trusted_conversation(db)?;
            if contact.is_some_and(|contact| contact != active) {
                return Err(Error::NoActiveConversation);
            }
            load_client(db)?.encrypt(text)
        })
    }

    /// ### Read the local name bound to the active conversation, if any
    ///
    /// #### Errors
    ///
    /// * `Error::Database` if the profile record cannot be read
    pub fn conversation_contact(&self) -> Result<Option<String>> {
        conversation_contact(&self.connection)
    }

    /// ### Delete the local conversation while retaining the profile and contacts
    ///
    /// #### Errors
    ///
    /// * Stored MLS state cannot be loaded or deleted
    /// * The database update or commit fails
    pub fn forget_conversation(&mut self) -> Result<()> {
        self.update(|db| {
            let name = conversation_contact(db)?.ok_or(Error::NoActiveConversation)?;
            conversations::remove(db, &name)
        })
    }

    /// ### Authenticate and decrypt a received message
    ///
    /// The plaintext is returned only after the new MLS state has been committed.
    ///
    /// #### Arguments
    ///
    /// * `bytes` - Encoded MLS application message
    ///
    /// #### Errors
    ///
    /// * [`Error::NoActiveConversation`] if there is no active conversation
    /// * [`Error::ContactUnverified`] or [`Error::ContactKeyChanged`] if the contact is untrusted
    /// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if stored MLS state is missing
    /// * [`Error::ExpectedApplicationMessage`] or [`Error::InvalidMessageText`] if the decoded
    ///   message has the wrong type or its authenticated text is not UTF-8
    /// * [`Error::Database`] or [`Error::OpenMls`] if decoding, authentication, decryption or storage fails
    pub fn receive(&mut self, bytes: &[u8]) -> Result<String> {
        self.update(|db| {
            let name = conversations::route(db, bytes)?;
            conversations::load(db, Some(&name))?.receive(bytes)
        })
    }

    /// ### Run an operation in an immediate transaction
    ///
    /// #### Arguments
    ///
    /// * `operation` - Work performed against the transaction connection
    ///
    /// #### Errors
    ///
    /// * [`Error::Database`] if the transaction cannot start or commit
    /// * Any error returned by `operation`, with the transaction rolled back
    fn update<T>(&mut self, operation: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        // Reserve the write lock before reading the MLS state. An operation's
        // in-memory state is dropped on error, along with its uncommitted writes.
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let output = operation(&tx)?;
        tx.commit()?;
        Ok(output)
    }
}

/// ### Load the client from the profile database
///
/// #### Arguments
///
/// * `db` - Connection holding the profile and OpenMLS state
///
/// #### Errors
///
/// * [`Error::Database`] if the profile record cannot be read
/// * [`Error::SigningKeyUnavailable`] or [`Error::IncompleteConversation`] if stored MLS state is missing
/// * [`Error::OpenMls`] if loading the group fails
fn load_client(db: &Connection) -> Result<Client<Provider<'_>>> {
    let (identifier, key, group_id): (Vec<u8>, Vec<u8>, Option<Vec<u8>>) =
        db.query_row("SELECT identifier, public_key, group_id FROM profile WHERE singleton = 1", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    Client::load(Provider::new(db), identifier, &key, group_id.as_deref())
}

/// ### Record the contact and newly created group
///
/// #### Arguments
///
/// * `db` - Connection used for the update
/// * `contact` - Local contact name
/// * `client` - Client holding the active group
///
/// #### Errors
///
/// * [`Error::NoActiveConversation`] if the client has no group
/// * [`Error::Database`] if the stored conversation cannot be updated
fn bind_conversation(db: &Connection, contact: &str, client: &Client<Provider<'_>>) -> Result<()> {
    let group_id = client.group_id().ok_or(Error::NoActiveConversation)?;
    db.execute("INSERT INTO conversations VALUES (?1, ?2)", params![contact, group_id])?;
    db.execute("UPDATE profile SET group_id = ?1, contact_name = ?2 WHERE singleton = 1", params![group_id, contact])?;
    Ok(())
}

/// ### Read the active conversation contact
///
/// #### Arguments
///
/// * `db` - Connection containing the profile record
///
/// #### Errors
///
/// * [`Error::Database`] if the profile record cannot be read
fn conversation_contact(db: &Connection) -> Result<Option<String>> {
    Ok(db.query_row("SELECT contact_name FROM profile WHERE singleton = 1", [], |row| row.get(0))?)
}

/// ### Require an active conversation with a trusted contact
///
/// #### Arguments
///
/// * `db` - Connection containing the profile and contact records
///
/// #### Errors
///
/// * [`Error::NoActiveConversation`] if there is no active conversation
/// * [`Error::ContactUnverified`] or [`Error::ContactKeyChanged`] if the contact is untrusted
/// * [`Error::Database`] if the database cannot be read
fn require_trusted_conversation(db: &Connection) -> Result<String> {
    let contact = conversation_contact(db)?.ok_or(Error::NoActiveConversation)?;
    contacts::trusted_key(db, &contact)?;
    Ok(contact)
}
