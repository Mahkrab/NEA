//! One challenge and one proof per socket, before the relay accepts messages.

use std::{
    io::{self, Read},
    net::TcpStream,
    time::Instant,
};

use openmls::prelude::OpenMlsRand;
use openmls_rust_crypto::RustCrypto;

use crate::{
    Error, Result,
    profile::{Profile, MailboxAddress},
};
use super::{
    IO_TIMEOUT,
    frame::{self, Kind},
};

/// ### Bind subsequent receipts to the owner and challenge of this socket
pub(super) struct Session {
    pub mailbox: MailboxAddress,
    pub challenge: [u8; 32],
}

/// ### Answer the relay's challenge and wait for registration
///
/// #### Arguments
///
/// * `socket` - New client connection
/// * `profile` - Unlocked owner of the mailbox
///
/// #### Errors
///
/// * [`Error::RelayAuthenticationFailed`] or [`Error::MailboxInUse`] if the relay refuses registration
/// * [`Error::Database`] or [`Error::MailboxKeyUnavailable`] if signing fails
/// * [`Error::RelayIo`], [`Error::InvalidRelayFrame`] or [`Error::RelayFrameTooLarge`] for a failed exchange
pub(super) fn register(socket: &TcpStream, profile: &Profile) -> Result<Session> {
    let mut reader = LoginReader { socket, deadline: Instant::now() + IO_TIMEOUT };
    let request = frame::read(&mut reader)?;
    if !matches!(request.kind, Kind::Challenge) {
        return Err(Error::InvalidRelayFrame);
    }
    let challenge = request.bytes.as_slice().try_into().map_err(|_| Error::InvalidRelayFrame)?;
    let signature = profile.sign_login(challenge)?;
    let proof = [profile.mailbox_address().as_bytes().as_slice(), &signature].concat();
    frame::write(socket, Kind::Proof, &proof)?;

    let response = frame::read(&mut reader)?;
    match response.kind {
        Kind::Registered => Ok(Session { mailbox: profile.mailbox_address(), challenge: *challenge }),
        Kind::Rejected => Err(Error::RelayAuthenticationFailed),
        Kind::InUse => Err(Error::MailboxInUse),
        _ => Err(Error::InvalidRelayFrame),
    }
}

/// ### Issue a single-use challenge and check the first reply on this socket
///
/// The challenge lives only in this worker. A second attempt needs a new connection.
///
/// #### Arguments
///
/// * `socket` - Accepted socket awaiting authentication
///
/// #### Errors
///
/// * [`Error::OpenMls`] if the random provider fails
/// * [`Error::RelayAuthenticationFailed`] if the proof is wrong or late
/// * [`Error::RelayIo`], [`Error::InvalidRelayFrame`] or [`Error::RelayFrameTooLarge`] for a failed exchange
pub(super) fn authenticate(socket: &TcpStream) -> Result<Session> {
    let challenge = RustCrypto::default()
        .random_array()
        .map_err(|error| Error::openmls("generate a mailbox challenge", error))?;
    let deadline = Instant::now() + IO_TIMEOUT;
    frame::write(socket, Kind::Challenge, &challenge)?;
    let proof = frame::read(LoginReader { socket, deadline })?;
    if !matches!(proof.kind, Kind::Proof) || Instant::now() >= deadline {
        return Err(Error::RelayAuthenticationFailed);
    }
    let mailbox = MailboxAddress::verify_login(&proof.bytes, &challenge)?;
    Ok(Session { mailbox, challenge })
}

/// ### Limit the whole login even if a peer sends one byte at a time
struct LoginReader<'a> {
    socket: &'a TcpStream,
    deadline: Instant,
}

impl Read for LoginReader<'_> {
    /// ### Apply only the time left before the login expires
    ///
    /// #### Arguments
    ///
    /// * `bytes` - Buffer for the next part of the frame
    ///
    /// #### Errors
    ///
    /// * [`io::ErrorKind::TimedOut`] if the deadline has passed
    /// * [`io::Error`] if configuring or reading the socket fails
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.socket.set_read_timeout(Some(remaining))?;
        self.socket.read(bytes)
    }
}
