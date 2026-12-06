//! Vayu's local client profiles and encrypted conversations.

mod client;
mod error;
pub mod profile;

pub use error::Error;

/// ### Result of a Vayu client operation
///
/// Match on [`Error`] to handle a failure.
pub type Result<T> = std::result::Result<T, Error>;
