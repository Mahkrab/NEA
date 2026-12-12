//! Vayu's local client profiles, encrypted conversations and loopback relay.

mod client;
mod error;
pub mod invitation;
pub mod profile;
pub mod relay;

pub use error::Error;

/// ### Result of a Vayu operation
///
/// Match on [`Error`] to handle a failure.
pub type Result<T> = std::result::Result<T, Error>;
