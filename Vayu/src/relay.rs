//! Loopback transport for forwarding MLS bytes between connected clients.
//!
//! Routing IDs are assigned per connection. The visible routing ID and frame
//! kind are transport metadata. The receiving profile still checks the MLS
//! message type and authenticates the Welcome or application message itself.

mod frame;
mod server;

use std::{
    net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream},
    time::Duration,
};

use crate::{Error, Result};
use frame::Kind;

pub use frame::MAX_PAYLOAD_BYTES;
pub use server::LocalRelay;

/// ### Maximum time for a client connection or socket operation
const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// ### Opaque address of a connection on this relay instance
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Route(u64);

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
    /// ### Connect to the IPv4 loopback relay and read the assigned route
    ///
    /// #### Arguments
    ///
    /// * `port` - Listening port of the local relay
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayIo`] if the connection or registration read fails
    /// * [`Error::InvalidRelayFrame`] or [`Error::RelayFrameTooLarge`] for an invalid reply
    pub fn connect(port: u16) -> Result<Self> {
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let stream = TcpStream::connect_timeout(&address.into(), IO_TIMEOUT).map_err(Error::RelayIo)?;
        stream.set_read_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
        stream.set_write_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
        let registration = frame::read(&stream)?;
        if !matches!(registration.kind, Kind::Registered) {
            return Err(Error::InvalidRelayFrame);
        }
        Ok(Self { stream, route: Route(registration.route) })
    }

    /// ### Return the route assigned for this connection's lifetime
    pub fn route(&self) -> Route {
        self.route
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
        let result = frame::read(&self.stream).and_then(|frame| match frame.kind {
            Kind::Welcome => Ok(RelayEvent::Delivery { kind: PayloadKind::Welcome, bytes: frame.bytes }),
            Kind::Message => Ok(RelayEvent::Delivery { kind: PayloadKind::Message, bytes: frame.bytes }),
            Kind::Accepted => Ok(RelayEvent::Accepted),
            Kind::Disconnected => Err(Error::RelayRecipientDisconnected),
            Kind::Registered | Kind::Invalid => Err(Error::InvalidRelayFrame),
            Kind::TooLarge => Err(Error::RelayFrameTooLarge),
        });
        if result.is_err() && !matches!(result, Err(Error::RelayRecipientDisconnected)) {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        result
    }
}
