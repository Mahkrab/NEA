//! Opens encrypted SQLite and connects the OpenMLS provider to it.

use std::{fmt, path::Path};

use openmls::prelude::OpenMlsProvider;
use openmls_rust_crypto::RustCrypto;
use openmls_sqlite_storage::{Codec, SqliteStorageProvider};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Serialize, de::DeserializeOwned};

use crate::{Error, Result};

/// ### Supported profile database schema version
const SCHEMA_VERSION: i64 = 5;

/// ### JSON codec for OpenMLS database values
#[derive(Default)]
pub(super) struct Json;

/// ### JSON failure with the category and position of the error
///
/// Serde's original message can quote a value from decrypted MLS state, who is serde? We'll never know.
#[derive(Debug)]
pub(super) struct JsonError {
    category: serde_json::error::Category,
    line: usize,
    column: usize,
}

impl From<serde_json::Error> for JsonError {
    fn from(error: serde_json::Error) -> Self {
        Self { category: error.classify(), line: error.line(), column: error.column() }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OpenMLS storage JSON error ({:?}) at line {}, column {}", self.category, self.line, self.column)
    }
}

impl std::error::Error for JsonError {}

/// ### Encode and decode stored OpenMLS values as JSON
impl Codec for Json {
    type Error = JsonError;

    /// ### Encode an OpenMLS storage value
    ///
    /// #### Errors
    ///
    /// * [`JsonError`] if the value cannot be serialised as JSON, who is JSON??
    fn to_vec<T: Serialize>(value: &T) -> std::result::Result<Vec<u8>, Self::Error> {
        serde_json::to_vec(value).map_err(JsonError::from)
    }

    /// ### Decode an OpenMLS storage value
    ///
    /// This function will make a pie appear from just a slice! Incredible.
    ///
    /// #### Errors
    ///
    /// * [`JsonError`] if the bytes are invalid JSON or do not match the requested type
    fn from_slice<T: DeserializeOwned>(bytes: &[u8]) -> std::result::Result<T, Self::Error> {
        serde_json::from_slice(bytes).map_err(JsonError::from)
    }
}

/// ### OpenMLS provider backed by the profile connection
///
/// Borrows the profile connection, including its active transaction.
pub(super) struct Provider<'a> {
    crypto: RustCrypto,
    storage: SqliteStorageProvider<Json, &'a Connection>,
}

/// ### Construct a provider for an existing connection
impl<'a> Provider<'a> {
    /// ### Create an OpenMLS provider for the current connection
    ///
    /// #### Arguments
    ///
    /// * `connection` - Connection shared with the profile transaction
    pub(super) fn new(connection: &'a Connection) -> Self {
        Self { crypto: RustCrypto::default(), storage: SqliteStorageProvider::new(connection) }
    }
}

/// ### Supply cryptography, randomness and shared storage to OpenMLS
impl<'a> OpenMlsProvider for Provider<'a> {
    type CryptoProvider = RustCrypto;
    type RandProvider = RustCrypto;
    type StorageProvider = SqliteStorageProvider<Json, &'a Connection>;

    fn crypto(&self) -> &Self::CryptoProvider {
        &self.crypto
    }

    fn rand(&self) -> &Self::RandProvider {
        &self.crypto
    }

    fn storage(&self) -> &Self::StorageProvider {
        &self.storage
    }
}

/// ### Open and unlock an encrypted database
///
/// #### Arguments
///
/// * `path` - Existing database file, which may be empty during creation
/// * `passphrase` - Non-empty passphrase without NUL bytes
///
/// #### Errors
///
/// * [`Error::InvalidPassphrase`] if the passphrase is empty or contains a NUL byte
/// * [`Error::ProfileOpen`] if SQLite cannot open the database file
/// * [`Error::SqlCipherUnavailable`] if encryption support is absent
/// * [`Error::ProfileKeySetupFailed`] if SQLCipher cannot apply the passphrase
/// * [`Error::ProfileUnlock`] if the first read fails
/// * [`Error::Database`] if probing the cipher version or applying connection settings fails
pub(super) fn connect(path: &Path, passphrase: &str) -> Result<Connection> {
    if passphrase.is_empty() || passphrase.contains('\0') {
        return Err(Error::InvalidPassphrase);
    }
    let connection =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(Error::ProfileOpen)?;
    let version: Option<String> = connection.query_row("PRAGMA cipher_version", [], |row| row.get(0)).optional()?;
    if version.is_none_or(|version| version.is_empty()) {
        return Err(Error::SqlCipherUnavailable);
    }

    connection
        .pragma_update(None, "key", format!("vayu:{passphrase}"))
        .map_err(|_| Error::ProfileKeySetupFailed)?;
    // SQLCipher derives and checks the key on the first page read.
    connection
        .query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
        .map_err(Error::ProfileUnlock)?;
    connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA temp_store = MEMORY;")?;
    Ok(connection)
}

/// ### Initialise the schema in a keyed database, interesting
///
/// #### Arguments
///
/// * `connection` - Unlocked connection to a new database
///
/// #### Errors
///
/// * [`Error::OpenMls`] if the provider migrations fail
/// * [`Error::Database`] if Vayu cannot create the profile tables
pub(super) fn initialise(connection: &mut Connection) -> Result<()> {
    SqliteStorageProvider::<Json, _>::new(&mut *connection)
        .run_migrations()
        .map_err(|error| Error::openmls("initialise OpenMLS storage", error))?;
    connection.execute_batch(
        "CREATE TABLE contacts (
            name TEXT PRIMARY KEY,
            public_key BLOB NOT NULL CHECK (length(public_key) = 32),
            needs_verification INTEGER NOT NULL CHECK (needs_verification IN (0, 1))
        ) STRICT;
        CREATE TABLE profile (
            singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
            identifier BLOB NOT NULL CHECK (length(identifier) = 16),
            public_key BLOB NOT NULL CHECK (length(public_key) = 32),
            group_id BLOB,
            contact_name TEXT REFERENCES contacts(name),
            CHECK ((group_id IS NULL) = (contact_name IS NULL))
        ) STRICT;",
    )?;
    Ok(())
}

/// ### Add a mailbox and mark the profile ready for the version three upgrade
///
/// #### Arguments
///
/// * `connection` - Transaction containing the profile and contact tables
///
/// #### Errors
///
/// * [`Error::OpenMls`] if the random source fails
/// * [`Error::Database`] if the mailbox or schema version cannot be saved
pub(super) fn add_mailbox(connection: &Connection) -> Result<()> {
    super::mailbox::initialise(connection)?;
    connection.pragma_update(None, "user_version", 2)?;
    Ok(())
}

/// ### Check the stored profile schema version, im scheming
///
/// Returns true only for the original schema without mailboxes.
///
/// #### Arguments
///
/// * `connection` - Unlocked profile connection
///
/// #### Errors
///
/// * [`Error::Database`] if the version cannot be read
/// * [`Error::UnsupportedProfile`] if the version is unsupported
pub(super) fn needs_mailbox_upgrade(connection: &Connection) -> Result<bool> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    match version {
        1 => Ok(true),
        2 | 3 | 4 | SCHEMA_VERSION => Ok(false),
        _ => Err(Error::UnsupportedProfile),
    }
}

/// ### Add delivery tracking and the relay choice in schema order
///
/// #### Arguments
///
/// * `connection` - Transaction used for profile creation or upgrade
///
/// #### Errors
///
/// * [`Error::UnsupportedProfile`] for an unexpected starting version
/// * [`Error::Database`] if a migration fails
pub(super) fn upgrade(connection: &Connection) -> Result<()> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    match version {
        2 => add_delivery(connection)?,
        3 | 4 => {}
        SCHEMA_VERSION => return Ok(()),
        _ => return Err(Error::UnsupportedProfile),
    }
    // Earlier clients could use either route without recording which one.
    if version < 4 {
        connection.execute_batch("ALTER TABLE profile ADD COLUMN relay TEXT NOT NULL DEFAULT 'unset';")?;
    }
    // Version four had exactly one owner for all outstanding deliveries.
    // Copy that binding before replacing the trigger which erased them on a switch.
    connection.execute_batch(
        "CREATE TABLE conversations (
            name TEXT PRIMARY KEY REFERENCES contacts(name),
            group_id BLOB NOT NULL UNIQUE
        ) STRICT;
        INSERT INTO conversations SELECT contact_name, group_id FROM profile WHERE group_id IS NOT NULL;
        DROP TRIGGER retire_deliveries;
        ALTER TABLE outbox ADD COLUMN chat TEXT REFERENCES conversations(name);
        ALTER TABLE received ADD COLUMN chat TEXT REFERENCES conversations(name);
        UPDATE outbox SET chat = (SELECT contact_name FROM profile);
        UPDATE received SET chat = (SELECT contact_name FROM profile);
        CREATE TRIGGER retire_deliveries BEFORE DELETE ON conversations BEGIN
            DELETE FROM outbox WHERE chat = OLD.name;
            DELETE FROM received WHERE chat = OLD.name;
        END;",
    )?;
    connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// ### Add the version three outbox and receipt history
///
/// Both tables belong to the single conversation. Clearing or replacing its
/// group must also retire old retries, even when the contact name is reused.
///
/// #### Arguments
///
/// * `connection` - Profile transaction already containing a mailbox
///
/// #### Errors
///
/// * [`Error::Database`] if any delivery table, index or trigger cannot be created
fn add_delivery(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE outbox (
            number INTEGER PRIMARY KEY AUTOINCREMENT,
            recipient BLOB NOT NULL CHECK (length(recipient) = 32),
            id BLOB NOT NULL UNIQUE CHECK (length(id) = 32),
            ciphertext BLOB NOT NULL,
            created INTEGER NOT NULL DEFAULT (unixepoch())
        ) STRICT;
        CREATE TABLE received (
            id BLOB PRIMARY KEY CHECK (length(id) = 32),
            created INTEGER NOT NULL DEFAULT (unixepoch())
        ) STRICT;
        CREATE INDEX received_by_time ON received(created);
        CREATE TRIGGER retire_deliveries AFTER UPDATE OF group_id ON profile
        WHEN OLD.group_id IS NOT NEW.group_id BEGIN
            DELETE FROM outbox;
            DELETE FROM received;
        END;",
    )?;
    Ok(())
}
