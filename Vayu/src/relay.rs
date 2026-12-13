//! Loopback transport for forwarding MLS bytes between connected clients.
//!
//! Routing IDs are assigned per connection. The visible routing ID and frame
//! kind are transport metadata. The receiving profile still checks the MLS
//! message type and authenticates the Welcome or application message itself.

mod frame;
mod login;
mod server;

use std::{
    net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream},
    time::Duration,
};

use crate::{Error, Result, profile::Profile};
use frame::Kind;

pub use frame::MAX_PAYLOAD_BYTES;
pub use server::LocalRelay;

/// ### Maximum time for a client connection or socket operation
const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// ### Opaque address of a connection on this relay instance
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Route(u64);

impl Route {
    /// ### Decode a nonzero connection route from public invitation bytes
    ///
    /// #### Arguments
    ///
    /// * `bytes` - Big-endian route value; zero is rejected
    pub(crate) fn from_bytes(bytes: [u8; 8]) -> Option<Self> {
        let value = u64::from_be_bytes(bytes);
        (value != 0).then_some(Self(value))
    }

    /// ### Encode the connection route for a public invitation
    pub(crate) fn to_bytes(self) -> [u8; 8] {
        self.0.to_be_bytes()
    }
}

/// ### Purpose of a forwarded payload
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayloadKind {
    /// An encoded MLS Welcome.
    Welcome,
    /// An encoded encrypted MLS application message.
    Message,
}

/// ### Event read from a relay connection
#[derive(Debug, PartialEq, Eq)]
pub enum RelayEvent {
    /// The relay accepted a submission for forwarding to the recipient socket.
    Accepted,
    /// The relay forwarded a payload addressed to this connection.
    Delivery {
        /// Unauthenticated dispatch hint. The profile checks the actual MLS type.
        kind: PayloadKind,
        /// MLS bytes as supplied to the relay.
        bytes: Vec<u8>,
    },
}

/// ### Client-side TCP connection and its assigned route
pub struct RelayConnection {
    stream: TcpStream,
    route: Route,
}

/// ### Connect to the relay and exchange framed payloads
impl RelayConnection {
    /// ### Prove ownership of the profile's mailbox on a new loopback connection
    ///
    /// #### Arguments
    ///
    /// * `port` - Listening port of the local relay
    /// * `profile` - Unlocked profile used to sign this connection's challenge
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayIo`] if the connection or login exchange fails
    /// * [`Error::Database`] or [`Error::MailboxKeyUnavailable`] if the signing key cannot be loaded
    /// * [`Error::RelayAuthenticationFailed`] if the relay rejects the proof
    /// * [`Error::MailboxInUse`] if this mailbox is already connected
    /// * [`Error::InvalidRelayFrame`] or [`Error::RelayFrameTooLarge`] for an invalid reply
    pub fn connect(port: u16, profile: &Profile) -> Result<Self> {
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let stream = TcpStream::connect_timeout(&address.into(), IO_TIMEOUT).map_err(Error::RelayIo)?;
        stream.set_write_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
        let route = login::register(&stream, profile)?;
        stream.set_read_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
        Ok(Self { stream, route })
    }

    /// ### Return the route assigned for this connection's lifetime
    pub fn route(&self) -> Route {
        self.route
    }

    /// ### Split an interactive connection into a sender and a blocking event reader
    ///
    /// The reader can wait through idle periods. Dropping the sender shuts down the
    /// socket and wakes the reader. Returns [`Error::RelayIo`] if configuration fails.
    pub fn into_live(self) -> Result<(RelaySender, RelayReader)> {
        self.stream.set_read_timeout(None).map_err(Error::RelayIo)?;
        let reader = RelayReader(self.stream.try_clone().map_err(Error::RelayIo)?);
        Ok((RelaySender(self), reader))
    }

    /// ### Submit one payload for forwarding
    ///
    /// Read the relay response with [`Self::next_event`]. Deliveries from other
    /// peers may arrive before that response. Responses follow submission order.
    ///
    /// #### Arguments
    ///
    /// * `destination` - Recipient route assigned by this relay
    /// * `kind` - Transport hint for the MLS payload
    /// * `bytes` - Encoded Welcome or encrypted application message
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidRelayFrame`] if the payload is empty
    /// * [`Error::RelayFrameTooLarge`] if the payload exceeds [`MAX_PAYLOAD_BYTES`]
    /// * [`Error::RelayIo`] if writing fails. Acceptance is then unconfirmed.
    pub fn submit(&mut self, destination: Route, kind: PayloadKind, bytes: &[u8]) -> Result<()> {
        let kind = match kind {
            PayloadKind::Welcome => Kind::Welcome,
            PayloadKind::Message => Kind::Message,
        };
        let result = frame::write(&self.stream, kind, destination.0, bytes);
        if matches!(result, Err(Error::RelayIo(_))) {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        result
    }

    /// ### Read a relay response or an incoming payload
    ///
    /// An acceptance response confirms forwarding to the socket only. The
    /// recipient's MLS processing happens independently.
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayRecipientDisconnected`] if forwarding failed because the
    ///   recipient was unavailable. The connection can still be used.
    /// * [`Error::RelayIo`] if reading fails, including a timeout
    /// * [`Error::InvalidRelayFrame`] or [`Error::RelayFrameTooLarge`] if a frame is rejected
    ///
    /// Errors other than recipient unavailability close this connection. If a
    /// response was lost, acceptance of the submission is unconfirmed.
    pub fn next_event(&mut self) -> Result<RelayEvent> {
        next_event(&self.stream)
    }
}

/// ### Write half of a live relay connection
pub struct RelaySender(RelayConnection);

impl RelaySender {
    /// ### Submit a payload while another thread reads the response
    ///
    /// See [`RelayConnection::submit`] for errors and acceptance semantics.
    ///
    /// #### Arguments
    ///
    /// * `destination` - Recipient route assigned by the relay
    /// * `kind` - Transport hint for the MLS payload
    /// * `bytes` - Encoded payload to submit
    pub fn submit(&mut self, destination: Route, kind: PayloadKind, bytes: &[u8]) -> Result<()> {
        self.0.submit(destination, kind, bytes)
    }
}

impl Drop for RelaySender {
    fn drop(&mut self) {
        let _ = self.0.stream.shutdown(Shutdown::Both);
    }
}

/// ### Read half of a live relay connection
pub struct RelayReader(TcpStream);

impl RelayReader {
    /// ### Block until a delivery, response or socket error arrives
    ///
    /// See [`RelayConnection::next_event`] for the meaning of each event and error.
    pub fn next_event(&mut self) -> Result<RelayEvent> {
        next_event(&self.0)
    }
}

/// ### Interpret a frame and close the stream if the protocol cannot continue
///
/// #### Arguments
///
/// * `stream` - Connection from which to read a frame
///
/// #### Errors
///
/// * Frame errors or `Error::RelayIo` if the protocol cannot continue
/// * `Error::RelayRecipientDisconnected` if the recipient is unavailable
fn next_event(stream: &TcpStream) -> Result<RelayEvent> {
    let result = frame::read(stream).and_then(|frame| match frame.kind {
        Kind::Welcome => Ok(RelayEvent::Delivery { kind: PayloadKind::Welcome, bytes: frame.bytes }),
        Kind::Message => Ok(RelayEvent::Delivery { kind: PayloadKind::Message, bytes: frame.bytes }),
        Kind::Accepted => Ok(RelayEvent::Accepted),
        Kind::Disconnected => Err(Error::RelayRecipientDisconnected),
        Kind::TooLarge => Err(Error::RelayFrameTooLarge),
        _ => Err(Error::InvalidRelayFrame),
    });
    if result.is_err() && !matches!(result, Err(Error::RelayRecipientDisconnected)) {
        let _ = stream.shutdown(Shutdown::Both);
    }
    result
}
