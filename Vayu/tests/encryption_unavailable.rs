//! Checks that profiles require SQLCipher.

#![cfg(not(feature = "sqlcipher"))]

use std::fs;

use rusqlite::Connection;
use vayu::{Error, Result, profile::Profile};

/// ### Check plain sqlite cannot create or open a profile
#[test]
fn plain_sqlite_cannot_create_or_open_a_profile() -> Result<()> {
    let directory = tempfile::tempdir()?;
    assert!(matches!(Profile::create(directory.path(), "test passphrase"), Err(Error::SqlCipherUnavailable)));
    assert_eq!(fs::read_dir(directory.path())?.count(), 0);

    let database_path = directory.path().join("profile.db");
    let plain = Connection::open(&database_path)?;
    plain.execute_batch("CREATE TABLE ordinary (value TEXT);")?;
    drop(plain);
    let before = fs::read(&database_path)?;
    assert!(matches!(Profile::open(directory.path(), "test passphrase"), Err(Error::SqlCipherUnavailable)));
    assert_eq!(fs::read(database_path)?, before);
    Ok(())
}
