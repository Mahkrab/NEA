//! Local and Tor transport for forwarding MLS bytes and tracking signed receipts.
//!
//! The relay resolves each mailbox at submission time. The address and frame
//! kind are transport metadata. The receiving profile still checks the MLS
//! message type and authenticates the Welcome or application message itself.

#[cfg(all(test, feature = "sqlcipher"))]
#[path = "../tests/unit/relay.rs"]
mod tests;

mod confirmations;
mod frame;
mod login;
mod onion;
mod queue;
mod receipt;
mod server;

use std::{
    io::{self, Read},
    net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream},
    time::{Duration, Instant},
};

use crate::{
    Error, Result,
    profile::{Profile, RelayRoute, MailboxAddress},
};
use frame::Kind;

pub(crate) use receipt::MessageId;
pub use receipt::Receipt;
pub use onion::OnionAddress;
pub use confirmations::Confirmation;
pub use queue::MAILBOX_LIMIT;
pub use frame::MAX_PAYLOAD_BYTES;
pub use server::LocalRelay;

/// ### Default relay port, also exposed by the onion service
pub const DEFAULT_PORT: u16 = 7000;

/// ### Timeout for local connections, mailbox login and relay socket operations
const IO_TIMEOUT: Duration = Duration::from_secs(5);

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
    /// The relay forwarded this submission or already holds its receipt.
    Accepted,
    /// The relay retained the message because live forwarding was unavailable.
    Queued,
    /// A signed receipt to match against the sender’s pending messages.
    Confirmed(Confirmation),
    /// A waiting or live payload addressed to this connection.
    Delivery {
        /// Unauthenticated dispatch hint. The profile checks the actual MLS type.
        kind: PayloadKind,
        /// MLS bytes as supplied to the relay.
        bytes: Vec<u8>,
    },
}

/// ### Client-side TCP connection and its authenticated mailbox
pub struct RelayConnection {
    stream: TcpStream,
    session: login::Session,
}

/// ### Connect to the relay and exchange framed payloads
impl RelayConnection {
    /// ### Prove ownership of the profile's mailbox on a new loopback connection
    ///
    /// Read waiting messages with [`Self::next_event`]. They arrive in acceptance
    /// order before live traffic. Collection alone leaves them on the relay.
    ///
    /// #### Arguments
    ///
    /// * `port` - Listening port of the local relay
    /// * `profile` - Unlocked profile used to sign this connection's challenge
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayChanged`] if the profile is already bound to Tor
    /// * [`Error::InvalidOnionAddress`] if the saved address is damaged
    /// * [`Error::RelayIo`] if the connection or login exchange fails
    /// * [`Error::Database`] or [`Error::MailboxKeyUnavailable`] if the route or signing key cannot be accessed
    /// * [`Error::RelayAuthenticationFailed`] if the relay rejects the proof
    /// * [`Error::MailboxInUse`] if this mailbox is already connected
    /// * [`Error::InvalidRelayFrame`] or [`Error::RelayFrameTooLarge`] for an invalid reply
    pub fn connect(port: u16, profile: &Profile) -> Result<Self> {
        profile.check_route(&RelayRoute::Local)?;
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let stream = TcpStream::connect_timeout(&address.into(), IO_TIMEOUT).map_err(Error::RelayIo)?;
        Self::register(stream, profile, &RelayRoute::Local)
    }

    /// ### Log in through a separately installed Tor service
    ///
    /// The client trusts the local proxy to authenticate the service. A failed
    /// SOCKS request ends the attempt before any mailbox proof is sent.
    ///
    /// #### Arguments
    ///
    /// * `address` - Onion hostname obtained through a trusted channel
    /// * `socks_port` - Tor's SOCKS5 port on IPv4 loopback, normally 9050
    /// * `profile` - Unlocked owner of the mailbox
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayChanged`] if this profile already uses a different relay
    /// * [`Error::TorUnavailable`] if the local SOCKS listener cannot be reached
    /// * [`Error::TorIo`] if proxy negotiation is interrupted or times out
    /// * [`Error::InvalidTorReply`] or [`Error::TorRejected`] if the proxy cannot open the tunnel
    /// * The same mailbox and relay errors as [`Self::connect`] once connected
    pub fn connect_onion(address: &OnionAddress, socks_port: u16, profile: &Profile) -> Result<Self> {
        let route = RelayRoute::Tor(address.clone());
        profile.check_route(&route)?;
        Self::register(address.open(socks_port)?, profile, &route)
    }

    /// ### Use the same mailbox proof and frame timeouts on both routes
    ///
    /// #### Arguments
    ///
    /// * `stream` - Connected socket ready for Vayu frames
    /// * `profile` - Owner of the mailbox signing key
    /// * `route` - Relay to remember only after the login succeeds
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayIo`] for socket errors, or the login errors listed on [`Self::connect`]
    fn register(stream: TcpStream, profile: &Profile, route: &RelayRoute) -> Result<Self> {
        stream.set_write_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
        let session = login::register(&stream, profile)?;
        stream.set_read_timeout(Some(IO_TIMEOUT)).map_err(Error::RelayIo)?;
        profile.remember_route(route)?;
        Ok(Self { stream, session })
    }

    /// ### Return the public mailbox authenticated on this connection
    pub fn mailbox_address(&self) -> MailboxAddress {
        self.session.mailbox
    }

    /// ### Split an interactive connection into a sender and a blocking event reader
    ///
    /// The reader can wait through idle periods. Dropping the sender shuts down the
    /// socket and wakes the reader. Returns [`Error::RelayIo`] if configuration fails.
    pub fn into_live(self) -> Result<(RelaySender, RelayReader)> {
        self.stream.set_read_timeout(None).map_err(Error::RelayIo)?;
        let reader =
            RelayReader { stream: self.stream.try_clone().map_err(Error::RelayIo)?, mailbox: self.session.mailbox };
        Ok((RelaySender(self), reader))
    }

    /// ### Submit a payload for forwarding or queueing
    ///
    /// Read the relay response with [`Self::next_event`]. Deliveries from other
    /// peers may arrive before that response. Responses follow submission order.
    ///
    /// #### Arguments
    ///
    /// * `destination` - Verified mailbox of the intended recipient
    /// * `kind` - Transport hint for the MLS payload
    /// * `bytes` - Encoded Welcome or encrypted application message
    ///
    /// #### Errors
    ///
    /// * [`Error::InvalidRelayFrame`] if the payload is empty
    /// * [`Error::RelayFrameTooLarge`] if the payload exceeds [`MAX_PAYLOAD_BYTES`]
    /// * [`Error::RelayIo`] if writing fails. Acceptance is then unconfirmed.
    pub fn submit(&mut self, destination: MailboxAddress, kind: PayloadKind, bytes: &[u8]) -> Result<()> {
        self.write(Kind::Payload(kind, destination), bytes)
    }

    /// ### Stop using a socket after a potentially partial write
    ///
    /// #### Arguments
    ///
    /// * `kind` - Submission or receipt
    /// * `bytes` - Encoded frame body
    ///
    /// #### Errors
    ///
    /// * Frame validation errors or [`Error::RelayIo`] if writing fails
    fn write(&self, kind: Kind, bytes: &[u8]) -> Result<()> {
        let result = frame::write(&self.stream, kind, bytes);
        if matches!(result, Err(Error::RelayIo(_))) {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        result
    }

    /// ### Read a relay response or an incoming payload
    ///
    /// [`RelayEvent::Accepted`] confirms forwarding or an earlier receipt and [`RelayEvent::Queued`]
    /// confirms storage in memory. Neither confirms that the recipient processed it.
    ///
    /// #### Errors
    ///
    /// * [`Error::RelayRecipientDisconnected`] if forwarding failed because the
    ///   recipient was unavailable. The connection can still be used.
    /// * [`Error::RelayQueueFull`] if the relay refused to store the message
    /// * [`Error::RelayIo`] if reading fails, including a timeout
    /// * [`Error::InvalidRelayFrame`] or [`Error::RelayFrameTooLarge`] if a frame is rejected
    ///
    /// Only a full queue or unavailable recipient leaves the connection usable after an error. If a
    /// response was lost, acceptance of the submission is unconfirmed.
    pub fn next_event(&mut self) -> Result<RelayEvent> {
        next_event(&self.stream, self.session.mailbox)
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
    /// * `destination` - Verified mailbox of the intended recipient
    /// * `kind` - Transport hint for the MLS payload
    /// * `bytes` - Encoded payload to submit
    pub fn submit(&mut self, destination: MailboxAddress, kind: PayloadKind, bytes: &[u8]) -> Result<()> {
        self.0.submit(destination, kind, bytes)
    }
}

impl Drop for RelaySender {
    fn drop(&mut self) {
        let _ = self.0.stream.shutdown(Shutdown::Both);
    }
}

/// ### Read half of a live relay connection
pub struct RelayReader {
    stream: TcpStream,
    mailbox: MailboxAddress,
}

impl RelayReader {
    /// ### Block until a delivery, response or socket error arrives
    ///
    /// See [`RelayConnection::next_event`] for the meaning of each event and error.
    pub fn next_event(&mut self) -> Result<RelayEvent> {
        next_event(&self.stream, self.mailbox)
    }
}

/// ### Interpret a frame and close the stream if the protocol cannot continue
///
/// #### Arguments
///
/// * `stream` - Connection from which to read a frame
/// * `mailbox` - Local address expected on incoming deliveries
///
/// #### Errors
///
/// * Frame errors or `Error::RelayIo` if the protocol cannot continue
/// * `Error::RelayRecipientDisconnected` if the recipient is unavailable
/// * `Error::RelayQueueFull` if the message did not fit in the queue
fn next_event(stream: &TcpStream, mailbox: MailboxAddress) -> Result<RelayEvent> {
    let result = frame::read(stream).and_then(|frame| match frame.kind {
        Kind::Payload(kind, destination) if destination == mailbox => {
            Ok(RelayEvent::Delivery { kind, bytes: frame.bytes })
        }
        Kind::Accepted => Ok(RelayEvent::Accepted),
        Kind::Confirmed => Confirmation::verify(&frame.bytes).map(RelayEvent::Confirmed),
        Kind::Queued => Ok(RelayEvent::Queued),
        Kind::QueueFull => Err(Error::RelayQueueFull),
        Kind::Disconnected => Err(Error::RelayRecipientDisconnected),
        Kind::TooLarge => Err(Error::RelayFrameTooLarge),
        _ => Err(Error::InvalidRelayFrame),
    });
    if result.is_err() && !matches!(result, Err(Error::RelayRecipientDisconnected | Error::RelayQueueFull)) {
        let _ = stream.shutdown(Shutdown::Both);
    }
    result
}

/// ### Bound the whole handshake even if a peer sends one byte at a time
struct DeadlineReader<'a> {
    socket: &'a TcpStream,
    deadline: Instant,
}

impl Read for DeadlineReader<'_> {
    /// ### Apply only the time left before the deadline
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
